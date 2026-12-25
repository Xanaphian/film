"""YouTube araması ve oynatması sunucuda (10.12.2026).

Uygulama (masaüstü ve ileride telefon) YouTube için yt-dlp çalıştırmaz; her şey
bu sunucuda olur:

  GET /api/youtube/ara?q=...&n=8      → arama sonuçları (id, başlık, kanal, süre, izlenme)
  GET /api/youtube/hazirla/{video_id} → { video, audio, title, duration }: oynatıcıya
                                         verilecek akış adresleri (bu sunucuda)
                                         (?tek=1: görüntü+ses tek HLS adresinde, TV ve tarayıcı için;
                                         ?tek=2: aynısı tek mp4 dosyası olarak, HLS çalamayan cihaza)
  GET /api/youtube/akis/{anahtar}/{v|a} → videonun/sesin kendisi, Range destekli
  GET /api/youtube/canli/{anahtar}/...  → canlı yayın (HLS): listeler ve parçalar

YouTube'un verdiği googlevideo adresleri isteği yapan IP'ye bağlıdır (ip=...), bu
yüzden adresi istemciye vermek yetmez: görüntü ve ses bu sunucudan akıtılır.
Akış adresindeki anahtar tahmin edilemez ve googlevideo adresiyle birlikte sona
erer; oynatıcılar başlık gönderemeyebileceği için akış ucu oturum jetonu istemez.
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import logging
import re
import secrets
import threading
import time
from typing import Any, Callable
from urllib.parse import urljoin, urlparse

import httpx
from fastapi import APIRouter, Depends, HTTPException, Request
from fastapi.responses import Response, StreamingResponse

from dublaj_dizin import KANALLAR

log = logging.getLogger("naphian.youtube")

ARAMA_ONBELLEK_SN = 3600
GUNLUK_HAZIRLAMA = 300          # hesap başına günde en çok bu kadar video açılır
GUNLUK_ARAMA = 1500
PARCA = 8 * 1024 * 1024         # googlevideo'dan bu büyüklükte parçalarla çekilir (yavaşlatmayı önler)
VIDEO_ID = set("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-")

_kilit = threading.Lock()
_arama: dict[tuple[str, int], tuple[float, list[dict]]] = {}
_akis: dict[str, dict[str, Any]] = {}          # anahtar → {v, a, bitis}
_hazir: dict[str, tuple[float, dict]] = {}      # video_id → (bitis, yanıt) aynı videoyu tekrar çözmemek için
_sayac: dict[tuple[int, str, str], int] = {}    # (hesap, gün, tür) → adet


def _gun() -> str:
    return time.strftime("%Y-%m-%d")


def _kota(hesap: int, tur: str, sinir: int) -> None:
    anahtar = (hesap, _gun(), tur)
    with _kilit:
        n = _sayac.get(anahtar, 0)
        if n >= sinir:
            raise HTTPException(429, "Bugünlük YouTube sınırına ulaştın, yarın tekrar dene")
        _sayac[anahtar] = n + 1
        if len(_sayac) > 20000:
            bugun = _gun()
            for k in [k for k in _sayac if k[1] != bugun]:
                del _sayac[k]


def _ydl_ayar(**ek: Any) -> dict:
    ayar = {
        "quiet": True,
        "no_warnings": True,
        "noplaylist": True,
        "skip_download": True,
        # servis ProtectSystem=strict ile çalışır: ev klasörüne önbellek yazılamaz
        "cachedir": False,
        # YouTube imza çözümü için JS çalıştırıcısı (sunucuda node kurulu)
        "js_runtimes": {"node": {}, "deno": {}},
    }
    ayar.update(ek)
    return ayar


def _ara(q: str, n: int) -> list[dict]:
    from yt_dlp import YoutubeDL

    with YoutubeDL(_ydl_ayar(extract_flat="in_playlist")) as ydl:
        info = ydl.extract_info(f"ytsearch{n}:{q}", download=False) or {}
    out = []
    for e in info.get("entries") or []:
        if not e or not e.get("id"):
            continue
        out.append({
            "id": e["id"],
            "title": e.get("title") or "",
            "channel": e.get("channel") or e.get("uploader") or "",
            "duration": e.get("duration") or 0,
            "view_count": e.get("view_count") or 0,
        })
    return out


def _bicim_sec(formatlar: list[dict]) -> tuple[dict | None, dict | None]:
    """En iyi ≤1080p görüntü + en iyi ses; ayrı akış yoksa ikisi bir arada olan."""

    def http(f: dict) -> bool:
        return (f.get("protocol") or "").startswith("http") and bool(f.get("url"))

    videolar = [f for f in formatlar if http(f) and f.get("vcodec") not in (None, "none")
                and f.get("acodec") in (None, "none") and (f.get("height") or 0) <= 1080]
    sesler = [f for f in formatlar if http(f) and f.get("acodec") not in (None, "none")
              and f.get("vcodec") in (None, "none")]
    birlesik = [f for f in formatlar if http(f) and f.get("acodec") not in (None, "none")
                and f.get("vcodec") not in (None, "none")]

    def vpuan(f: dict) -> tuple:
        # yükseklik, sonra telefonların da açtığı h264, sonra bit hızı
        return (f.get("height") or 0, 1 if str(f.get("vcodec", "")).startswith("avc1") else 0, f.get("tbr") or 0)

    def apuan(f: dict) -> tuple:
        # çok sesli videoda yapay çeviri değil videonun kendi sesi
        return (f.get("language_preference") or -1, 1 if f.get("ext") == "m4a" else 0, f.get("abr") or f.get("tbr") or 0)

    if videolar and sesler:
        return max(videolar, key=vpuan), max(sesler, key=apuan)
    if birlesik:
        return max(birlesik, key=vpuan), None
    return None, None


def _kaynak(f: dict) -> dict:
    return {
        "url": f["url"],
        "headers": dict(f.get("http_headers") or {}),
        "boyut": f.get("filesize") or None,   # tahmini boyut (filesize_approx) akışı yarıda keser
        "tur": f"{'video' if f.get('vcodec') not in (None, 'none') else 'audio'}/{f.get('ext') or 'mp4'}",
    }


# ----- canlı yayın: HLS listeleri ve parçaları da sunucudan akar. Parça adresi
# yayının anahtarıyla imzalanır; böylece bu uç başka adresler için kullanılamaz.


def _canli_host(url: str) -> bool:
    u = urlparse(url)
    h = u.hostname or ""
    return u.scheme == "https" and h.endswith((".googlevideo.com", ".youtube.com"))


def _imza(anahtar: str, url: str) -> str:
    return hmac.new(anahtar.encode(), url.encode(), hashlib.sha256).hexdigest()[:32]


def _parca_yolu(anahtar: str, url: str) -> str:
    b = base64.urlsafe_b64encode(url.encode()).decode().rstrip("=")
    # ffmpeg (mpv) uzantısı tanıdık olmayan parçaları açmaz
    uz = "m3u8" if "/hls_playlist/" in url or urlparse(url).path.endswith(".m3u8") else "ts"
    return f"/api/youtube/canli/{anahtar}/{_imza(anahtar, url)}.{uz}?u={b}"


def liste_cevir(metin: str, kok: str, anahtar: str) -> str:
    """HLS listesindeki adresleri bu sunucudaki imzalı adreslere çevirir."""
    out = []
    for satir in metin.splitlines():
        if satir and not satir.startswith("#"):
            satir = _parca_yolu(anahtar, urljoin(kok, satir))
        elif 'URI="' in satir:
            satir = re.sub(r'URI="([^"]+)"', lambda m: f'URI="{_parca_yolu(anahtar, urljoin(kok, m[1]))}"', satir)
        out.append(satir)
    return "\n".join(out) + "\n"


def _coz_canli(info: dict, canli: bool = True) -> dict:
    """Canlı yayında (ve uzun videolarda) görüntü ve ses ayrı HLS listeleridir: ikisini birleştiren ana
    listeyi biz yazarız (tarayıcıların da çözdüğü h264 + AAC)."""
    hls = [f for f in info.get("formats") or [] if (f.get("protocol") or "").startswith("m3u8") and f.get("url")]
    goruntu = [f for f in hls if str(f.get("vcodec") or "").startswith("avc1") and 360 <= (f.get("height") or 0) <= 1080]
    # sesli biçimlerin kodeği bilinmez; 234 yüksek, 233 düşük bit hızlı AAC
    if not canli:   # bazı cihazlar en düşükten başlayıp orada kalıyor
        goruntu = [f for f in goruntu if f["height"] >= 480] or goruntu
    sesler = sorted((f for f in hls if f.get("vcodec") == "none"),
                    key=lambda f: (f.get("language_preference") or -1, str(f.get("format_id"))), reverse=True)
    birlesik = [f for f in goruntu if f.get("acodec") not in (None, "none")]
    if not goruntu or not (sesler or birlesik):
        raise HTTPException(502, "Bu yayın burada oynatılamıyor")
    anahtar = secrets.token_urlsafe(24)
    satir = ["#EXTM3U", "#EXT-X-INDEPENDENT-SEGMENTS"]
    if not birlesik:
        satir.append('#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="ses",NAME="Ses",DEFAULT=YES,AUTOSELECT=YES,URI="'
                     + _parca_yolu(anahtar, sesler[0]["url"]) + '"')
    secilen = sorted({f["height"]: f for f in birlesik or goruntu}.values(), key=lambda f: -f["height"])
    for f in secilen:
        ek = "" if birlesik else ',AUDIO="ses"'
        satir.append(f'#EXT-X-STREAM-INF:BANDWIDTH={int((f.get("tbr") or 3000) * 1000) + 160000},'
                     f'CODECS="{f["vcodec"]},mp4a.40.2",RESOLUTION={f.get("width") or f["height"] * 16 // 9}x{f["height"]}{ek}')
        satir.append(_parca_yolu(anahtar, f["url"]))
    bitis = time.time() + 5 * 3600
    with _kilit:
        _akis[anahtar] = {"canli": "\n".join(satir) + "\n", "v": None, "a": None, "bitis": bitis}
    return {"video": f"/api/youtube/canli/{anahtar}/liste.m3u8", "audio": None, "canli": canli,
            "title": info.get("title") or "", "duration": 0 if canli else info.get("duration") or 0, "height": secilen[0]["height"], "bitis": int(bitis)}


# YouTube sunucudan giriş/robot doğrulaması isteyince ısrar edilmez: bir süre hiç
# sorulmaz, uygulamalar öteki yola geçer (web'de YouTube'un gömülü oynatıcısı).
DINLENME_SN = 300
_dinlen = 0.0


def _dogrulama_istedi(e: Exception) -> bool:
    return "not a bot" in str(e) or "HTTP Error 429" in str(e)


def _coz_hls(info: dict) -> dict:
    """Görüntü ve sesi bir arada olan HLS: televizyonun ve tarayıcının tek adresle
    çaldığı biçim. Çok sesli videoda videonun kendi sesi (Türkçe kanalda Türkçe) seçilir."""
    f = [x for x in info.get("formats") or [] if (x.get("protocol") or "").startswith("m3u8") and x.get("url")
         and str(x.get("vcodec") or "").startswith("avc1") and x.get("acodec") not in (None, "none")
         and 240 <= (x.get("height") or 0) <= 1080]
    if not f:
        return _coz_canli(info, canli=False)   # uzun videolarda ses ayrı listededir
    # bazı cihazlar en düşükten başlayıp orada kalıyor
    f = [x for x in f if x["height"] >= 480] or f
    ses = max(x.get("language_preference") or -1 for x in f)
    secilen = sorted({x["height"]: x for x in f if (x.get("language_preference") or -1) == ses}.values(), key=lambda x: -x["height"])
    anahtar = secrets.token_urlsafe(24)
    satir = ["#EXTM3U", "#EXT-X-INDEPENDENT-SEGMENTS"]
    for x in secilen:
        satir.append(f'#EXT-X-STREAM-INF:BANDWIDTH={int((x.get("tbr") or 3000) * 1000) + 160000},CODECS="{x["vcodec"]},{x["acodec"]}",'
                     f'RESOLUTION={x.get("width") or x["height"] * 16 // 9}x{x["height"]}')
        satir.append(_parca_yolu(anahtar, x["url"]))
    bitis = time.time() + 5 * 3600
    with _kilit:
        _akis[anahtar] = {"canli": "\n".join(satir) + "\n", "v": None, "a": None, "bitis": bitis}
    return {"video": f"/api/youtube/canli/{anahtar}/liste.m3u8", "audio": None, "title": info.get("title") or "",
            "duration": info.get("duration") or 0, "height": secilen[0]["height"], "bitis": int(bitis)}


def _turkce_ses(info: dict) -> None:
    """Çok dilli resmî kanalın Türkçe dublajlı videosunda yalnız Türkçe sesi bırakır. İstenen
    biçimde Türkçesi yoksa video açılmaz; istemci sıradaki yola (YouTube oynatıcısı) geçer."""
    k = KANALLAR.get(info.get("channel_id") or "")
    formatlar = info.get("formats") or []

    def turkce(f: dict) -> bool:
        return str(f.get("language") or "").split("-")[0] == "tr"

    if k and k.cok_dilli and any(map(turkce, formatlar)):
        info["formats"] = [f for f in formatlar if f.get("acodec") == "none" or turkce(f)]


def _coz(video_id: str, tek: int = 0) -> dict:
    from yt_dlp import YoutubeDL

    with YoutubeDL(_ydl_ayar()) as ydl:
        info = ydl.extract_info(f"https://www.youtube.com/watch?v={video_id}", download=False) or {}
    if info.get("is_live") or info.get("live_status") == "is_live":
        return _coz_canli(info)
    _turkce_ses(info)
    if tek == 1:
        return _coz_hls(info)
    formatlar = info.get("formats") or []
    if tek:   # görüntü+ses tek mp4 dosyasında (düşük çözünürlük, her cihaz çalar)
        formatlar = [f for f in formatlar if f.get("vcodec") not in (None, "none") and f.get("acodec") not in (None, "none")]
    v, a = _bicim_sec(formatlar)
    if not v:
        raise HTTPException(502, "Bu video için oynatılabilir akış bulunamadı")
    anahtar = secrets.token_urlsafe(24)
    # googlevideo adresleri ~6 saat geçerli; biraz önce bitir
    bitis = time.time() + 5 * 3600
    with _kilit:
        _akis[anahtar] = {"v": _kaynak(v), "a": _kaynak(a) if a else None, "bitis": bitis}
    kok = f"/api/youtube/akis/{anahtar}"
    return {
        "video": f"{kok}/v",
        "audio": f"{kok}/a" if a else None,
        "title": info.get("title") or "",
        "duration": info.get("duration") or 0,
        "height": v.get("height") or 0,
        "bitis": int(bitis),
    }


async def _boyut(istemci: httpx.AsyncClient, k: dict) -> int | None:
    if k.get("boyut"):
        return int(k["boyut"])
    r = await istemci.get(k["url"], headers={**k["headers"], "Range": "bytes=0-0"})
    cr = r.headers.get("content-range", "")
    if "/" in cr and cr.rsplit("/", 1)[1].isdigit():
        k["boyut"] = int(cr.rsplit("/", 1)[1])
        return k["boyut"]
    return None


def make_router(current_account: Callable[..., int]) -> APIRouter:
    r = APIRouter()

    @r.get("/api/youtube/ara")
    def ara(q: str, n: int = 8, acc: int = Depends(current_account)):
        q = q.strip()[:200]
        n = max(1, min(20, n))
        if not q:
            raise HTTPException(400, "Arama boş")
        anahtar = (q.lower(), n)
        with _kilit:
            hit = _arama.get(anahtar)
        if hit and hit[0] > time.time():
            return {"entries": hit[1]}
        _kota(acc, "ara", GUNLUK_ARAMA)
        try:
            sonuc = _ara(q, n)
        except Exception as e:  # yt-dlp hataları çok çeşitli
            log.warning("youtube arama: %s", e)
            raise HTTPException(502, "YouTube araması başarısız")
        with _kilit:
            _arama[anahtar] = (time.time() + ARAMA_ONBELLEK_SN, sonuc)
            if len(_arama) > 2000:
                _arama.clear()
        return {"entries": sonuc}

    @r.get("/api/youtube/hazirla/{video_id}")
    def hazirla(video_id: str, tek: int = 0, acc: int = Depends(current_account)):
        if not (6 <= len(video_id) <= 20) or not set(video_id) <= VIDEO_ID:
            raise HTTPException(400, "Geçersiz video")
        with _kilit:
            hit = _hazir.get(f"{video_id}/{tek}")
        if hit and hit[0] > time.time():
            return hit[1]
        global _dinlen
        if time.time() < _dinlen:
            raise HTTPException(503, "YouTube şu an sunucuya video vermiyor")
        _kota(acc, "hazirla", GUNLUK_HAZIRLAMA)
        try:
            yanit = _coz(video_id, tek)
        except HTTPException:
            raise
        except Exception as e:
            log.warning("youtube çözme %s: %s", video_id, e)
            if _dogrulama_istedi(e):
                _dinlen = time.time() + DINLENME_SN
                raise HTTPException(503, "YouTube şu an sunucuya video vermiyor")
            raise HTTPException(502, "YouTube videosu açılamadı")
        with _kilit:
            for k in [k for k, x in _akis.items() if x["bitis"] < time.time()]:
                del _akis[k]
            for k in [k for k, x in _hazir.items() if x[0] < time.time()]:
                del _hazir[k]
            # aynı video kısa süre içinde tekrar açılırsa aynı akış kullanılır
            # (canlı yayın bitebilir: o kısa süre saklanır)
            _hazir[f"{video_id}/{tek}"] = (time.time() + (600 if yanit.get("canli") else 3 * 3600), yanit)
        return yanit

    @r.get("/api/youtube/canli/{anahtar}/{parca}")
    async def canli(anahtar: str, parca: str, u: str = ""):
        with _kilit:
            kayit = _akis.get(anahtar)
        if not kayit or "canli" not in kayit or kayit["bitis"] < time.time():
            raise HTTPException(404, "Yayın bulunamadı ya da süresi doldu")
        if parca == "liste.m3u8":
            return Response(kayit["canli"], media_type="application/vnd.apple.mpegurl", headers={"Cache-Control": "no-store"})
        try:
            url = base64.urlsafe_b64decode(u + "=" * (-len(u) % 4)).decode()
        except ValueError:
            raise HTTPException(400, "Geçersiz adres")
        if not hmac.compare_digest(parca.rsplit(".", 1)[0].encode(), _imza(anahtar, url).encode()):
            raise HTTPException(403, "Geçersiz adres")
        if not _canli_host(url):
            raise HTTPException(403, "Geçersiz adres")
        istemci = httpx.AsyncClient(timeout=httpx.Timeout(20.0), follow_redirects=True)
        try:
            y = await istemci.send(istemci.build_request("GET", url), stream=True)
            if y.status_code != 200:
                raise HTTPException(502, "Yayın parçası alınamadı")
            tur = y.headers.get("content-type", "")
            if "mpegurl" in tur.lower() or urlparse(url).path.endswith(".m3u8"):
                metin = (await y.aread()).decode("utf-8", "replace")
                await istemci.aclose()
                return Response(liste_cevir(metin, str(y.url), anahtar), media_type="application/vnd.apple.mpegurl",
                                headers={"Cache-Control": "no-store"})
        except httpx.HTTPError:
            await istemci.aclose()
            raise HTTPException(502, "Yayın parçası alınamadı")
        except HTTPException:
            await istemci.aclose()
            raise

        async def gonder():
            try:
                async for blok in y.aiter_bytes(128 * 1024):
                    yield blok
            finally:
                await y.aclose()
                await istemci.aclose()

        return StreamingResponse(gonder(), media_type=tur or "video/mp2t", headers={"Cache-Control": "no-store"})

    @r.api_route("/api/youtube/akis/{anahtar}/{parca}", methods=["GET", "HEAD"])
    async def akis(anahtar: str, parca: str, request: Request):
        with _kilit:
            kayit = _akis.get(anahtar)
        if not kayit or kayit["bitis"] < time.time() or parca not in ("v", "a") or "canli" in kayit:
            raise HTTPException(404, "Akış bulunamadı ya da süresi doldu")
        k = kayit[parca]
        if not k:
            raise HTTPException(404, "Bu videonun ayrı ses akışı yok")

        istemci = httpx.AsyncClient(timeout=httpx.Timeout(30.0, read=60.0), follow_redirects=True)
        try:
            boyut = await _boyut(istemci, k)
        except Exception:
            await istemci.aclose()
            raise HTTPException(502, "YouTube akışı alınamadı")
        if not boyut:
            await istemci.aclose()
            raise HTTPException(502, "YouTube akışının boyutu alınamadı")

        bas, son = 0, boyut - 1
        aralik = request.headers.get("range", "")
        kismi = False
        if aralik.startswith("bytes="):
            a, _, b = aralik[6:].split(",")[0].partition("-")
            try:
                if a:
                    bas = int(a)
                    son = min(int(b), boyut - 1) if b else boyut - 1
                elif b:      # son N bayt
                    bas, son = max(0, boyut - int(b)), boyut - 1
                kismi = True
            except ValueError:
                pass
        if bas > son or bas >= boyut:
            await istemci.aclose()
            return Response(status_code=416, headers={"Content-Range": f"bytes */{boyut}"})

        basliklar = {
            "Accept-Ranges": "bytes",
            "Content-Length": str(son - bas + 1),
            "Content-Type": k["tur"],
            "Cache-Control": "no-store",
        }
        if kismi:
            basliklar["Content-Range"] = f"bytes {bas}-{son}/{boyut}"
        if request.method == "HEAD":
            await istemci.aclose()
            return Response(status_code=206 if kismi else 200, headers=basliklar)

        async def gonder():
            try:
                konum = bas
                while konum <= son:
                    bitir = min(son, konum + PARCA - 1)
                    async with istemci.stream("GET", k["url"], headers={**k["headers"], "Range": f"bytes={konum}-{bitir}"}) as y:
                        if y.status_code not in (200, 206):
                            log.warning("googlevideo %s", y.status_code)
                            return
                        async for blok in y.aiter_bytes(256 * 1024):
                            yield blok
                    konum = bitir + 1
            finally:
                await istemci.aclose()

        return StreamingResponse(gonder(), status_code=206 if kismi else 200, headers=basliklar)

    return r
