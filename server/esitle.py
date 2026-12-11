"""Altyazıyı videonun sesine göre eşitler.

Akış adresinden ffmpeg ile filmin farklı yerlerinden birkaç kısa ses parçası
alınır (yalnız o parçalar indirilir), konuşma anları webrtcvad ile bulunur ve
altyazının zaman çizelgesi bu konuşmalara en iyi oturan kaymaya (gerekirse kare
hızı oranına, 23.976 ↔ 25) getirilir. Çok kanallı seste yalnız orta kanal
(diyalog) dinlenir; müzik ve efektler karışmaz.
"""
from __future__ import annotations

import json
import re
import subprocess
from concurrent.futures import ThreadPoolExecutor

import numpy as np
import webrtcvad

SR = 16000
KARE = 0.02  # 20 ms
PARCA_SN = 30  # her ses parçasının uzunluğu
PARCA_SAYISI = 6
EN_COK_KAYMA = 30.0  # aranan kayma aralığı (± sn)
ORANLAR = (1.0, 25 / 23.976, 23.976 / 25, 24 / 23.976, 23.976 / 24, 25 / 24, 24 / 25)
_ZAMAN = re.compile(r"(\d{1,2}):(\d{2}):(\d{2})[,.](\d{1,3})\s*-->\s*(\d{1,2}):(\d{2}):(\d{2})[,.](\d{1,3})")


def _probe(url: str, diller: tuple[str, ...]) -> tuple[float, int, int]:
    """(süre, ses izi sırası, kanal sayısı). Oynatıcının da seçeceği dildeki iz
    (tercih sırasıyla), yoksa ilk ses izi."""
    r = subprocess.run(
        ["ffprobe", "-v", "error", "-rw_timeout", "15000000", "-show_entries",
         "format=duration:stream=codec_type,channels:stream_tags=language", "-of", "json", url],
        capture_output=True, timeout=30, check=True)
    d = json.loads(r.stdout)
    sure = float(d["format"]["duration"])
    sesler = [s for s in d.get("streams", []) if s.get("codec_type") == "audio"]
    if not sesler:
        raise ValueError("videoda ses yok")
    sira = 0
    for dil in diller:
        i = next((i for i, s in enumerate(sesler) if (s.get("tags") or {}).get("language") == dil), None)
        if i is not None:
            sira = i
            break
    return sure, sira, int(sesler[sira].get("channels") or 2)


def _ses(url: str, bas: float, iz: int, kanal: int) -> np.ndarray:
    """bas saniyesinden PARCA_SN'lik 16 kHz tek kanal ses (orta kanal varsa o)."""
    af = ["-af", "pan=mono|c0=FC"] if kanal >= 3 else ["-ac", "1"]
    r = subprocess.run(
        ["ffmpeg", "-v", "quiet", "-rw_timeout", "15000000", "-ss", f"{bas:.2f}", "-i", url,
         "-t", str(PARCA_SN), "-map", f"0:a:{iz}", "-vn", *af, "-ar", str(SR), "-f", "s16le", "-"],
        capture_output=True, timeout=90)
    return np.frombuffer(r.stdout, dtype=np.int16)


def _konusma(ses: np.ndarray) -> np.ndarray:
    vad = webrtcvad.Vad(2)
    n = int(SR * KARE)
    b = ses.tobytes()
    adim = n * 2
    return np.array([vad.is_speech(b[i:i + adim], SR) for i in range(0, len(b) - adim + 1, adim)],
                    dtype=np.float32)


def araliklar(srt: str) -> list[tuple[float, float]]:
    out = []
    for m in _ZAMAN.finditer(srt):
        g = [int(x) for x in m.groups()]
        a = g[0] * 3600 + g[1] * 60 + g[2] + int(str(g[3]).ljust(3, "0")[:3]) / 1000
        b = g[4] * 3600 + g[5] * 60 + g[6] + int(str(g[7]).ljust(3, "0")[:3]) / 1000
        if b > a:
            out.append((a, b))
    return out


def _vektor(ar, bas: float, n: int, oran: float) -> np.ndarray:
    """Altyazının [bas - EN_COK_KAYMA, bas + parça + EN_COK_KAYMA] penceresindeki
    konuşma vektörü (oran uygulanmış)."""
    pay = int(EN_COK_KAYMA / KARE)
    v = np.zeros(n + 2 * pay, dtype=np.float32)
    bas0 = bas - EN_COK_KAYMA
    for a, b in ar:
        a, b = a * oran - bas0, b * oran - bas0
        if b < 0 or a > len(v) * KARE:
            continue
        v[max(0, int(a / KARE)):min(len(v), int(b / KARE))] = 1
    return v


def _skorlar(konusmalar, ar, oran: float) -> list[np.ndarray]:
    """Her parça için, her kaymadaki örtüşme. j indeksi → kayma (pay - j) * KARE;
    kayma d: altyazı zamanı t → t*oran + d."""
    out = []
    for bas, k in konusmalar:
        kz = k - k.mean()
        v = _vektor(ar, bas, len(k), oran)
        out.append(np.correlate(v, kz, mode="valid"))
    return out


