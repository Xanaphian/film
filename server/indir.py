"""Çevrimdışı indirme: TorBox'taki videoyu telefona uygun, az yer kaplayan
biçime (720p ya da 480p H.264, stereo AAC, Matroska) çevirip doğrudan akıtır.

Sunucu diske hiçbir şey yazmaz: ffmpeg'in çıktısı parça parça telefona gider.
Telefon ilerlemeyi /api/indir/durum/<iş> ucundan sorar (sıkıştırılan süre).
Sunucu 4 çekirdekli olduğu için aynı anda en çok AYNI_ANDA iş çalışır;
fazlası 429 alır ve telefon biraz sonra yeniden dener.
"""

from __future__ import annotations

import asyncio
import json
import logging
import secrets
import subprocess
import time
from typing import Callable
from urllib.parse import urlparse

from fastapi import APIRouter, Depends, HTTPException, Request
from fastapi.responses import StreamingResponse
from pydantic import BaseModel, Field

log = logging.getLogger("naphian.indir")

# Yalnız TorBox akış adresleri (ffmpeg başka yerlere istek atmasın).
IZINLI = (".tb-cdn.st", ".torbox.app")
AYNI_ANDA = 2
EN_UZUN = 4 * 3600
# Bu kadar süre telefona veri gitmeyen iş ölü sayılır (yer tutmasın)
SESSIZ = 180
# kalite: (en çok yükseklik, crf, en yüksek bit hızı)
KALITE = {"720": (720, 27, "1300k"), "480": (480, 28, "750k")}

_isler: dict[str, dict] = {}


class IzlerIn(BaseModel):
    url: str = Field(max_length=2000)


def _ses_izleri(url: str) -> list[str]:
    r = subprocess.run(
        ["ffprobe", "-v", "error", "-rw_timeout", "8000000", "-select_streams", "a",
         "-show_entries", "stream=index:stream_tags=language", "-of", "json", url],
        capture_output=True, timeout=20, check=True)
    return [((s.get("tags") or {}).get("language") or "").lower() for s in json.loads(r.stdout).get("streams", [])]


class IndirIn(BaseModel):
    url: str = Field(max_length=2000)
    kalite: str = Field(default="720", pattern=r"^(720|480)$")
    # ses dili tercihi (ör. ["tur", "eng"]); yoksa dosyanın ilk ses izi
    diller: list[str] = Field(default_factory=list, max_length=6)


def _temizle() -> None:
    simdi = time.time()
    for j in _isler.values():
        if not j["bitti"] and simdi - j["son"] > SESSIZ:
            j.update(bitti=True, t=simdi)
    for k in [k for k, j in _isler.items() if j["bitti"] and simdi - j["t"] > 3600]:
        _isler.pop(k, None)


def _probe(url: str, diller: tuple[str, ...]) -> tuple[float, int | None]:
    """(süre, seçilecek ses izinin sırası). Ses yoksa sıra None."""
    r = subprocess.run(
        ["ffprobe", "-v", "error", "-rw_timeout", "15000000", "-show_entries",
         "format=duration:stream=codec_type:stream_tags=language", "-of", "json", url],
        capture_output=True, timeout=60, check=True)
    d = json.loads(r.stdout)
    sure = float(d["format"]["duration"])
    sesler = [s for s in d.get("streams", []) if s.get("codec_type") == "audio"]
    if not sesler:
        return sure, None
    for dil in diller:
        i = next((i for i, s in enumerate(sesler) if str((s.get("tags") or {}).get("language") or "").lower() == dil), None)
        if i is not None:
            return sure, i
    return sure, 0


def komut(url: str, kalite: str, ses: int | None) -> list[str]:
    boy, crf, tavan = KALITE[kalite]
    k = ["nice", "-n", "10", "ffmpeg", "-v", "error", "-nostats", "-progress", "pipe:2",
         "-reconnect", "1", "-reconnect_streamed", "1", "-reconnect_delay_max", "10",
         "-rw_timeout", "30000000", "-i", url,
         "-map", "0:v:0"]
    if ses is not None:
        k += ["-map", f"0:a:{ses}"]
    k += ["-vf", f"scale=-2:'min({boy},ih)':flags=bicubic",
          "-c:v", "libx264", "-preset", "veryfast", "-crf", str(crf),
          "-maxrate", tavan, "-bufsize", "2600k", "-profile:v", "high", "-pix_fmt", "yuv420p",
          "-g", "240", "-threads", "3"]
    if ses is not None:
        k += ["-c:a", "aac", "-b:a", "96k", "-ac", "2"]
    k += ["-sn", "-dn", "-max_muxing_queue_size", "2048", "-f", "matroska", "pipe:1"]
    return k


