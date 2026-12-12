"""Birlikte izleme: davet bağlantısıyla aynı videoyu aynı anda izleme odaları.

Odayı üye açar (uygulamadaki "Birlikte izle" düğmesi); bağlantıyı alan kişinin
üye olması gerekmez. Bağlantı film.xanaphian.com/izle/<kod> sayfasını açar: masaüstü
uygulaması varsa orada (naphian://izle/<kod>), yoksa tarayıcıda izlenir.

Odadaki herkes durdurur, başlatır ve sarar; son hareket geçerlidir. İstemciler
değişiklikleri uzun yoklamayla (GET /api/birlikte/<kod>?sonra=<sıra>) hemen alır.
Birinin videosu yüklenirken takılırsa ("takildi") ortak zaman durur, o "hazir" deyince
(en çok BEKLET saniye) herkeste kaldığı yerden sürer.
Odalar yalnız bellektedir; sunucu yeniden başlarsa kapanır.

Video tarayıcının açamadığı biçimdeyse (AC3/DTS ses, HEVC görüntü) misafire ffmpeg
ile parça parça çevrilerek akıtılır; diske bir şey yazılmaz.
"""

from __future__ import annotations

import asyncio
import functools
import json
import logging
import re
import secrets
import subprocess
import time
from pathlib import Path
from typing import Callable
from urllib.parse import urlparse

from fastapi import APIRouter, Depends, HTTPException, Request
from fastapi.responses import FileResponse, HTMLResponse, StreamingResponse
from pydantic import BaseModel, Field

log = logging.getLogger("naphian.birlikte")

BURASI = Path(__file__).parent
# Yalnız kendi oynattığımız kaynaklar (oda, başka sitelere istek aracı olmasın)
TORBOX = (".tb-cdn.st", ".torbox.app")
CANLI = (".medya.trt.com.tr",)
KENDI = re.compile(r"^/api/youtube/(akis|canli)/[\w-]{20,60}/(v|a|liste\.m3u8)$")

ODA_OMRU = 12 * 3600
SAHIPSIZ = 30 * 60          # odayı açan bu kadar süre görünmezse oda kapanır
KISI_SINIR = 10
KISI_SESSIZ = 25            # bu kadar süre sormayan kişi ayrılmış sayılır
BEKLE = 8.0
BEKLET = 20.0               # takılan kişi en çok bu kadar beklenir
BEKLETME_ARA = 60.0         # beklemekle yetişemeyen kişi bu süre boyunca yeniden bekletemez
# aynı anda en çok: görüntüyü de çevirme (işlemci ağır) / yalnız sesi çevirme
AGIR, HAFIF = 2, 8

_odalar: dict[str, "Oda"] = {}
_calisan = {"agir": 0, "hafif": 0}