def esitle(url: str, srt: str, diller: tuple[str, ...] = ("tur", "eng")) -> dict:
    """{"gecikme": sn, "oran": r, "uyum": bool, "belirginlik": z, "parca": n}.
    Altyazı zamanı t → t*oran + gecikme."""
    ar = araliklar(srt)
    if len(ar) < 20:
        raise ValueError("altyazı çok kısa")
    sure, iz, kanal = _probe(url, diller)
    if sure < 120:
        raise ValueError("video çok kısa")
    bas_ler = [sure * (i + 0.5) / PARCA_SAYISI - PARCA_SN / 2 for i in range(PARCA_SAYISI)]
    with ThreadPoolExecutor(PARCA_SAYISI) as h:
        sesler = list(h.map(lambda b: _ses(url, b, iz, kanal), bas_ler))
    konusmalar = [(b, _konusma(s)) for b, s in zip(bas_ler, sesler)]
    konusmalar = [(b, k) for b, k in konusmalar if len(k) >= 100 and k.mean() > 0.03]
    if len(konusmalar) < 3:
        raise ValueError("seste konuşma bulunamadı")
    pay = int(EN_COK_KAYMA / KARE)
    en = None
    for oran in ORANLAR:
        sk = _skorlar(konusmalar, ar, oran)
        toplam = np.sum(sk, axis=0)
        j = int(toplam.argmax())
        if en is None or toplam[j] > en[0]:
            en = (float(toplam[j]), oran, j, sk)
    _, oran, j, sk = en
    # Güven: parçaları iki gruba bölüp her grubun kendi başına aynı kaymayı
    # bulması (±0,5 sn) ve tepenin geri kalan kaymalardan belirgin yüksekliği.
    tek = int(np.sum(sk[0::2], axis=0).argmax())
    cift = int(np.sum(sk[1::2], axis=0).argmax())
    tolerans = int(0.5 / KARE)
    toplam = np.sum(sk, axis=0)
    medyan = float(np.median(toplam))
    sapma = float(np.median(np.abs(toplam - medyan))) + 1e-9
    return {"gecikme": round((pay - j) * KARE, 3), "oran": oran,
            "uyum": abs(tek - j) <= tolerans and abs(cift - j) <= tolerans,
            "belirginlik": round((float(toplam[j]) - medyan) / sapma, 1), "parca": len(sk)}


def uygula(srt: str, gecikme: float, oran: float = 1.0) -> str:
    def yeni(t: int) -> str:
        t = max(0, int(round(t * oran + gecikme * 1000)))
        return f"{t // 3600000:02}:{t // 60000 % 60:02}:{t // 1000 % 60:02},{t % 1000:03}"

    zaman = re.compile(r"(\d{1,2}):(\d{2}):(\d{2})[,.](\d{1,3})")

    def satir(s: str) -> str:
        if "-->" not in s:
            return s
        return zaman.sub(lambda m: yeni(((int(m[1]) * 60 + int(m[2])) * 60 + int(m[3])) * 1000
                                         + int(m[4].ljust(3, "0")[:3])), s)

    return "\n".join(satir(s) for s in srt.split("\n"))


# ------------------------------------------------------------------ sunucu ucu
import hashlib  # noqa: E402
import logging  # noqa: E402
import threading  # noqa: E402
import time  # noqa: E402
from typing import Callable  # noqa: E402
from urllib.parse import urlparse  # noqa: E402

from fastapi import APIRouter, Depends, HTTPException  # noqa: E402
from pydantic import BaseModel, Field  # noqa: E402

log = logging.getLogger("naphian.esitle")
# Yalnız TorBox akış adresleri (ffmpeg başka yerlere istek atmasın).
IZINLI = (".tb-cdn.st", ".torbox.app")
BELIRGIN = 6.0  # bu kadar belirgin değilse dokunulmaz
_ayni_anda = threading.Semaphore(3)
_suruyor: dict[str, threading.Lock] = {}
_suruyor_kilit = threading.Lock()

TABLOLAR = """
CREATE TABLE IF NOT EXISTS altyazi_esitleme (
  video TEXT NOT NULL,
  metin TEXT NOT NULL,
  gecikme REAL NOT NULL,
  oran REAL NOT NULL,
  belirginlik REAL NOT NULL,
  created INTEGER NOT NULL,
  PRIMARY KEY (video, metin)
);
CREATE TABLE IF NOT EXISTS altyazi_oto (
  video TEXT NOT NULL,
  sub TEXT NOT NULL,
  gecikme REAL NOT NULL,
  oran REAL NOT NULL,
  belirginlik REAL NOT NULL,
  created INTEGER NOT NULL,
  PRIMARY KEY (video, sub)
);
"""