def make_router(current_account: Callable) -> APIRouter:
    r = APIRouter()

    @r.post("/api/ses/izler")
    async def ses_izler(body: IzlerIn, acc: int = Depends(current_account)):
        """Videodaki ses izlerinin dilleri, sırasıyla. Tarayıcı bunu kendisi göremez."""
        u = urlparse(body.url)
        if u.scheme != "https" or not (u.hostname or "").endswith(IZINLI):
            raise HTTPException(400, "Bu adres okunamaz")
        try:
            return {"diller": await asyncio.to_thread(_ses_izleri, body.url)}
        except Exception as e:  # noqa: BLE001
            log.warning("ses izleri: %s", type(e).__name__)
            raise HTTPException(502, "Video okunamadı") from None

    @r.post("/api/indir/akis")
    async def akis(body: IndirIn, request: Request, acc: int = Depends(current_account)):
        """Küçültülmüş videoyu akıtır. Yanıt başlıkları: X-Is (iş kimliği), X-Sure (sn)."""
        u = urlparse(body.url)
        if u.scheme != "https" or not (u.hostname or "").endswith(IZINLI):
            raise HTTPException(400, "Bu adres indirilemez")
        _temizle()
        calisan = [j for j in _isler.values() if not j["bitti"]]
        if any(j["acc"] == acc for j in calisan):
            raise HTTPException(429, "Bir indirme zaten sürüyor")
        if len(calisan) >= AYNI_ANDA:
            raise HTTPException(429, "Sunucu şu an meşgul, sırada")
        is_id = secrets.token_hex(8)
        # yer şimdiden ayrılır (ffprobe beklerken başka istek araya girmesin)
        _isler[is_id] = {"acc": acc, "sure": 0.0, "an": 0.0, "bitti": False, "basarili": False, "t": time.time(), "son": time.time(), "hata": ""}
        try:
            diller = tuple(d.strip().lower()[:8] for d in body.diller if d.strip())
            sure, ses = await asyncio.to_thread(_probe, body.url, diller)
        except Exception as e:  # noqa: BLE001
            _isler[is_id].update(bitti=True, hata="okunamadı")
            log.warning("indir probe: %s", type(e).__name__)
            raise HTTPException(502, "Video okunamadı, birazdan tekrar dene") from None
        except BaseException:
            # telefon bu sırada vazgeçti (istek iptal edildi): yer boşalsın
            _isler[is_id].update(bitti=True, t=time.time())
            raise
        if sure <= 0 or sure > EN_UZUN:
            _isler[is_id].update(bitti=True)
            raise HTTPException(400, "Bu video indirilemeyecek kadar uzun")
        _isler[is_id]["sure"] = sure

        try:
            proc = await asyncio.create_subprocess_exec(
                *komut(body.url, body.kalite, ses),
                stdin=asyncio.subprocess.DEVNULL, stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE)
        except BaseException:
            _isler[is_id].update(bitti=True, t=time.time())
            raise
        is_ = _isler[is_id]

        async def ilerleme():
            assert proc.stderr
            async for satir in proc.stderr:
                if satir.startswith(b"out_time_us="):
                    try:
                        is_["an"] = max(0.0, int(satir[12:].strip()) / 1e6)
                    except ValueError:
                        pass
                elif not satir.startswith((b"frame=", b"fps=", b"stream_", b"bitrate=", b"total_size=", b"out_time",
                                           b"dup_frames=", b"drop_frames=", b"speed=", b"progress=")):
                    is_["hata"] = satir.decode("utf-8", "replace").strip()[:300]

        gorev = asyncio.create_task(ilerleme())

        async def govde():
            try:
                assert proc.stdout
                while True:
                    # Kopan bağlantıda gönderim hata vermez, sessizce yutulur:
                    # telefon gitti mi diye her parçada açıkça sorulur, yoksa
                    # ffmpeg videonun sonuna kadar boşuna çalışır.
                    if await request.is_disconnected():
                        log.info("indir: telefon bağlantıyı kesti")
                        break
                    parca = await proc.stdout.read(256 * 1024)
                    if not parca:
                        break
                    is_["son"] = time.time()
                    yield parca
            finally:
                # Telefon bağlantıyı kesince bu blok iptal edilerek çalışır:
                # yer, ilk await'ten ÖNCE bırakılmalı (yoksa iş sonsuza dek
                # "sürüyor" sayılır ve hesap bir daha indiremez).
                is_.update(bitti=True, t=time.time())
                if proc.returncode is None:
                    try:
                        proc.kill()
                    except ProcessLookupError:
                        pass
                await proc.wait()
                try:
                    await asyncio.wait_for(gorev, 5)
                except (asyncio.TimeoutError, asyncio.CancelledError):
                    gorev.cancel()
                is_.update(bitti=True, basarili=proc.returncode == 0, t=time.time())
                if proc.returncode != 0 and is_["hata"]:
                    log.warning("indir ffmpeg: %s", is_["hata"])

        return StreamingResponse(govde(), media_type="video/x-matroska", headers={
            "X-Is": is_id, "X-Sure": f"{sure:.1f}", "X-Accel-Buffering": "no", "Cache-Control": "no-store"})

    @r.get("/api/indir/durum/{is_id}")
    def durum(is_id: str, acc: int = Depends(current_account)):
        """İşin ilerlemesi: yuzde (0..1), bitti, basarili."""
        j = _isler.get(is_id)
        if not j or j["acc"] != acc:
            raise HTTPException(404, "İş bulunamadı")
        y = min(1.0, j["an"] / j["sure"]) if j["sure"] > 0 else 0.0
        return {"yuzde": round(y, 4), "bitti": j["bitti"], "basarili": j["basarili"]}

    return r
