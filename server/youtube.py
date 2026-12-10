"""YouTube araması ve oynatması sunucuda (10.12.2026).

Uygulama (masaüstü ve ileride telefon) YouTube için yt-dlp çalıştırmaz; her şey
bu sunucuda olur:

  GET /api/youtube/ara?q=...&n=8      → arama sonuçları (id, başlık, kanal, süre, izlenme)
  GET /api/youtube/hazirla/{video_id} → { video, audio, title, duration }: oynatıcıya
                                         verilecek akış adresleri (bu sunucuda)
  GET /api/youtube/akis/{anahtar}/{v|a} → videonun/sesin kendisi, Range destekli

YouTube'un verdiği googlevideo adresleri isteği yapan IP'ye bağlıdır (ip=...), bu
yüzden adresi istemciye vermek yetmez: görüntü ve ses bu sunucudan akıtılır.
Akış adresindeki anahtar tahmin edilemez ve googlevideo adresiyle birlikte sona
erer; oynatıcılar başlık gönderemeyebileceği için akış ucu oturum jetonu istemez.
"""

from __future__ import annotations

import logging
import secrets
import threading
import time
from typing import Any, Callable

import httpx
from fastapi import APIRouter, Depends, HTTPException, Request
from fastapi.responses import Response, StreamingResponse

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
        return (1 if f.get("ext") == "m4a" else 0, f.get("abr") or f.get("tbr") or 0)

    if videolar and sesler:
        return max(videolar, key=vpuan), max(sesler, key=apuan)
    if birlesik:
        return max(birlesik, key=vpuan), None
    return None, None


def _kaynak(f: dict) -> dict:
    return {
        "url": f["url"],
        "headers": dict(f.get("http_headers") or {}),
        "boyut": f.get("filesize") or f.get("filesize_approx") or None,
        "tur": f"{'video' if f.get('vcodec') not in (None, 'none') else 'audio'}/{f.get('ext') or 'mp4'}",
    }


def _coz(video_id: str) -> dict:
    from yt_dlp import YoutubeDL

    with YoutubeDL(_ydl_ayar()) as ydl:
        info = ydl.extract_info(f"https://www.youtube.com/watch?v={video_id}", download=False) or {}
    v, a = _bicim_sec(info.get("formats") or [])
    if not v:
        raise HTTPException(502, "Bu video için oynatılabilir akış bulunamadı")
    anahtar = secrets.token_urlsafe(24)
    # googlevideo adresleri ~6 saat geçerli; biraz önce bitir
    bitis = time.time() + 5 * 3600
    with _kilit:
        _akis[anahtar] = {"v": _kaynak(v), "a": _kaynak(a) if a else None, "bitis": bitis}
        for k in [k for k, x in _akis.items() if x["bitis"] < time.time()]:
            del _akis[k]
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
    def hazirla(video_id: str, acc: int = Depends(current_account)):
        if not (6 <= len(video_id) <= 20) or not set(video_id) <= VIDEO_ID:
            raise HTTPException(400, "Geçersiz video")
        with _kilit:
            hit = _hazir.get(video_id)
        if hit and hit[0] > time.time():
            return hit[1]
        _kota(acc, "hazirla", GUNLUK_HAZIRLAMA)
        try:
            yanit = _coz(video_id)
        except HTTPException:
            raise
        except Exception as e:
            log.warning("youtube çözme %s: %s", video_id, e)
            raise HTTPException(502, "YouTube videosu açılamadı")
        with _kilit:
            # aynı video kısa süre içinde tekrar açılırsa aynı akış kullanılır
            _hazir[video_id] = (time.time() + 3 * 3600, yanit)
        return yanit

    @r.api_route("/api/youtube/akis/{anahtar}/{parca}", methods=["GET", "HEAD"])
    async def akis(anahtar: str, parca: str, request: Request):
        with _kilit:
            kayit = _akis.get(anahtar)
        if not kayit or kayit["bitis"] < time.time() or parca not in ("v", "a"):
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
