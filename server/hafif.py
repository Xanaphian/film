"""Hafif görüntü: zayıf bağlantıdaki televizyon için filmi izlenirken küçültür.

Film 480p (en çok ~0,9 Mbit/sn), 720p (~2,2) ya da 1080p (~5) olarak 6 saniyelik parçalar hâlinde (HLS) verilir.
Parçalar istendikçe ffmpeg ile hazırlanır, izlenenin yaklaşık iki dakika önünde durur;
sarınca oradan yeniden başlar. Zaman çizgisi filmin kendisiyle aynıdır (altyazı, kaldığın yer).

  POST /api/tv/hafif {url, cihaz, boy?, dil?, zorla?, bas?, ses_url?, bas_ses?}
      → {"yol": ".../liste.m3u8", "ses": dil bulundu mu, "en": kaynağın eni, "esle": {oran, kayma, sure} | null}
      409: bu kopya canlı küçültülemeyecek kadar ağır (4K, 1080p HEVC); sayfa filmin küçük
      kopyasını bulup onunla yeniden ister. Küçüğü yoksa zorla=true (4K yine kabul edilmez).
      ses_url: istenen dil bu kopyada yoksa ses o dosyadan alınıp görüntüye eşlenir (ses_esle.py).
      422: iki kopyanın zamanı tutmuyor; 424: ses dosyası okunamadı ya da içinde o dil yok.
  GET  /api/tv/hafif/<anahtar>/liste.m3u8
  GET  /api/tv/hafif/<anahtar>/<n>.ts
"""

from __future__ import annotations

import asyncio
import json
import logging
import math
import secrets
import shutil
import signal
import subprocess
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Callable, Literal

from fastapi import APIRouter, Depends, HTTPException
from fastapi.responses import Response
from pydantic import BaseModel, Field

from aktar import izinli
from ses_esle import HIZLI_AC, esle

log = logging.getLogger("naphian")

PARCA = 6               # saniye
BASTAKI = 3             # oynatıcı ileriden başlayacak olsa da önce dosyanın başını ister (süre, boyut). O parçalar
BASTAKI_SURE = 25       # açılışın ilk saniyelerinde boş görüntüyle verilir; ffmpeg kaldığı yerde çalışmayı sürdürür
ONDE = 20               # izlenenden bu kadar parça ileride duraklar
GERIDE = 5              # izlenenden eski parçalar silinir
YAKIN = 6               # bu kadar ilerideki parça için yeniden başlatılmaz, beklenir
# boy → en, x264 kalitesi, en yüksek hız, ara bellek, hız ayarı, H.264 düzeyi
KADEME = {480: (854, 25, "750k", "1500k", "veryfast", "3.1"), 720: (1280, 23, "2000k", "4000k", "veryfast", "3.1"), 1080: (1920, 23, "4500k", "9000k", "superfast", "4.0")}
AYNI_ANDA = 3           # sunucunun işlemcisi bu kadarına yeter (biri ortalama bir çekirdekten az)
YUK = {480: 1, 720: 1, 1080: 2}        # 1080p iki kişilik yer tutar: yanında iki yayın daha olunca yetişemiyor (ölçüldü)
BIRAKILMIS = 25         # yer kalmadıysa bu kadar saniyedir istek gelmeyen yayının ffmpeg'i kapanır
BOSTA = 90              # istek gelmeyince ffmpeg kapanır (parça istenince yeniden açılır)
DURAK = 4 * 3600        # uzun duraklatmada yayın silinmez, film kaldığı yerden sürer
OMUR = 12 * 3600


AG = ("-reconnect", "1", "-reconnect_on_network_error", "1", "-reconnect_streamed", "1", "-reconnect_delay_max", "5", "-rw_timeout", "20000000")


class HafifIn(BaseModel):
    url: str = Field(max_length=2000)
    cihaz: str = Field(default="", max_length=40)
    dil: list[str] = Field(default=[], max_length=6)    # istenen ses (ISO 639-2/1)
    zorla: bool = False
    boy: Literal[480, 720, 1080] = 480
    bas: float = Field(default=0, ge=0, le=86400)      # izlemenin başlayacağı saniye
    ses_url: str = Field(default="", max_length=2000)   # istenen dil url'de yoksa sesin alınacağı dosya
    bas_ses: bool = False                               # bas, ses dosyasının zamanına göre verildi


