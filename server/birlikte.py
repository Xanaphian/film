"""Birlikte izleme: davet bağlantısıyla aynı videoyu aynı anda izleme odaları.

Odayı üye açar (uygulamadaki "Birlikte izle" düğmesi); bağlantıyı alan kişinin
üye olması gerekmez. Bağlantı film.xanaphian.com/izle/<kod> sayfasını açar: masaüstü
uygulaması varsa orada (naphian://izle/<kod>), yoksa tarayıcıda izlenir.

Odadaki herkes durdurur, başlatır ve sarar; son hareket geçerlidir. İstemciler
değişiklikleri uzun yoklamayla (GET /api/birlikte/<kod>?sonra=<sıra>) hemen alır.
Birinin videosu yüklenirken takılırsa ("takildi") ortak zaman durur, o "hazir" deyince
(en çok BEKLET saniye) herkeste kaldığı yerden sürer.
Açan kişi bir filmin sayfasına girince film "sırada" olur: oynamaya başlamadan kopyası bulunur,
tarayıcıda bekleyen ilk dakikasını önden yükler. "İzle"ye basılınca o yükleme oynayan film olur.
Odalar yalnız bellektedir; sunucu yeniden başlarsa kapanır.

Tarayıcıda izleyen 4K / 1080P / 720P seçer. Film o boyda ve tarayıcının açtığı biçimde
değilse aynı filmin öyle bir kopyası bulunup zamanı eşlenir (goruntu.kopya_bul); görüntü
çevrilmeden akıtılır, yalnız ses AAC olur. 4K'yı canlı küçültmek sunucuya ağır geliyor,
yayın gerçek zamana yetişemiyordu: yalnız başka kopya yoksa yapılır. Diske bir şey yazılmaz.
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
from typing import Callable, Literal
from urllib.parse import urlparse

from fastapi import APIRouter, Depends, HTTPException, Request
from fastapi.responses import FileResponse, HTMLResponse, StreamingResponse
from pydantic import BaseModel, Field

import goruntu
from ses_esle import HIZLI_AC

log = logging.getLogger("naphian.birlikte")

BURASI = Path(__file__).parent
# Yalnız kendi oynattığımız kaynaklar (oda, başka sitelere istek aracı olmasın)
TORBOX = (".tb-cdn.st", ".torbox.app")
CANLI = (".medya.trt.com.tr",)
KENDI = re.compile(r"^/api/youtube/(akis|canli)/[\w-]{20,60}/(v|a|liste\.m3u8)$")

RESIM = re.compile(r"^https://[\w.-]+/[\w./%~+-]+(\?[\w=&%.-]*)?$")      # afiş: sayfaya yalnız düz resim adresi gider

ODA_OMRU = 12 * 3600
SAHIPSIZ = 30 * 60          # odayı açan bu kadar süre görünmezse oda kapanır
KISI_SINIR = 10
KISI_SESSIZ = 25            # bu kadar süre sormayan kişi ayrılmış sayılır
BEKLE = 8.0
BEKLET = 20.0               # takılan kişi en çok bu kadar beklenir
HAZIRLIK = 75.0             # yeni açılan filmde tarayıcıdaki kişinin görüntüsü hazırlanırken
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
        self.sirada: dict | None = None         # açılmak üzere olan film: medya gibi, fazladan no/baslik/poster/bas
        self.sirada_no = 0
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

    def takildi(self, kisi: str, ad: str, konum: float, sure: float = BEKLET) -> None:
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
        self.takilan[kisi] = {"ad": ad, "son": t + sure}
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
        m, s = self.medya, self.sirada
        return {
            "sira": self.sira, "baslik": self.baslik, "sahip": self.sahip_ad, "medya_no": self.medya_no,
            "medya": {k: m[k] for k in ("url", "ses", "ses_iz", "canli", "sure", "dis_ses", "dis_kayma")} | {"sirada_no": m.get("no", 0)} if m else None,
            "sirada": {k: s[k] for k in ("no", "baslik", "poster", "arka", "bas", "sure")} if s else None,
            "alt_no": self.alt_no if self.alt else 0, "oynuyor": self.yuruyor(), "konum": round(self.simdi(), 3),
            "bekleyen": [{"kisi": k, "ad": x["ad"]} for k, x in self.takilan.items()],
            # hazir: sıradaki film bu kişide yüzde kaç hazır (bildirmediyse None)
            "kisiler": [{"kisi": k, "ad": x["ad"], "hazir": x["hazir"][1] if s and x.get("hazir", (0, 0))[0] == s["no"] else None}
                        for k, x in self.kisiler.items()], "olay": self.olay,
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


def dis_gecerli(url: str | None) -> bool:
    return url is None or (medya_gecerli(url) and not KENDI.match(url))


def _ad(s: str) -> str:
    return " ".join(re.sub(r"[\x00-\x1f<>]", " ", s).split())[:30] or "Misafir"


# ------------------------------------------------------------- tarayıcı için video


def _probe(url: str) -> dict:
    r = subprocess.run(
        ["ffprobe", "-v", "error", "-rw_timeout", "15000000", "-show_entries",
         "format=duration,size,start_time,format_name:stream=codec_type,codec_name,pix_fmt,width,height,r_frame_rate,color_transfer"
         ":stream_tags=language:stream_disposition=default,attached_pic:stream_side_data=dv_profile",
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
    f = d.get("format", {})
    sure, bayt = float(f.get("duration") or 0), int(f.get("size") or 0)
    # Dolby Vision 5'in altında sıradan görüntü yok: tarayıcı yeşil-mor gösterir
    dv5 = any(x.get("dv_profile") == 5 for x in v.get("side_data_list") or [])
    return {"dogrudan": goruntu and ses and iz == 0 and kap, "kopya": goruntu, "hevc": v.get("codec_name") == "hevc" and not dv5,
            "hdr": HDR.get(v.get("color_transfer")), "ses": iz if sesler else None, "bas": float(f.get("start_time") or 0), "sure": sure, "bayt": bayt,
            "kbit": bayt * 8 / sure / 1000 if sure else 0, "en": int(v.get("width") or 0), "yukseklik": int(v.get("height") or 0),
            "boy": int(v.get("height") or 0), "kare": v.get("r_frame_rate") or "", "kod": v.get("codec_name"),
            "diller": [str((s.get("tags") or {}).get("language") or "").lower() for s in sesler]}


def _dil(d: str) -> str:
    return goruntu.DIL.get(d, d) if d not in ("und", "mul") else ""


def dis_sesli(m: dict, x: dict) -> dict:
    """Dublaj başka kopyadaysa tarayıcıya giden ses de oradan alınır."""
    if not m.get("dis_ses"):
        return x
    return {**x, "karar": {**x["karar"], "ses": m["dis_iz"]}, "ses_url": m["dis_ses"], "ses_kayma": m["dis_kayma"]}


def kaynak_sec(cekirdek: Callable[[str, dict], object], m: dict, kayit_al: Callable[[], dict | None], boy: int, hevc: bool) -> dict:
    """Tarayıcıya verilecek kopya: {url, karar, oran, kayma, ses_url, boy}. Zaman: kopyadaki = oran × odadaki + kayma."""
    asil = m["karar"]

    def acilir(k: dict) -> bool:
        return k["kopya"] or (hevc and k["hevc"])

    def kendisi(b: int) -> dict:
        return {"url": m["url"], "karar": {**asil, "kopya": acilir(asil)}, "oran": 1.0, "kayma": 0.0, "ses_url": None, "boy": b}

    def bul(b: int, uygun: Callable[[dict], bool]) -> dict | None:
        if asil["ses"] is None:
            return None
        kayit = m.get("kayit") or kayit_al()
        for _ in range(6):      # yeni açılan filmin geçmiş kaydı birkaç saniye sonra gelir
            if kayit:
                break
            time.sleep(2.5)
            kayit = kayit_al()
        if not kayit:
            return None
        hedef = {"title": kayit.get("title") or "", "imdb": kayit.get("imdb"), "season": kayit.get("season"), "episode": kayit.get("episode"),
                 "kitsu": kayit.get("kitsu"), "turkish": False}
        kararlar: dict[str, dict] = {}

        def bak(url: str, _: dict) -> bool:
            kararlar[url] = tarayici_karari(_probe(url), 0)
            return uygun(kararlar[url])

        try:
            x = goruntu.kopya_bul(cekirdek, m["url"], str(kayit.get("hash") or ""), hedef, asil, asil["ses"], b, f"web{hevc:d}", bak)
        except Exception as e:  # noqa: BLE001
            log.warning("birlikte kopya: %s", type(e).__name__)
            return None
        if not x:
            return None
        url, kucuk, izler, s = x
        # odadaki ses bu kopyada da varsa oradan, yoksa (ya da kare hızı farklıysa) asıl dosyadan alınır
        dil = _dil(asil["diller"][asil["ses"]])
        ses = izler[1] if izler[0] == asil["ses"] else next((i for i, d in enumerate(kucuk["diller"]) if dil and _dil(d) == dil), None)
        if s["oran"] != 1:
            ses = None
        k = kararlar[url]
        k = {**k, "kopya": acilir(k), "ses": asil["ses"] if ses is None else ses}
        return {"url": url, "karar": k, "oran": s["oran"], "kayma": s["kayma"], "ses_url": m["url"] if ses is None else None, "boy": b}

    buyuk = asil["en"] > 2000
    if boy == 2160 and buyuk and hevc:
        if acilir(asil) and asil["kbit"] <= goruntu.EN_COK_4K:
            return kendisi(2160)
        if x := bul(2160, lambda k: k["en"] > 2000 and acilir(k)):
            return x
        if acilir(asil):
            return kendisi(2160)
    if boy == 720:
        if asil["en"] <= 1300:
            return kendisi(720)
        # 720p kopyası yoksa 1080p'lik SDR kopyadan küçültülür, sunucu ona yetişiyor
        if x := bul(720, lambda k: k["en"] <= 2000 and not k["hdr"]):
            x["karar"]["kopya"] = x["karar"]["kopya"] and x["karar"]["en"] <= 1300
            return x
        if not buyuk:
            k = kendisi(720)
            k["karar"]["kopya"] = False
            return k
    if not buyuk and acilir(asil) and asil["kbit"] <= 20000:
        return kendisi(1080)
    if x := bul(1080, lambda k: 1300 <= k["en"] <= 2000 and k["kopya"]):
        return x
    return kendisi(2160 if buyuk and acilir(asil) else 1080 if not buyuk else 720)


def anahtar_kare(url: str, t: float) -> float:
    """t'den önceki anahtar karenin zamanı: kopyalanan görüntü oradan başlamak zorunda."""
    r = subprocess.run(
        ["ffprobe", "-v", "error", "-rw_timeout", "15000000", *HIZLI_AC, "-select_streams", "v:0", "-read_intervals", f"{t:.3f}%+#1",
         "-show_entries", "packet=pts_time", "-of", "csv=p=0", url], capture_output=True, timeout=60, check=True, text=True)
    m = re.search(r"[\d.]+", r.stdout)
    return float(m[0]) if m else t