class Oda:
    def __init__(self, acc: int, ad: str, baslik: str):
        self.kod = secrets.token_urlsafe(9)
        self.anahtar = secrets.token_urlsafe(24)
        self.acc, self.sahip_ad, self.baslik = acc, ad, baslik
        self.medya: dict | None = None
        self.medya_no = 0
        self.alt: dict | None = None
        self.alt_no = 0
        self.oynuyor, self.konum, self.an = False, 0.0, time.time()
        self.sira = 1
        self.olay: dict = {}
        self.kisiler: dict[str, dict] = {}
        self.akislar: dict[str, dict] = {}
        self.olustu = self.sahip_son = time.time()
        self.kapandi = False
        self.haber = asyncio.Event()
        # oynaması istenen (oynuyor) odada ortak zaman, takılan biri varken durur
        self.takilan: dict[str, dict] = {}      # kişi → {"ad", "son": en geç ne zamana kadar beklenir}
        self.bekletemez: dict[str, float] = {}  # kişi → bu zamana kadar bekletmesi sayılmaz
        self.bekletme: dict[str, list[float]] = {}  # kişi → son bekletme zamanları

    def yuruyor(self) -> bool:
        return self.oynuyor and not self.takilan

    def simdi(self) -> float:
        return self.konum + (time.time() - self.an if self.yuruyor() else 0.0)

    def takildi(self, kisi: str, ad: str, konum: float) -> None:
        t = time.time()
        if kisi in self.takilan or not self.oynuyor or not self.medya or self.medya["canli"] or t < self.bekletemez.get(kisi, 0):
            return
        # bağlantısı sürekli kopan biri filmi herkese kesik kesik izletmesin
        son = [x for x in self.bekletme.get(kisi, []) if t - x < 120]
        if len(son) >= 4:
            self.bekletemez[kisi] = t + BEKLETME_ARA
            return
        self.bekletme[kisi] = [*son, t]
        self.konum, self.an = self.simdi(), t
        if 0 < self.konum - konum < 5:
            self.konum = konum  # takıldığı yerden sürsün, arada bir şey kaçırmasın
        self.takilan[kisi] = {"ad": ad, "son": t + BEKLET}
        self.duyur()

    def yetisti(self, kisi: str) -> None:
        if self.takilan.pop(kisi, None):
            self.an = time.time()
            self.duyur()

    def bekleme_bitir(self, hepsi: bool = False) -> None:
        """Süresi dolan (ya da biri "oynat" dediyse bütün) beklemeleri bitirir."""
        t = time.time()
        for k in [k for k, x in self.takilan.items() if hepsi or x["son"] <= t]:
            self.bekletemez[k] = t + BEKLETME_ARA
            self.yetisti(k)

    def ayarla(self, oynuyor: bool, konum: float) -> None:
        sure = (self.medya or {}).get("sure") or 0
        self.konum = max(0.0, min(konum, sure) if sure else konum)
        self.oynuyor, self.an = oynuyor, time.time()

    def duyur(self, **olay) -> None:
        self.sira += 1
        if olay:
            self.olay = {**olay, "sira": self.sira}
        eski, self.haber = self.haber, asyncio.Event()
        eski.set()

    def ayiklama(self) -> None:
        sinir = time.time() - KISI_SESSIZ
        giden = [k for k, x in self.kisiler.items() if x["son"] < sinir]
        for k in giden:
            x = self.kisiler.pop(k)
            self.yetisti(k)
            self.duyur(tur="ayrildi", kisi=k, ad=x["ad"])

    def ozet(self) -> dict:
        m = self.medya
        return {
            "sira": self.sira, "baslik": self.baslik, "sahip": self.sahip_ad, "medya_no": self.medya_no,
            "medya": {k: m[k] for k in ("url", "ses", "ses_iz", "canli", "sure")} if m else None,
            "alt_no": self.alt_no if self.alt else 0, "oynuyor": self.yuruyor(), "konum": round(self.simdi(), 3),
            "bekleyen": [{"kisi": k, "ad": x["ad"]} for k, x in self.takilan.items()],
            "kisiler": [{"kisi": k, "ad": x["ad"]} for k, x in self.kisiler.items()], "olay": self.olay,
        }


def _temizle() -> None:
    t = time.time()
    for k, o in list(_odalar.items()):
        if o.kapandi or t - o.olustu > ODA_OMRU or t - o.sahip_son > SAHIPSIZ:
            o.kapandi = True
            o.duyur()
            _odalar.pop(k, None)


def _oda(kod: str) -> Oda:
    _temizle()
    o = _odalar.get(kod)
    if not o:
        raise HTTPException(404, "Bu davet bitmiş ya da bağlantı hatalı")
    return o


def _sahip(kod: str, anahtar: str) -> Oda:
    o = _oda(kod)
    if not secrets.compare_digest(o.anahtar.encode(), anahtar.encode()):
        raise HTTPException(403, "Bu odayı yalnız açan kişi değiştirebilir")
    o.sahip_son = time.time()
    return o


def medya_gecerli(url: str) -> bool:
    if KENDI.match(url):
        return True
    u = urlparse(url)
    return u.scheme == "https" and not u.username and u.port in (None, 443) and (u.hostname or "").endswith(TORBOX + CANLI)


