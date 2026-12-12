"""Video aktarma: televizyondaki film takıldığında yedek yol.

Televizyon filmi normalde doğrudan depodan (TorBox CDN) oynatır. Bazı evlerde o yol
saatlerce tıkanıyor, bu sunucuya giden yol ise açık kalıyor. O zaman video buradan geçer.

  POST /api/tv/aktarma {url}    → {"yol": "/api/tv/aktar/<anahtar>"}
  GET  /api/tv/aktar/<anahtar>  → videonun kendisi, Range destekli

Oynatıcı başlık gönderemediği için akış ucu oturum istemez: anahtar tahmin edilemez,
süresi dolar ve yalnız depo adreslerine açılır.
"""

from __future__ import annotations

import asyncio
import logging
import re
import secrets
import time
from collections import Counter
from typing import Callable
from urllib.parse import urlparse

import httpx
from fastapi import APIRouter, Depends, HTTPException, Request
from fastapi.responses import Response, StreamingResponse
from pydantic import BaseModel, Field

log = logging.getLogger("naphian")

IZINLI = (".tb-cdn.st", ".torbox.app")
OMUR = 12 * 3600
HESAP_AKIS = 8          # bir hesabın aynı anda açık akışı (oynatıcı birkaç bağlantı açar)
TOPLAM_AKIS = 60
DENEME = 6              # ilerleme olmadan art arda yeniden bağlanma

_kayit: dict[str, tuple[str, int, float]] = {}      # anahtar → (adres, hesap, bitiş)
_acik: Counter = Counter()


class AktarIn(BaseModel):
    url: str = Field(max_length=2000)


def izinli(url: str) -> bool:
    try:
        u = urlparse(url)
        return u.scheme == "https" and (u.hostname or "").endswith(IZINLI) and u.port in (None, 443)
    except ValueError:
        return False


def make_router(current_account: Callable[..., int]) -> APIRouter:
    r = APIRouter()

    # nginx sondaki "/" yüzünden /api/tv/aktar isteğini yönlendiriyor: hazırlama ucunun adı ayrı
    @r.post("/api/tv/aktarma")
    def hazirla(b: AktarIn, acc: int = Depends(current_account)):
        if not izinli(b.url):
            raise HTTPException(400, "Bu adres aktarılamaz")
        simdi = time.time()
        for k in [k for k, x in list(_kayit.items()) if x[2] < simdi]:
            _kayit.pop(k, None)
        anahtar = secrets.token_urlsafe(24)
        _kayit[anahtar] = (b.url, acc, simdi + OMUR)
        return {"yol": f"/api/tv/aktar/{anahtar}"}

    @r.api_route("/api/tv/aktar/{anahtar}", methods=["GET", "HEAD"])
    async def aktar(anahtar: str, request: Request):
        url, acc, bitis = _kayit.get(anahtar, ("", 0, 0.0))
        if bitis < time.time():
            raise HTTPException(404, "Akış bulunamadı ya da süresi doldu")
        if _acik[acc] >= HESAP_AKIS or sum(_acik.values()) >= TOPLAM_AKIS:
            raise HTTPException(429, "Aynı anda çok fazla akış açık")
        aralik = request.headers.get("range", "")
        if not re.fullmatch(r"bytes=(\d+-\d*|-\d+)", aralik):
            aralik = ""
        istemci = httpx.AsyncClient(timeout=httpx.Timeout(15.0, read=20.0), follow_redirects=False)

        async def baglan(ar: str) -> httpx.Response:
            # sıkıştırma istenmez: baytlar olduğu gibi geçmeli
            return await istemci.send(istemci.build_request("GET", url, headers={"Range": ar, "Accept-Encoding": "identity"}), stream=True)

        y = None
        try:
            for n in range(3):
                try:
                    y = await baglan(aralik or "bytes=0-")
                    break
                except httpx.HTTPError:
                    if n == 2:
                        raise
                    await asyncio.sleep(0.5)
            if y.status_code == 416:
                await y.aclose()
                await istemci.aclose()
                return Response(status_code=416, headers={"Content-Range": y.headers.get("content-range", "bytes */*")})
            m = re.fullmatch(r"bytes (\d+)-(\d+)/(\d+)", y.headers.get("content-range", ""))
            if y.status_code != 206 or not m:
                raise ValueError(f"depo {y.status_code}")
        except (httpx.HTTPError, ValueError) as e:
            if y is not None:
                await y.aclose()
            await istemci.aclose()
            log.warning("tv aktarma acilamadi: %s", type(e).__name__ if isinstance(e, httpx.HTTPError) else e)
            raise HTTPException(502, "Video deposuna ulaşılamadı")

        bas, son, boyut = (int(x) for x in m.groups())
        basliklar = {
            "Accept-Ranges": "bytes",
            "Content-Length": str(son - bas + 1),
            "Content-Type": y.headers.get("content-type", "application/octet-stream"),
            "Cache-Control": "no-store",
        }
        if aralik:
            basliklar["Content-Range"] = f"bytes {bas}-{son}/{boyut}"
        durum = 206 if aralik else 200
        if request.method == "HEAD":
            await y.aclose()
            await istemci.aclose()
            return Response(status_code=durum, headers=basliklar)

        async def gonder():
            akis, konum, hata, t0 = y, bas, 0, time.time()
            _acik[acc] += 1
            try:
                while konum <= son:
                    try:
                        if akis is None:
                            akis = await baglan(f"bytes={konum}-{son}")
                            if akis.status_code != 206:
                                return
                        async for blok in akis.aiter_raw(128 * 1024):
                            konum += len(blok)
                            hata = 0
                            yield blok
                    except httpx.HTTPError:
                        pass
                    # depo bağlantıyı yarıda kestiyse oynatıcıya sezdirmeden kalan yerden sürdür
                    if konum <= son:
                        hata += 1
                        if hata > DENEME:
                            return
                        if akis is not None:
                            await akis.aclose()
                        akis = None
                        await asyncio.sleep(min(hata, 4) * 0.5)
            finally:
                _acik[acc] -= 1
                if _acik[acc] <= 0:
                    del _acik[acc]
                gecen = time.time() - t0
                if konum - bas > 1_000_000:
                    log.info("tv aktarma %.1f MB %.0f sn %.1f Mbit/sn", (konum - bas) / 1e6, gecen, (konum - bas) * 8e-6 / max(gecen, 0.1))
                if akis is not None:
                    await akis.aclose()
                await istemci.aclose()

        return StreamingResponse(gonder(), status_code=durum, headers=basliklar)

    return r