def uygulanmali(sonuc: dict) -> bool:
    return sonuc["belirginlik"] >= BELIRGIN and (abs(sonuc["gecikme"]) >= 0.25 or sonuc["oran"] != 1.0)


def oto(db, video: str, sub: str) -> tuple[float, float] | None:
    """Sesten bulunmuş (oran, gecikme): orijinal altyazı zamanı t → t*oran + gecikme."""
    if not video:
        return None
    with db() as c:
        r = c.execute("SELECT oran, gecikme FROM altyazi_oto WHERE video=? AND sub=?", (video, sub)).fetchone()
    return (r["oran"], r["gecikme"]) if r else None


def onbellege_yaz(db, video: str, metin: str, sonuc: dict) -> None:
    """Bu metin için sonucu saklar (aynı dosya tekrar sorulunca hemen döner)."""
    ozet = hashlib.sha1(metin.encode("utf-8", "replace")).hexdigest()
    with db() as c:
        c.execute("INSERT OR REPLACE INTO altyazi_esitleme VALUES (?,?,?,?,?,?)",
                  (video, ozet, sonuc["gecikme"], sonuc["oran"], sonuc["belirginlik"], int(time.time())))


class EsitleIn(BaseModel):
    url: str = Field(max_length=2000)
    video: str = Field(max_length=220)
    sub: str = Field(pattern=r"^[0-9a-f]{16}$")
    srt: str = Field(max_length=900_000)
    diller: list[str] = Field(default_factory=lambda: ["tur", "eng"], max_length=6)


def make_router(current_account: Callable[..., int], db, duzeltme: Callable[[str, str], tuple[float, float]]) -> APIRouter:
    """duzeltme(video, sub): bu altyazıya indirilirken uygulanmış (oran, gecikme)."""
    with db() as c:
        c.executescript(TABLOLAR)
    r = APIRouter()

    @r.post("/api/altyazi/esitle")
    def esitle_ucu(body: EsitleIn, acc: int = Depends(current_account)):
        """İndirilen altyazıyı videonun sesine oturtur. Dönen srt, uygulanacaksa
        düzeltilmiş metindir; değilse null (altyazı zaten yerinde ya da emin olunamadı)."""
        u = urlparse(body.url)
        if u.scheme != "https" or not (u.hostname or "").endswith(IZINLI):
            raise HTTPException(400, "Bu adres eşitlenemez")
        video = body.video.strip().lower()
        if not video.startswith(("h:", "f:")):
            raise HTTPException(400, "Geçersiz video")
        ozet = hashlib.sha1(body.srt.encode("utf-8", "replace")).hexdigest()
        anahtar = f"{video}|{ozet}"
        with _suruyor_kilit:
            kilit = _suruyor.setdefault(anahtar, threading.Lock())
        with kilit:  # aynı dosya aynı anda iki kez hesaplanmaz
            with db() as c:
                row = c.execute("SELECT gecikme, oran, belirginlik FROM altyazi_esitleme WHERE video=? AND metin=?",
                                (video, ozet)).fetchone()
            if row:
                sonuc = dict(row)
            else:
                diller = tuple(d[:3].lower() for d in body.diller)
                t = time.time()
                with _ayni_anda:
                    try:
                        sonuc = esitle(body.url, body.srt, diller)
                    except (ValueError, KeyError, subprocess.SubprocessError, OSError) as e:
                        log.info("eşitlenemedi: %s", e)
                        raise HTTPException(422, "Altyazı eşitlenemedi")
                log.info("altyazı sesten eşitlendi: %+.2f sn, oran %.4f, belirginlik %.1f (%.1f sn)",
                         sonuc["gecikme"], sonuc["oran"], sonuc["belirginlik"], time.time() - t)
                onbellege_yaz(db, video, body.srt, sonuc)
                if uygulanmali(sonuc):
                    # sonraki izleyenlere bu düzeltme baştan uygulanmış gelsin
                    o1, g1 = duzeltme(video, body.sub)
                    o2, d = sonuc["oran"], sonuc["gecikme"]
                    with db() as c:
                        c.execute("INSERT OR REPLACE INTO altyazi_oto VALUES (?,?,?,?,?,?)",
                                  (video, body.sub, round(g1 * o2 + d, 3), o1 * o2, sonuc["belirginlik"],
                                   int(time.time())))
        with _suruyor_kilit:
            _suruyor.pop(anahtar, None)
        ok = uygulanmali(sonuc)
        return {"gecikme": sonuc["gecikme"], "oran": sonuc["oran"], "belirginlik": sonuc["belirginlik"],
                "srt": uygula(body.srt, sonuc["gecikme"], sonuc["oran"]) if ok else None}

    return r


if __name__ == "__main__":
    import sys
    import time

    t = time.time()
    url = open(sys.argv[1]).read().strip()
    for yol in sys.argv[2:]:
        print(yol, esitle(url, open(yol, encoding="utf-8", errors="replace").read()), f"{time.time() - t:.1f} sn")
        t = time.time()