def _ad(s: str) -> str:
    return " ".join(re.sub(r"[\x00-\x1f<>]", " ", s).split())[:30] or "Misafir"


# ------------------------------------------------------------- tarayıcı için video


def _probe(url: str) -> dict:
    r = subprocess.run(
        ["ffprobe", "-v", "error", "-rw_timeout", "15000000", "-show_entries",
         "format=duration,start_time,format_name:stream=codec_type,codec_name,pix_fmt,height,color_transfer:stream_disposition=default,attached_pic",
         "-of", "json", url], capture_output=True, timeout=60, check=True)
    return json.loads(r.stdout)


HDR = {"smpte2084": "smpte2084", "arib-std-b67": "arib-std-b67"}  # PQ (HDR10) ve HLG


@functools.cache
def _zscale_var() -> bool:
    r = subprocess.run(["ffmpeg", "-hide_banner", "-filters"], capture_output=True, timeout=20, text=True)
    return " zscale " in r.stdout and " tonemap " in r.stdout


def goruntu_suzgeci(hdr: str | None, yukseklik: int = 0) -> str:
    """720p'ye küçültür; HDR ise renkleri SDR'ye eşler (yoksa soluk görünür). Önce
    küçültülür: eşleme kayan noktalı, 4K'da sunucuya ağır gelir. 4K HDR 540p'ye iner:
    720p'de sunucu gerçek zamana yetişemedi (0,95x; 540p 1,3x)."""
    esle = bool(hdr) and _zscale_var()
    s = f"scale=-2:'min({540 if esle and yukseklik > 1440 else 720},ih)'"
    if esle:
        # etiketi eksik dosyada zscale "no path between colorspaces" deyip durur: hepsi açıkça yazılır
        s += (f",format=yuv420p10le,setparams=color_primaries=bt2020:color_trc={hdr}:colorspace=bt2020nc:range=tv,"
              "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,"
              "tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p")
    return s


def tarayici_karari(d: dict, ses_iz: int) -> dict:
    """Video tarayıcıda doğrudan açılır mı; açılmazsa görüntü de çevrilecek mi."""
    v = next((s for s in d.get("streams", []) if s.get("codec_type") == "video"
              and not (s.get("disposition") or {}).get("attached_pic")), {})
    sesler = [s for s in d.get("streams", []) if s.get("codec_type") == "audio"]
    iz = ses_iz if 0 <= ses_iz < len(sesler) else 0
    goruntu = v.get("codec_name") == "h264" and v.get("pix_fmt") in ("yuv420p", "yuvj420p")
    ses = not sesler or sesler[iz].get("codec_name") in ("aac", "mp3", "opus")
    kap = any(k in d.get("format", {}).get("format_name", "") for k in ("mp4", "matroska", "webm"))
    return {"dogrudan": goruntu and ses and iz == 0 and kap, "kopya": goruntu, "hdr": HDR.get(v.get("color_transfer")), "yukseklik": int(v.get("height") or 0), "ses": iz if sesler else None,
            "bas": float(d.get("format", {}).get("start_time") or 0), "sure": float(d.get("format", {}).get("duration") or 0)}


def anahtar_kare(url: str, t: float) -> float:
    """t'den önceki anahtar karenin zamanı: kopyalanan görüntü oradan başlamak zorunda."""
    r = subprocess.run(
        ["ffprobe", "-v", "error", "-rw_timeout", "15000000", "-select_streams", "v:0", "-read_intervals", f"{t:.3f}%+#1",
         "-show_entries", "packet=pts_time", "-of", "csv=p=0", url], capture_output=True, timeout=60, check=True, text=True)
    m = re.search(r"[\d.]+", r.stdout)
    return float(m[0]) if m else t