def komut(url: str, t: float, k: dict, ses_url: str | None = None, ses_t: float = 0.0, oran: float = 1.0) -> list[str]:
    """t: dosyanın kendi başından saniye. ses_url: ses oradan, ses_t saniyesinden alınır.
    oran: görüntü bu kadar hızlandırılır (25 / 23,976 kareli kopyalar)."""
    ag = ["-reconnect", "1", "-reconnect_streamed", "1", "-reconnect_delay_max", "10", "-rw_timeout", "30000000"]
    c = ["ffmpeg", "-v", "error", "-nostats", *ag, *(["-itsscale", f"{1 / oran:.9f}"] if oran != 1 else []), "-ss", f"{t:.3f}", "-i", url]
    if ses_url:
        c += [*ag, *HIZLI_AC, "-ss", f"{max(0.0, ses_t):.3f}", "-vn", "-i", ses_url]
    c += ["-map", "0:v:0"]
    if k["ses"] is not None:
        c += ["-map", f"{1 if ses_url else 0}:a:{k['ses']}", "-c:a", "aac", "-b:a", "160k", "-ac", "2"]
        if ses_url and ses_t < 0:
            c += ["-af", f"adelay={round(-ses_t * 1000)}:all=1"]
    if k["kopya"]:
        c += ["-c:v", "copy", *(["-tag:v", "hvc1"] if k["kod"] == "hevc" else [])]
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
    dis_ses: str | None = Field(default=None, max_length=2500)  # dublaj başka kopyadan: görüntüdeki saniye = sesteki + dis_kayma
    dis_kayma: float = Field(default=0, ge=-600, le=600)
    dis_iz: int = Field(default=0, ge=0, le=60)


