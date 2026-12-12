"""Hafif görüntü: zayıf bağlantıdaki televizyon için filmi izlenirken küçültür.

Film 480p (hafif, en çok ~0,9 Mbit/sn) ya da 720p (orta, en çok ~2,2 Mbit/sn) olarak 6 saniyelik parçalar hâlinde (HLS) verilir.
Parçalar istendikçe ffmpeg ile hazırlanır, izlenenin yaklaşık iki dakika önünde durur;
sarınca oradan yeniden başlar. Zaman çizgisi filmin kendisiyle aynıdır (altyazı, kaldığın yer).

  POST /api/tv/hafif {url, cihaz, boy?, dil?, zorla?, bas?} → {"yol": ".../liste.m3u8", "ses": dil bulundu mu}
      409: bu kopya canlı küçültülemeyecek kadar ağır (4K, 1080p HEVC); sayfa filmin küçük
      kopyasını bulup onunla yeniden ister. Küçüğü yoksa zorla=true (4K yine kabul edilmez).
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
from pathlib import Path
from typing import Callable, Literal

from fastapi import APIRouter, Depends, HTTPException
from fastapi.responses import Response
from pydantic import BaseModel, Field

from aktar import izinli

log = logging.getLogger("naphian")

PARCA = 6               # saniye
BASTAKI = 3             # oynatıcı ileriden başlayacak olsa da önce dosyanın başını ister (süre, boyut). O parçalar
BASTAKI_SURE = 25       # açılışın ilk saniyelerinde boş görüntüyle verilir; ffmpeg kaldığı yerde çalışmayı sürdürür
ONDE = 20               # izlenenden bu kadar parça ileride duraklar
GERIDE = 5              # izlenenden eski parçalar silinir
YAKIN = 6               # bu kadar ilerideki parça için yeniden başlatılmaz, beklenir
# boy → en, x264 kalitesi, en yüksek hız, ara bellek
KADEME = {480: (854, 25, "750k", "1500k"), 720: (1280, 23, "2000k", "4000k")}
AYNI_ANDA = 3           # sunucunun işlemcisi bu kadarına yeter (biri ortalama bir çekirdekten az)
BIRAKILMIS = 25         # yer kalmadıysa bu kadar saniyedir istek gelmeyen yayının ffmpeg'i kapanır
BOSTA = 90              # istek gelmeyince ffmpeg kapanır (parça istenince yeniden açılır)
OMUR = 6 * 3600


class HafifIn(BaseModel):
    url: str = Field(max_length=2000)
    cihaz: str = Field(default="", max_length=40)
    dil: list[str] = Field(default=[], max_length=6)    # istenen ses (ISO 639-2/1)
    zorla: bool = False
    boy: Literal[480, 720] = 480
    bas: float = Field(default=0, ge=0, le=86400)      # izlemenin başlayacağı saniye


class Oturum:
    def __init__(self, url: str, sure: float, ses: int | None, boy: int = 480, boyut: tuple[int, int, str] = (0, 0, "")):
        self.kademe = KADEME[boy]
        self.boyut = boyut      # kaynağın eni, boyu, kare hızı
        self.url, self.sure, self.ses = url, sure, ses     # ses: kaçıncı ses izi (None: sessiz)
        self.adet = math.ceil(sure / PARCA)
        self.klasor = Path(tempfile.mkdtemp(prefix="naphian-hafif-"))
        self.kilit = threading.RLock()
        self.surec: subprocess.Popen | None = None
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
            if self.surec is not None:
                if self.surec.poll() is None:
                    self.surec.kill()
                self.surec.wait()
            self.surec, self.durdu = None, False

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

    def komut(self, n: int, bos: tuple[int, int, str] | None = None) -> list[str]:
        en, kalite, hiz, ara = self.kademe
        if bos:
            giris = ["-t", str(BASTAKI * PARCA), "-f", "lavfi", "-i", f"color=black:s={bos[0]}x{bos[1]}:r={bos[2]}"]
            if self.ses is not None:
                giris += ["-t", str(BASTAKI * PARCA), "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-map", "0:v", "-map", "1:a"]
        else:
            giris = ["-reconnect", "1", "-reconnect_on_network_error", "1", "-reconnect_streamed", "1", "-reconnect_delay_max", "5", "-rw_timeout", "20000000",
                     "-ss", str(n * PARCA), "-i", self.url, "-map", "0:v:0", *(["-map", f"0:a:{self.ses}"] if self.ses is not None else []), "-sn", "-dn"]
        ek = "b" if bos else ""
        return [
            "nice", "-n", "10", "ffmpeg", "-v", "error", "-nostdin", "-threads", "2", *giris,
            "-vf", f"scale=w='min({en},iw)':h=-2:flags=bilinear,format=yuv420p",
            "-c:v", "libx264", "-preset", "veryfast", "-profile:v", "main", "-level", "3.1", "-crf", str(kalite), "-maxrate", hiz, "-bufsize", ara, "-threads", "2",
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
            self.surec = subprocess.Popen(self.komut(n), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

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


def _bekci() -> None:
    while True:
        time.sleep(2)
        for k, o in list(_oturumlar.items()):
            try:
                bos = time.time() - o.son
                if time.time() - o.dogum > OMUR or bos > 1800:
                    _sil(k)
                elif bos > BOSTA and o.calisiyor():
                    o.kapat()
                else:
                    o.duzenle()
            except Exception as e:      # bir oturumun hatası ötekileri durdurmasın
                log.warning("tv hafif bekcisi: %s", e)


def _bak(url: str) -> dict:
    c = subprocess.run(["ffprobe", "-v", "error", "-rw_timeout", "15000000", "-show_entries", "format=duration:stream=codec_type,codec_name,width,height,r_frame_rate:stream_tags=language", "-of", "json", url],
                       capture_output=True, text=True, timeout=25)
    j = json.loads(c.stdout or "{}")
    izler = j.get("streams", [])
    v = next((s for s in izler if s.get("codec_type") == "video"), {})
    return {"sure": float(j.get("format", {}).get("duration") or 0), "en": int(v.get("width") or 0), "boy": int(v.get("height") or 0), "kare": v.get("r_frame_rate") or "", "kod": v.get("codec_name"),
            "diller": [str((s.get("tags") or {}).get("language") or "").lower() for s in izler if s.get("codec_type") == "audio"]}


def make_router(current_account: Callable[..., int]) -> APIRouter:
    r = APIRouter()
    threading.Thread(target=_bekci, daemon=True, name="hafif-bekci").start()

    @r.post("/api/tv/hafif")
    def hazirla(b: HafifIn, acc: int = Depends(current_account)):
        if not izinli(b.url):
            raise HTTPException(400, "Bu adres açılamaz")
        try:
            bilgi = _bak(b.url)
        except (subprocess.SubprocessError, ValueError):
            bilgi = {"sure": 0}
        if bilgi["sure"] < 30:
            raise HTTPException(502, "Video okunamadı")
        # 4K çözmek tek başına dört çekirdeği doldurup izleme hızının gerisinde kalıyor
        if bilgi["en"] > 2000 or (bilgi["kod"] in ("hevc", "av1", "vp9") and bilgi["en"] > 1300 and not b.zorla):
            raise HTTPException(409, "Bu kopya hafifletilemeyecek kadar ağır")
        diller = bilgi["diller"]
        ses = next((i for i, d in enumerate(diller) if d and d in b.dil), None)
        bulundu = ses is not None
        if ses is None and diller:
            ses = 0
        with _kilit:
            for k in [k for k, v in _sahip.items() if v not in _oturumlar]:
                del _sahip[k]
            if eski := _sahip.pop((acc, b.cihaz), None):
                _sil(eski)
            calisan = sorted((o for o in _oturumlar.values() if o.calisiyor()), key=lambda o: o.son)
            while len(calisan) >= AYNI_ANDA and time.time() - calisan[0].son > BIRAKILMIS:
                calisan.pop(0).kapat()      # parça istenirse kaldığı yerden yeniden başlar
            if len(calisan) >= AYNI_ANDA:
                raise HTTPException(503, "Sunucu şu an meşgul")
            anahtar = secrets.token_urlsafe(24)
            o = _oturumlar[anahtar] = Oturum(b.url, bilgi["sure"], ses, b.boy, (bilgi["en"], bilgi["boy"], bilgi["kare"]))
            _sahip[acc, b.cihaz] = anahtar
        n = min(int(max(0, b.bas - 0.5) // PARCA), o.adet - 1)
        if n >= BASTAKI:
            o.iste(n)           # oynatıcı gelene dek hazırlanmaya başlasın
        return {"yol": f"/api/tv/hafif/{anahtar}/liste.m3u8", "ses": bulundu}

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