def komut(url: str, t: float, k: dict) -> list[str]:
    c = ["ffmpeg", "-v", "error", "-nostats", "-reconnect", "1", "-reconnect_streamed", "1", "-reconnect_delay_max", "10",
         "-rw_timeout", "30000000", "-ss", f"{t:.3f}", "-i", url, "-map", "0:v:0"]
    if k["ses"] is not None:
        c += ["-map", f"0:a:{k['ses']}", "-c:a", "aac", "-b:a", "160k", "-ac", "2"]
    if k["kopya"]:
        c += ["-c:v", "copy"]
    else:
        c += ["-vf", goruntu_suzgeci(k.get("hdr"), k.get("yukseklik") or 0), "-c:v", "libx264", "-preset", "veryfast", "-crf", "25", "-maxrate", "2500k",
              "-bufsize", "5000k", "-pix_fmt", "yuv420p", "-g", "96", "-threads", "3"]
    return c + ["-sn", "-dn", "-max_muxing_queue_size", "2048", "-movflags", "frag_keyframe+empty_moov+default_base_moof",
                "-f", "mp4", "pipe:1"]


# ------------------------------------------------------------------------ uçlar


class AcIn(BaseModel):
    ad: str = Field(default="", max_length=60)
    baslik: str = Field(default="", max_length=200)


class Medya(BaseModel):
    url: str = Field(max_length=2500)
    ses: str | None = Field(default=None, max_length=300)   # YouTube: ayrı ses akışı
    ses_iz: int = Field(default=0, ge=0, le=60)              # açanın seçtiği ses izi
    canli: bool = False
    sure: float = Field(default=0, ge=0, le=86400)


class MedyaIn(BaseModel):
    anahtar: str = Field(max_length=100)
    baslik: str | None = Field(default=None, max_length=200)
    medya: Medya | None = None
    konum: float = Field(default=0, ge=0, le=86400)
    oynuyor: bool = True


class AltIn(BaseModel):
    anahtar: str = Field(max_length=100)
    srt: str = Field(max_length=800_000)


class DurumIn(BaseModel):
    kisi: str = Field(pattern=r"^[\w-]{6,40}$")
    ad: str = Field(default="", max_length=60)
    tur: str = Field(pattern="^(oynat|durdur|sar|nabiz|takildi|hazir)$")
    oynuyor: bool
    konum: float = Field(ge=0, le=86400)
    medya_no: int
    anahtar: str = Field(default="", max_length=100)


class KapatIn(BaseModel):
    anahtar: str = Field(max_length=100)


class WebIn(BaseModel):
    bas: float = Field(default=0, ge=0, le=86400)
    medya_no: int