class MedyaIn(BaseModel):
    anahtar: str = Field(max_length=100)
    baslik: str | None = Field(default=None, max_length=200)
    medya: Medya | None = None
    konum: float = Field(default=0, ge=0, le=86400)
    oynuyor: bool = True


class SiradaIn(BaseModel):
    anahtar: str = Field(max_length=100)
    url: str = Field(max_length=2500)
    baslik: str = Field(max_length=200)
    poster: str = Field(default="", max_length=500)
    arka: str = Field(default="", max_length=500)
    dil: str = Field(default="", max_length=10)             # açılacak ses ("tr" dublaj); boşsa dosyanın ilk sesi
    konum: float = Field(default=0, ge=0, le=86400)         # yarım kalan film kaldığı yerden açılır
    kayit: dict = Field(default={})                         # hangi yapım, hangi kopya (geçmiş kaydındaki gibi)
    dis_ses: str | None = Field(default=None, max_length=2500)
    dis_kayma: float = Field(default=0, ge=-600, le=600)
    dis_iz: int = Field(default=0, ge=0, le=60)


class HazirlikIn(BaseModel):
    kisi: str = Field(pattern=r"^[\w-]{6,40}$")
    no: int
    yuzde: int = Field(ge=0, le=100)


class AltIn(BaseModel):
    anahtar: str = Field(max_length=100)
    srt: str = Field(max_length=800_000)