class EsleIn(BaseModel):
    url: str = Field(max_length=2000)
    ses_url: str = Field(max_length=2000)
    dil: list[str] = Field(default=[], max_length=6)


class Oturum:
    def __init__(self, url: str, sure: float, ses: int | None, boy: int = 480, boyut: tuple[int, int, str] = (0, 0, ""), ek: tuple[str, float, float] | None = None, goruntu: tuple[float, float, float] | None = None):
        self.kademe = KADEME[boy]
        self.yuk = YUK[boy]
        self.ek = ek            # ses başka dosyadan: adresi, hız oranı, kayması
        self.goruntu = goruntu  # zaman çizgisi sesin (ek) dosyasınınki: görüntünün hız oranı, kayması, süresi (goruntu.py)
        self.boyut = boyut      # kaynağın eni, boyu, kare hızı
        self.url, self.sure, self.ses = url, sure, ses     # ses: kaçıncı ses izi (None: sessiz)
        self.adet = math.ceil(sure / PARCA)
        self.klasor = Path(tempfile.mkdtemp(prefix="naphian-hafif-"))
        self.kilit = threading.RLock()
        self.surec: subprocess.Popen | None = None
        self.ses_surec: subprocess.Popen | None = None
        self.on: subprocess.Popen | None = None     # baştaki parçaları hazırlayan kısa iş
        self.bas = 0            # çalışan ffmpeg'in ilk parçası
        self.istenen = 0
        self.durdu = False
        self.son = time.time()
        self.dogum = time.time()
        self.bayt = 0

    def yol(self, n: int) -> Path:
        return self.klasor / f"{n}.ts"

    def calisiyor(self) -> bool:
        return self.surec is not None and self.surec.poll() is None

    def uretilen(self) -> int:
        """Çalışan ffmpeg'in sıradaki (henüz bitmemiş) parçası."""
        n = self.bas
        while self.yol(n).exists():
            n += 1
        return n

    def kapat(self) -> None:
        with self.kilit:
            for s in (self.surec, self.ses_surec):
                if s is not None:
                    if s.poll() is None:
                        s.kill()
                    s.wait()
            self.surec = self.ses_surec = None
            self.durdu = False

    def bastaki(self, n: int) -> Path | None:
        """İzleme ileriden başlarken istenen baştaki parça; asıl ffmpeg yerinden oynatılmaz."""
        with self.kilit:
            if (n >= BASTAKI or not all(self.boyut) or time.time() - self.dogum > BASTAKI_SURE
                    or not self.calisiyor() or self.bas < BASTAKI):
                return None
            self.son = time.time()
            if self.on is None:
                en = min(self.kademe[0], self.boyut[0])
                boy = round(en * self.boyut[1] / self.boyut[0] / 2) * 2
                self.on = subprocess.Popen(self.komut(0, (en, boy, self.boyut[2])), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            return self.klasor / f"b{n}.ts"

    def ses_komut(self, n: int) -> list[str]:
        """Sesi öteki dosyadan okuyup görüntünün zamanına oturtur. Ayrı çalışır ki iki uzak dosya aynı anda açılsın (3 sn kazanır)."""
        url, oran, kayma = self.ek
        yer = (n * PARCA - kayma) / oran
        # hız farkı (25 / 23,976) perdeyle birlikte düzeltilir: hızlandırılmış kopyada ses de incelmiştir
        f = ["aresample=48000"] + ([f"asetrate={round(48000 / oran)}", "aresample=48000"] if oran != 1 else [])
        if yer < 0:     # ses dosyası görüntüden sonra başlıyor: aradaki süre sessiz
            f.append(f"adelay={round(-yer * oran * 1000)}:all=1")
        return ["nice", "-n", "5", "ffmpeg", "-v", "error", "-nostdin", *AG, *(["-ss", f"{yer:.3f}"] if yer > 0 else []), *HIZLI_AC, "-vn", "-i", url, "-map", f"0:a:{self.ses}",
                "-af", ",".join([*f, "aresample=async=1:first_pts=0"]), "-ac", "2", "-ar", "48000", "-f", "s16le", "pipe:1"]

    def goruntu_giris(self, n: int) -> tuple[list[str], list[str]]:
        """Küçük kopyanın görüntüsü asıl kopyanın zamanına oturtulur: (girişi, süzgeçleri)."""
        oran, kayma, sure = self.goruntu
        yer = n * PARCA * oran + kayma
        kare = f"({self.boyut[2]})*{oran:.9f}"
        if yer > sure - 2:      # küçük kopya daha erken bitiyor: kalan süre siyah
            return ["-f", "lavfi", "-i", f"color=black:s={self.boyut[0]}x{self.boyut[1]}:r=24"], []
        f = [f"setpts=(PTS-STARTPTS)/{oran:.9f}", f"fps={kare}"] if oran != 1 else []
        if yer < 0:             # küçük kopya sonra başlıyor: aradaki süre siyah
            f.append(f"tpad=start_duration={-yer / oran:.3f}")
        return [*AG, *(["-ss", f"{yer:.3f}"] if yer > 0 else []), "-i", self.url], [*f, "tpad=stop=-1:stop_mode=clone"]

    def komut(self, n: int, bos: tuple[int, int, str] | None = None) -> list[str]:
        en, kalite, hiz, ara, ayar, duzey = self.kademe
        suzgec: list[str] = []
        if bos:
            giris = ["-t", str(BASTAKI * PARCA), "-f", "lavfi", "-i", f"color=black:s={bos[0]}x{bos[1]}:r={bos[2]}"]
            if self.ses is not None:
                giris += ["-t", str(BASTAKI * PARCA), "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-map", "0:v", "-map", "1:a"]
        else:
            giris = [*AG, "-ss", str(n * PARCA), "-i", self.url]
            if self.goruntu:
                giris, suzgec = self.goruntu_giris(n)
            if self.ek:     # ses ikinci ffmpeg'den (ses_komut) gelir
                giris += ["-f", "s16le", "-ar", "48000", "-ac", "2", "-i", "pipe:0", "-map", "0:v:0", "-map", "1:a"]
            else:
                giris += ["-map", "0:v:0", *(["-map", f"0:a:{self.ses}"] if self.ses is not None else [])]
            giris += ["-sn", "-dn", *(["-t", f"{self.sure - n * PARCA:.3f}"] if self.goruntu else [])]
        ek = "b" if bos else ""
        return [
            "nice", "-n", "5", "ffmpeg", "-v", "error", "-nostdin", "-threads", "2", *giris,
            "-vf", "".join(x + "," for x in suzgec) + f"scale=w='min({en},iw)':h=-2:flags=bilinear,format=yuv420p",
            "-c:v", "libx264", "-preset", ayar, "-profile:v", "main", "-level", duzey, "-crf", str(kalite), "-maxrate", hiz, "-bufsize", ara, "-threads", "2",
            "-force_key_frames", f"expr:gte(t,n_forced*{PARCA})", "-sc_threshold", "0",
            "-c:a", "aac", "-ac", "2", "-ar", "48000", "-b:a", "96k",
            "-output_ts_offset", str(n * PARCA), "-muxdelay", "0", "-muxpreload", "0",
            "-f", "hls", "-hls_time", str(PARCA), "-hls_list_size", "0", "-hls_playlist_type", "vod", "-start_number", str(n),
            "-hls_flags", "temp_file", "-hls_segment_filename", str(self.klasor / f"{ek}%d.ts"), str(self.klasor / f"{ek or 'ic'}.m3u8"),
        ]

    def baslat(self, n: int) -> None:
        with self.kilit:
            self.kapat()
            for p in self.klasor.iterdir():     # yarım kalan ve eski parçalar
                if not p.name.startswith("b"):
                    p.unlink(missing_ok=True)
            self.bas = n
            if self.ek:
                self.ses_surec = subprocess.Popen(self.ses_komut(n), stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
            self.surec = subprocess.Popen(self.komut(n), stdin=self.ses_surec.stdout if self.ses_surec else None, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            if self.ses_surec:
                self.ses_surec.stdout.close()       # görüntü kapanınca ses de kapansın

    def duzenle(self) -> None:
        """Çok öne geçtiyse ffmpeg'i bekletir, eski parçaları siler."""
        with self.kilit:
            if self.calisiyor():
                onde = self.uretilen() - self.istenen
                if not self.durdu and onde > ONDE:
                    self.surec.send_signal(signal.SIGSTOP)
                    self.durdu = True
                elif self.durdu and onde < ONDE - 5:
                    self.surec.send_signal(signal.SIGCONT)
                    self.durdu = False
            while self.bas < self.istenen - GERIDE and self.yol(self.bas).exists():
                self.yol(self.bas).unlink(missing_ok=True)
                self.bas += 1

    def iste(self, n: int) -> None:
        with self.kilit:
            self.son = time.time()
            self.istenen = n
            if self.yol(n).exists():
                # ffmpeg boşta kapandıysa sıradaki parça istenince yeniden başlar
                self.duzenle()
                return
            if not self.calisiyor() or n < self.bas or n > self.uretilen() + YAKIN:
                self.baslat(n)
            self.duzenle()


_oturumlar: dict[str, Oturum] = {}
# (hesap, cihaz) → son oturumu: aynı televizyon yeniden açınca eskisi kapanır. Hesap tek başına
# yetmez; aynı hesapla ikinci bir cihazda film açılınca ilkindeki kesiliyordu.
_sahip: dict[tuple[int, str], str] = {}
_kilit = threading.Lock()


def _sil(anahtar: str) -> None:
    o = _oturumlar.pop(anahtar, None)
    if o:
        o.kapat()
        if o.on is not None:
            if o.on.poll() is None:
                o.on.kill()
            o.on.wait()
        shutil.rmtree(o.klasor, ignore_errors=True)
        if o.bayt:
            log.info("tv hafif %.1f MB %.0f sn", o.bayt / 1e6, o.son - o.dogum)


def oturum_ac(sahip: tuple[int, str], boy: int, bas: float, kur: Callable[[], Oturum]) -> str:
    """Yer varsa yayını açar, anahtarını döner. Aynı cihazın eski yayını kapanır."""
    with _kilit:
        for k in [k for k, v in _sahip.items() if v not in _oturumlar]:
            del _sahip[k]
        if eski := _sahip.pop(sahip, None):
            _sil(eski)
        calisan = sorted((o for o in _oturumlar.values() if o.calisiyor()), key=lambda o: o.son)
        dolu = lambda: sum(o.yuk for o in calisan) + YUK[boy] > AYNI_ANDA  # noqa: E731
        while calisan and dolu() and time.time() - calisan[0].son > BIRAKILMIS:
            calisan.pop(0).kapat()      # parça istenirse kaldığı yerden yeniden başlar
        if dolu():
            raise HTTPException(503, "Sunucu şu an meşgul")
        anahtar = secrets.token_urlsafe(24)
        o = _oturumlar[anahtar] = kur()
        _sahip[sahip] = anahtar
    n = min(int(max(0, bas - 0.5) // PARCA), o.adet - 1)
    o.iste(n if n >= BASTAKI else 0)        # oynatıcı gelene dek hazırlanmaya başlasın
    return anahtar


def oturum_kapat(sahip: tuple[int, str]) -> None:
    with _kilit:
        eski = _sahip.pop(sahip, None)
    if eski:
        _sil(eski)


def _bekci() -> None:
    while True:
        time.sleep(2)
        for k, o in list(_oturumlar.items()):
            try:
                bos = time.time() - o.son
                if time.time() - o.dogum > OMUR or bos > DURAK:
                    _sil(k)
                elif bos > BOSTA and o.calisiyor():
                    o.kapat()
                else:
                    o.duzenle()
            except Exception as e:      # bir oturumun hatası ötekileri durdurmasın
                log.warning("tv hafif bekcisi: %s", e)


def _bak(url: str) -> dict:
    c = subprocess.run(["ffprobe", "-v", "error", "-rw_timeout", "15000000", "-show_entries", "format=duration,size:stream=codec_type,codec_name,width,height,r_frame_rate:stream_tags=language", "-of", "json", url],
                       capture_output=True, text=True, timeout=25)
    j = json.loads(c.stdout or "{}")
    izler = j.get("streams", [])
    v = next((s for s in izler if s.get("codec_type") == "video"), {})
    return {"sure": float(j.get("format", {}).get("duration") or 0), "bayt": int(j.get("format", {}).get("size") or 0), "en": int(v.get("width") or 0), "boy": int(v.get("height") or 0), "kare": v.get("r_frame_rate") or "", "kod": v.get("codec_name"),
            "diller": [str((s.get("tags") or {}).get("language") or "").lower() for s in izler if s.get("codec_type") == "audio"]}


def _bak_ya_da_bos(url: str) -> dict:
    try:
        return _bak(url)
    except (subprocess.SubprocessError, ValueError):
        return {"sure": 0}


def _ortak_iz(agir: list[str], kucuk: list[str], ses: int) -> tuple[int, int] | None:
    """İki dosyada da olan dilin ses izleri (ağırda, küçükte); önce dublaj dışındaki diller."""
    esit = {"en": "eng", "deu": "ger", "fra": "fre", "zho": "chi"}
    a = [esit.get(d, d) if d not in ("und", "mul") else "" for d in agir]
    k = [esit.get(d, d) if d not in ("und", "mul") else "" for d in kucuk]
    for i, d in sorted(enumerate(a), key=lambda x: x[1] == a[ses]):
        if d and d in k:
            return i, k.index(d)
    # küçük kopyanın tek sesinin dili yazmıyor: ağırdaki yabancı sesle ölçülür, tutmazsa zaten reddedilir
    i = next((i for i, d in enumerate(a) if d != a[ses]), None)
    return (i, 0) if i is not None and k and not k[0] else None


def make_router(current_account: Callable[..., int]) -> APIRouter:
    r = APIRouter()
    threading.Thread(target=_bekci, daemon=True, name="hafif-bekci").start()

    @r.post("/api/tv/esle")
    def onden_esle(b: EsleIn, acc: int = Depends(current_account)):
        """Film sayfası okunurken: iki kopyanın eşlemesi önden ölçülüp saklanır, "İzle"ye basınca beklenmez."""
        if not izinli(b.url) or not izinli(b.ses_url):
            raise HTTPException(400, "Bu adres açılamaz")
        with ThreadPoolExecutor(2) as h:
            bilgi, agir = h.map(_bak_ya_da_bos, (b.url, b.ses_url))
        if bilgi["sure"] < 30 or agir["sure"] < 30:
            raise HTTPException(502, "Video okunamadı")
        ses = next((i for i, d in enumerate(agir["diller"]) if d and d in b.dil), None)
        izler = None if ses is None else _ortak_iz(agir["diller"], bilgi["diller"], ses)
        return {"tamam": bool(izler and esle(b.ses_url, izler[0], agir, b.url, izler[1], bilgi))}

    @r.post("/api/ses/birlestir")
    def birlestir(b: EsleIn, acc: int = Depends(current_account)):
        """Bilgisayar ve telefon: görüntü `url` kopyasından, ses (dublaj) `ses_url` kopyasından.
        Oynatıcı sesi ayrı dosya olarak ekler. Yalnız iki kopyanın hızı aynıysa olur:
        görüntüdeki saniye = sesteki saniye + kayma. İlk ölçüm 5-15 sn, sonra saklanandan gelir.
        → {"kayma", "iz": ses kopyasında istenen dilin kaçıncı ses izi olduğu, "izler": ses izi sayısı}"""
        if not izinli(b.url) or not izinli(b.ses_url):
            raise HTTPException(400, "Bu adres açılamaz")
        with ThreadPoolExecutor(2) as h:
            goruntu, ses = h.map(_bak_ya_da_bos, (b.url, b.ses_url))
        if goruntu["sure"] < 30 or ses["sure"] < 30:
            raise HTTPException(502, "Video okunamadı")
        iz = next((i for i, d in enumerate(ses["diller"]) if d and d in b.dil), None)
        if iz is None:
            raise HTTPException(404, "Ses kopyasında bu dil yok")
        # ortak dil yoksa (yalnız Türkçe sesli kopya) müzik ve efektlerden ölçülür; tutmazsa reddedilir
        izler = _ortak_iz(ses["diller"], goruntu["diller"], iz) or (iz, 0)
        s = esle(b.ses_url, izler[0], ses, b.url, izler[1], goruntu)
        if not s or abs(s["oran"] - 1) > 1e-6:
            raise HTTPException(404, "Kopyalar birleştirilemiyor")
        return {"kayma": s["kayma"], "iz": iz, "izler": len(ses["diller"])}

    @r.post("/api/tv/hafif")
    def hazirla(b: HafifIn, acc: int = Depends(current_account)):
        if not izinli(b.url):
            raise HTTPException(400, "Bu adres açılamaz")
        if b.ses_url and not izinli(b.ses_url):
            raise HTTPException(400, "Bu adres açılamaz")
        with ThreadPoolExecutor(2) as h:
            ek_is = h.submit(_bak_ya_da_bos, b.ses_url) if b.ses_url else None
            bilgi = _bak_ya_da_bos(b.url)
        if bilgi["sure"] < 30:
            raise HTTPException(502, "Video okunamadı")
        # 4K çözmek tek başına dört çekirdeği doldurup izleme hızının gerisinde kalıyor
        if bilgi["en"] > 2000 or (bilgi["kod"] in ("hevc", "av1", "vp9") and bilgi["en"] > 1300 and (not b.zorla or b.boy == 1080)):
            raise HTTPException(409, "Bu kopya hafifletilemeyecek kadar ağır")
        diller = bilgi["diller"]
        ses = next((i for i, d in enumerate(diller) if d and d in b.dil), None)
        bulundu = ses is not None
        ek = eslik = None
        if not bulundu and ek_is:
            agir = ek_is.result()
            ses = next((i for i, d in enumerate(agir.get("diller", [])) if d and d in b.dil), None)
            if agir["sure"] < 30 or ses is None:
                raise HTTPException(424, "Ses dosyasında istenen dil yok")
            izler = _ortak_iz(agir["diller"], diller, ses)
            s = izler and esle(b.ses_url, izler[0], agir, b.url, izler[1], bilgi)
            if not s:
                raise HTTPException(422, "İki kopyanın zamanı tutmuyor")
            ek = (b.ses_url, s["oran"], s["kayma"])
            eslik = {"oran": s["oran"], "kayma": s["kayma"], "sure": agir["sure"]}
            bulundu = True
        if ses is None and diller:
            ses = 0
        bas = b.bas
        if b.bas_ses and eslik and bas > 0:
            bas = max(0.0, bas * eslik["oran"] + eslik["kayma"])
        anahtar = oturum_ac((acc, b.cihaz), b.boy, bas, lambda: Oturum(b.url, bilgi["sure"], ses, b.boy, (bilgi["en"], bilgi["boy"], bilgi["kare"]), ek))
        return {"yol": f"/api/tv/hafif/{anahtar}/liste.m3u8", "ses": bulundu, "en": bilgi["en"], "bas": round(bas, 2), "esle": eslik}

    @r.get("/api/tv/hafif/{anahtar}/liste.m3u8")
    def liste(anahtar: str):
        o = _oturumlar.get(anahtar)
        if not o:
            raise HTTPException(404, "Yayın bulunamadı ya da süresi doldu")
        satir = ["#EXTM3U", "#EXT-X-VERSION:3", f"#EXT-X-TARGETDURATION:{PARCA + 1}", "#EXT-X-MEDIA-SEQUENCE:0", "#EXT-X-PLAYLIST-TYPE:VOD"]
        for n in range(o.adet):
            satir += [f"#EXTINF:{min(PARCA, o.sure - n * PARCA):.3f},", f"{n}.ts"]
        return Response("\n".join(satir) + "\n#EXT-X-ENDLIST\n", media_type="application/vnd.apple.mpegurl", headers={"Cache-Control": "no-store"})

    @r.get("/api/tv/hafif/{anahtar}/{n}.ts")
    async def parca(anahtar: str, n: int):
        o = _oturumlar.get(anahtar)
        if not o or not 0 <= n < o.adet:
            raise HTTPException(404, "Parça bulunamadı")
        bitis = time.time() + 40
        yol = await asyncio.to_thread(o.bastaki, n)
        if yol:
            while not yol.exists():
                if time.time() > bitis or (o.on.poll() is not None and not yol.exists()):
                    raise HTTPException(404, "Parça hazırlanamadı")
                await asyncio.sleep(0.1)
            veri = await asyncio.to_thread(yol.read_bytes)
            o.bayt += len(veri)
            return Response(veri, media_type="video/mp2t", headers={"Cache-Control": "no-store"})
        await asyncio.to_thread(o.iste, n)
        while not o.yol(n).exists():
            # araya başka yere sarma girdiyse bu parça artık gelmeyecek
            if time.time() > bitis or n < o.bas or (not o.calisiyor() and not o.yol(n).exists()):
                raise HTTPException(404, "Parça hazırlanamadı")
            await asyncio.sleep(0.15)
        try:
            veri = await asyncio.to_thread(o.yol(n).read_bytes)
        except OSError:
            raise HTTPException(404, "Parça hazırlanamadı")
        o.bayt += len(veri)
        return Response(veri, media_type="video/mp2t", headers={"Cache-Control": "no-store"})

    return r