def make_router(current_account: Callable[..., int]) -> APIRouter:
    r = APIRouter()

    @r.get("/izle/{kod}", response_class=HTMLResponse)
    async def sayfa(kod: str):
        return HTMLResponse((BURASI / "izle.html").read_text(encoding="utf-8"),
                            headers={"Cache-Control": "no-cache", "Referrer-Policy": "no-referrer"})

    @r.get("/birlikte/hls.min.js")
    async def hls():
        return FileResponse(BURASI / "hls.min.js", media_type="text/javascript", headers={"Cache-Control": "public, max-age=604800"})

    @r.post("/api/birlikte")
    async def ac(body: AcIn, acc: int = Depends(current_account)):
        _temizle()
        # bir hesabın en çok 3 açık odası: en eskisi kapanır
        benim = sorted((o for o in _odalar.values() if o.acc == acc), key=lambda o: o.olustu)
        for o in benim[: max(0, len(benim) - 2)]:
            o.kapandi = True
        _temizle()
        if len(_odalar) >= 300:
            raise HTTPException(503, "Şu an çok fazla oda açık, biraz sonra dene")
        o = Oda(acc, _ad(body.ad), body.baslik.strip())
        _odalar[o.kod] = o
        return {"kod": o.kod, "anahtar": o.anahtar, "yol": f"/izle/{o.kod}"}

    @r.put("/api/birlikte/{kod}/medya")
    async def medya(kod: str, body: MedyaIn):
        o = _sahip(kod, body.anahtar)
        m = body.medya
        if m and not (medya_gecerli(m.url) and (m.ses is None or KENDI.match(m.ses))):
            raise HTTPException(400, "Bu video birlikte izlenemez")
        if body.baslik is not None:
            o.baslik = body.baslik.strip()
        o.medya = m.model_dump() if m else None
        o.medya_no += 1
        o.alt = None
        o.akislar.clear()
        o.takilan.clear()
        o.bekletemez.clear()
        o.bekletme.clear()
        o.ayarla(body.oynuyor and m is not None, body.konum)
        o.duyur(tur="video" if m else "bekle", kisi="", ad=o.sahip_ad)
        return {"medya_no": o.medya_no}

    @r.put("/api/birlikte/{kod}/alt")
    async def alt_yaz(kod: str, body: AltIn):
        o = _sahip(kod, body.anahtar)
        o.alt_no += 1
        o.alt = {"srt": body.srt} if body.srt.strip() else None
        o.duyur()
        return {"alt_no": o.alt_no}

    @r.get("/api/birlikte/{kod}/alt")
    async def alt_oku(kod: str):
        o = _oda(kod)
        return {"srt": (o.alt or {}).get("srt", ""), "alt_no": o.alt_no}

    @r.post("/api/birlikte/{kod}/kapat")
    async def kapat(kod: str, body: KapatIn):
        o = _sahip(kod, body.anahtar)
        o.kapandi = True
        _temizle()
        return {"ok": True}

    @r.post("/api/birlikte/{kod}/durum")
    async def durum(kod: str, body: DurumIn):
        o = _oda(kod)
        if body.anahtar:
            _sahip(kod, body.anahtar)
        elif body.tur == "nabiz" or body.kisi not in o.kisiler:
            raise HTTPException(403, "Önce odaya katıl")
        if body.medya_no != o.medya_no or not o.medya:
            return {"sira": o.sira}  # eski videodan gecikmiş hareket
        if body.tur == "nabiz":
            # açanın oynatıcısı takılırsa ortak zaman ona göre düzelir; taze bir
            # hareketin üstüne yazmasın
            fark = abs(body.konum - o.simdi())
            if not o.takilan and body.oynuyor == o.oynuyor and time.time() - o.an > 3 and fark > 1.0 and not o.medya["canli"]:
                o.ayarla(o.oynuyor, body.konum)
                o.duyur()
            return {"sira": o.sira}
        if body.tur == "takildi":
            o.takildi(body.kisi, _ad(body.ad), body.konum)
            return {"sira": o.sira}
        if body.tur == "hazir":
            o.yetisti(body.kisi)
            return {"sira": o.sira}
        if o.takilan and body.tur == "sar":
            # beklerken herkeste video durur: saran kişi odayı durdurmuş sayılmasın
            o.ayarla(o.oynuyor, body.konum)
        else:
            o.bekleme_bitir(hepsi=True)  # beklemeden sürdürmek ya da gerçekten durdurmak istedi
            o.ayarla(body.oynuyor, body.konum)
        o.duyur(tur=body.tur, kisi=body.kisi, ad=_ad(body.ad))
        return {"sira": o.sira}

    @r.get("/api/birlikte/{kod}")
    async def sor(kod: str, request: Request, kisi: str = "", ad: str = "", sonra: int = 0, anahtar: str = ""):
        o = _oda(kod)
        if anahtar:
            _sahip(kod, anahtar)
        elif kisi:
            if not re.fullmatch(r"[\w-]{6,40}", kisi):
                raise HTTPException(400, "Geçersiz kişi")
            x = o.kisiler.get(kisi)
            if not x:
                if len(o.kisiler) >= KISI_SINIR:
                    raise HTTPException(429, "Oda dolu")
                o.kisiler[kisi] = {"ad": _ad(ad), "son": time.time()}
                o.duyur(tur="katildi", kisi=kisi, ad=_ad(ad))
            else:
                x["son"] = time.time()
        o.ayiklama()
        o.bekleme_bitir()
        son = time.time() + BEKLE
        while o.sira <= sonra and not o.kapandi and time.time() < son:
            haber = o.haber
            # takılanın süresi dolunca da uyan
            uyan = min([son, *(x["son"] for x in o.takilan.values())])
            try:
                await asyncio.wait_for(haber.wait(), max(0.05, uyan - time.time()))
            except asyncio.TimeoutError:
                o.bekleme_bitir()
        if kisi in o.kisiler:
            o.kisiler[kisi]["son"] = time.time()
        if o.kapandi:
            raise HTTPException(404, "Birlikte izleme bitti")
        return o.ozet()

    @r.post("/api/birlikte/{kod}/web")
    async def web(kod: str, body: WebIn):
        """Tarayıcının bu videoyu nasıl oynatacağı."""
        o = _oda(kod)
        m = o.medya
        if not m or body.medya_no != o.medya_no:
            raise HTTPException(409, "Video değişti")
        if m["canli"]:
            return {"tur": "hls", "url": m["url"], "bas": 0}
        if m["url"].startswith("/"):
            return {"tur": "cift" if m["ses"] else "dogrudan", "url": m["url"], "ses": m["ses"], "bas": 0}
        try:
            if "karar" not in m:
                m["karar"] = tarayici_karari(await asyncio.to_thread(_probe, m["url"]), m["ses_iz"])
                m["sure"] = m["sure"] or m["karar"]["sure"]
            k = m["karar"]
            if k["dogrudan"]:
                return {"tur": "dogrudan", "url": m["url"], "bas": 0}
            bas = min(body.bas, max(0.0, (m["sure"] or 1e9) - 5))
            if k["kopya"] and bas > 0:
                bas = max(0.0, await asyncio.to_thread(anahtar_kare, m["url"], bas + k["bas"]) - k["bas"])
        except Exception as e:  # noqa: BLE001
            log.warning("birlikte probe: %s", type(e).__name__)
            raise HTTPException(502, "Video okunamadı, birazdan tekrar dene")
        jeton = secrets.token_urlsafe(16)
        if len(o.akislar) > 60:
            o.akislar.clear()
        # küçük pay: ffmpeg yuvarlama yüzünden bir önceki anahtar kareye düşmesin
        o.akislar[jeton] = {"bas": bas + (0.005 if k["kopya"] and bas > 0 else 0), "medya": m}
        return {"tur": "cevir", "url": f"/api/birlikte/{kod}/akis/{jeton}", "bas": bas}

    @r.get("/api/birlikte/{kod}/akis/{jeton}")
    async def akis(kod: str, jeton: str, request: Request):
        o = _oda(kod)
        a = o.akislar.get(jeton)
        if not a:
            raise HTTPException(404, "Akış bulunamadı")
        m, k = a["medya"], a["medya"]["karar"]
        tur, sinir = ("hafif", HAFIF) if k["kopya"] else ("agir", AGIR)
        if _calisan[tur] >= sinir:
            raise HTTPException(429, "Sunucu şu an yoğun")

        async def govde():
            # yer burada ayrılır: istek gövde başlamadan koparsa boşuna dolu kalmaz
            _calisan[tur] += 1
            proc = None
            try:
                proc = await asyncio.create_subprocess_exec(
                    *komut(m["url"], a["bas"] + k["bas"], k), stdin=asyncio.subprocess.DEVNULL,
                    stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.DEVNULL)
                assert proc.stdout
                while not o.kapandi and o.medya is m and not await request.is_disconnected():
                    parca = await proc.stdout.read(256 * 1024)
                    if not parca:
                        break
                    yield parca
            finally:
                _calisan[tur] -= 1
                if proc and proc.returncode is None:
                    try:
                        proc.kill()
                    except ProcessLookupError:
                        pass
                    await proc.wait()

        return StreamingResponse(govde(), media_type="video/mp4", headers={"X-Accel-Buffering": "no", "Cache-Control": "no-store"})

    return r