class DurumIn(BaseModel):
    kisi: str = Field(pattern=r"^[\w-]{6,40}$")
    ad: str = Field(default="", max_length=60)
    tur: str = Field(pattern="^(oynat|durdur|sar|nabiz|takildi|hazirlaniyor|hazir)$")
    oynuyor: bool
    konum: float = Field(ge=0, le=86400)
    medya_no: int
    anahtar: str = Field(default="", max_length=100)


class KapatIn(BaseModel):
    anahtar: str = Field(max_length=100)


class WebIn(BaseModel):
    bas: float = Field(default=0, ge=0, le=86400)
    medya_no: int = 0
    sirada: int = 0         # sıradaki film için önden hazırlık
    boy: Literal[720, 1080, 2160] = 1080
    hevc: bool = False      # tarayıcı H.265 görüntüyü açabiliyor


def make_router(current_account: Callable[..., int], cekirdek: Callable[[str, dict], object], son_izlenen: Callable[[int, str], dict | None]) -> APIRouter:
    """son_izlenen(hesap, başlık): odada oynayan yapımın geçmiş kaydı (hangi film, hangi kopya)."""
    r = APIRouter()

    async def kaynak_hazirla(o: Oda, m: dict, boy: int, hevc: bool) -> asyncio.Task:
        """Videoya bakılır, tarayıcıya verilecek kopya aranmaya başlar (kalite başına bir kez)."""
        async with m.setdefault("kilit", asyncio.Lock()):
            if "karar" not in m:
                p = await asyncio.to_thread(_probe, m["url"])
                k = tarayici_karari(p, max(0, m["ses_iz"]))
                if m["ses_iz"] < 0:     # sırada: oynatıcının hangi sesi açacağı dilinden bilinir
                    m["ses_iz"] = next((i for i, d in enumerate(k["diller"]) if m["dil"] and _dil(d) == m["dil"]), 0)
                    k = tarayici_karari(p, m["ses_iz"])
                m["karar"], m["sure"] = k, m["sure"] or k["sure"]
        isler = m.setdefault("isler", {})
        if (boy, hevc) not in isler:
            isler[boy, hevc] = asyncio.create_task(asyncio.to_thread(
                lambda: dis_sesli(m, kaynak_sec(cekirdek, m, lambda: son_izlenen(o.acc, o.baslik), boy, hevc))))
        return isler[boy, hevc]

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
        if m and not (medya_gecerli(m.url) and (m.ses is None or KENDI.match(m.ses)) and dis_gecerli(m.dis_ses)):
            raise HTTPException(400, "Bu video birlikte izlenemez")
        if body.baslik is not None:
            o.baslik = body.baslik.strip()
        yeni, s = m.model_dump() if m else None, o.sirada
        if yeni and s and s["url"] == yeni["url"]:
            if "karar" in s and s["ses_iz"] == yeni["ses_iz"] and s["dis_ses"] == yeni["dis_ses"]:
                # önden hazırlanan film başladı: kopyası ve bekleyenin yüklediği akış aynen sürer
                yeni = s | {"sure": yeni["sure"] or s["sure"]}
                for a in o.akislar.values():
                    if a["medya"] is s:
                        a["medya"] = yeni
            else:
                yeni["kayit"] = s["kayit"]
        if yeni:
            o.sirada = None
        o.medya = yeni
        o.medya_no += 1
        o.alt = None
        o.akislar = {j: a for j, a in o.akislar.items() if yeni and a["medya"] is yeni}
        o.takilan.clear()
        o.bekletemez.clear()
        o.bekletme.clear()
        o.ayarla(body.oynuyor and m is not None, body.konum)
        o.duyur(tur="video" if m else "bekle", kisi="", ad=o.sahip_ad)
        return {"medya_no": o.medya_no}

    @r.put("/api/birlikte/{kod}/sirada")
    async def siraya(kod: str, body: SiradaIn):
        """Açan kişi bir filmin sayfasında: "İzle"ye basmadan hazırlanır."""
        o = _sahip(kod, body.anahtar)
        if not medya_gecerli(body.url) or KENDI.match(body.url) or not dis_gecerli(body.dis_ses):
            raise HTTPException(400, "Bu video önden hazırlanamaz")
        if o.medya:
            return {"no": 0}
        kayit = {k: body.kayit.get(k) for k in ("title", "imdb", "season", "episode", "kitsu", "hash")}
        o.sirada_no += 1
        s = o.sirada = {"url": body.url, "ses": None, "ses_iz": 0 if body.dis_ses else -1,
                        "dis_ses": body.dis_ses, "dis_kayma": body.dis_kayma, "dis_iz": body.dis_iz, "canli": False, "sure": 0.0, "dil": _dil(body.dil), "kayit": kayit,
                        "no": o.sirada_no, "baslik": body.baslik.strip(), "bas": body.konum,
                        **{k: x if RESIM.match(x := getattr(body, k)) else "" for k in ("poster", "arka")}}
        o.akislar = {j: a for j, a in o.akislar.items() if a["medya"] is o.medya}
        o.duyur()

        async def on() -> None:
            try:
                await asyncio.wait([await kaynak_hazirla(o, s, 1080, True)])
            except Exception as e:  # noqa: BLE001
                log.info("birlikte önden: %s", type(e).__name__)

        s["on"] = asyncio.create_task(on())
        return {"no": s["no"]}

    @r.post("/api/birlikte/{kod}/hazirlik")
    async def hazirlik(kod: str, body: HazirlikIn):
        """Davetlide sıradaki filmin ne kadarı hazır: açan görsün, hazır olunca başlatsın."""
        o = _oda(kod)
        x = o.kisiler.get(body.kisi)
        if not x:
            raise HTTPException(403, "Önce odaya katıl")
        if o.sirada and o.sirada["no"] == body.no and x.get("hazir") != (body.no, body.yuzde):
            x["hazir"] = (body.no, body.yuzde)
            o.duyur()
        return {"sira": o.sira}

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
        if body.tur in ("takildi", "hazirlaniyor"):
            o.takildi(body.kisi, _ad(body.ad), body.konum, BEKLET if body.tur == "takildi" else HAZIRLIK)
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
        if body.sirada:
            # istek yoldayken başlamış olabilir: o zaman oynayan filmdir
            m = next((x for x in (o.sirada, o.medya) if x and x.get("no") == body.sirada), None)
        else:
            m = o.medya if body.medya_no == o.medya_no else None
        if not m:
            raise HTTPException(409, "Video değişti")
        if m["canli"]:
            return {"tur": "hls", "url": m["url"], "bas": 0}
        if m["url"].startswith("/"):
            return {"tur": "cift" if m["ses"] else "dogrudan", "url": m["url"], "ses": m["ses"], "bas": 0}
        try:
            is_ = await kaynak_hazirla(o, m, body.boy, body.hevc)
            bitti, _ = await asyncio.wait([is_], timeout=20)
            if not bitti:
                return {"tur": "bekle"}
            x = is_.result()
            k = x["karar"]
            boylar = [b for b, var in ((2160, m["karar"]["en"] > 2000), (1080, m["karar"]["en"] > 1300), (720, True)) if var]
            ortak = {"boy": x["boy"], "boylar": boylar, "sure": m["sure"]}
            if k["dogrudan"] and x["url"] == m["url"] and k["kopya"] and not x["ses_url"]:
                return {"tur": "dogrudan", "url": m["url"], "bas": 0, **ortak}
            # odadaki zaman → kopyanın kendi başından saniye
            yer = max(0.0, min(body.bas, max(0.0, (m["sure"] or 1e9) - 5)) * x["oran"] + x["kayma"])
            if k["kopya"] and yer > 0:
                yer = max(0.0, await asyncio.to_thread(anahtar_kare, x["url"], yer + k["bas"]) - k["bas"])
        except Exception as e:  # noqa: BLE001
            m.pop("isler", None)
            log.warning("birlikte probe: %s", type(e).__name__)
            raise HTTPException(502, "Video okunamadı, birazdan tekrar dene")
        if m is not o.medya and m is not o.sirada:
            # hazırlanırken film başladı ya da başkası seçildi
            if not (m.get("no") and o.medya and o.medya.get("no") == m["no"]):
                raise HTTPException(409, "Video değişti")
            m = o.medya
        jeton = secrets.token_urlsafe(16)
        if len(o.akislar) > 60:
            o.akislar.clear()
        o.akislar[jeton] = {"yer": yer, "medya": m, "kaynak": x}
        return {"tur": "cevir", "url": f"/api/birlikte/{kod}/akis/{jeton}", "bas": (yer - x["kayma"]) / x["oran"], **ortak}

    @r.get("/api/birlikte/{kod}/akis/{jeton}")
    async def akis(kod: str, jeton: str, request: Request):
        o = _oda(kod)
        a = o.akislar.get(jeton)
        if not a:
            raise HTTPException(404, "Akış bulunamadı")
        x, k = a["kaynak"], a["kaynak"]["karar"]
        tur, sinir = ("hafif", HAFIF) if k["kopya"] else ("agir", AGIR)
        if _calisan[tur] >= sinir:
            raise HTTPException(429, "Sunucu şu an yoğun")

        async def govde():
            # yer burada ayrılır: istek gövde başlamadan koparsa boşuna dolu kalmaz
            _calisan[tur] += 1
            proc = None
            try:
                # ffmpeg sarma noktasını 3/23 sn geri çeker; payı eklenmezse bir önceki anahtar kareden,
                # saniyelerce geriden başlıyordu
                pay = 0.15 if k["kopya"] and a["yer"] > 0 else 0
                proc = await asyncio.create_subprocess_exec(
                    *komut(x["url"], a["yer"] + pay, k, x["ses_url"], (a["yer"] + pay - x["kayma"]) / x["oran"] - x.get("ses_kayma", 0.0), x["oran"]), limit=1 << 20, stdin=asyncio.subprocess.DEVNULL,
                    stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.DEVNULL)
                assert proc.stdout
                while not o.kapandi and (a["medya"] is o.medya or a["medya"] is o.sirada) and not await request.is_disconnected():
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
