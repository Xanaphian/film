"""İki ayrı kopyanın ses zamanını eşler: görüntü küçük kopyadan, Türkçe ses ağır kopyadan alınırken.

Aynı filmin iki kopyasında baştaki logolar farklı (sabit kayma), kare hızı farklı (25 / 23,976:
doğrusal) ya da kurgu farklı olabilir. İlk ikisi düzeltilir, üçüncüsü birleştirilmez.

  küçük kopyadaki saniye = oran × ağır kopyadaki saniye + kayma

Filmin beş yerinden kısa ses alınıp faz korelasyonuyla (GCC-PHAT) yeri bulunur. Aynı ses izinde
tepe, gürültünün 60-300 katı çıkıyor; tutmayanda 7-13 katı. Beşte dördü aynı kaymayı göstermezse
kopyalar uyuşmuyor sayılır. Ölçülen: Interstellar 4K ↔ 720p +3,02 sn (noktalar arası 6 ms),
F1 4K (25 kare) ↔ 720p oran 1,0427 ve −16,29 sn (1 ms).
"""

from __future__ import annotations

import json
import logging
import os
import subprocess
import threading
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

import numpy as np

log = logging.getLogger("naphian")

SR = 8000
YERLER = (0.5, 0.25, 0.05, 0.75, 0.93)
PARCA = 10              # ağır kopyadan her yerde alınan ses (sn)
ARALIK = 25             # aranan kayma (± sn). Uzak dosyada bir yere gitmek 3 sn, orada biraz fazla okumak ise
GENIS = 60              # çok kısa sürüyor: beş yer birden alınır, kayma daha büyükse ortada bu kadar aranır
TEPE, FARK = 20, 1.5    # tepe / gürültü, tepe / ikinci tepe
SAPMA = 0.08            # yerler arası en büyük fark (sn); dudakta bu kadarı görülmez
HIZLI_AC = ("-analyzeduration", "0", "-probesize", "1000000")     # 4K dosyanın başını uzun uzun okumaz
ORANLAR = (1.0, 25 / 23.976, 23.976 / 25, 24 / 23.976, 23.976 / 24, 25 / 24, 24 / 25)

_kilit = threading.Lock()
_olcen: dict[str, threading.Lock] = {}
_ayni_anda = threading.Semaphore(2)


def _dosya() -> Path:
    return Path(os.environ.get("DATA_DIR", "data")) / "ses_esle.json"


def _oku() -> dict:
    try:
        return json.loads(_dosya().read_text("utf-8"))
    except (OSError, ValueError):
        return {}


def _yaz(anahtar: str, sonuc: dict) -> None:
    with _kilit:
        d = _oku()
        d.pop(anahtar, None)
        d[anahtar] = sonuc
        while len(d) > 3000:
            d.pop(next(iter(d)))
        gecici = _dosya().with_suffix(".tmp")
        try:
            gecici.write_text(json.dumps(d), "utf-8")
            gecici.replace(_dosya())
        except OSError as e:
            log.warning("ses esleme yazilamadi: %s", e)


def _ses(url: str, iz: int, bas: float, sn: float) -> np.ndarray:
    """Ses izinden tek kanallı parça. Okunamazsa boş döner."""
    try:
        c = subprocess.run(["nice", "-n", "5", "ffmpeg", "-v", "error", "-nostdin", "-rw_timeout", "15000000", *HIZLI_AC, "-ss", f"{bas:.3f}", "-vn", "-i", url, "-map", f"0:a:{iz}", "-t", f"{sn:.3f}",
                            "-af", "aresample=async=1:first_pts=0", "-ac", "1", "-ar", str(SR), "-f", "s16le", "-"], capture_output=True, timeout=30)
    except subprocess.SubprocessError:
        return np.zeros(0, np.float32)
    return np.frombuffer(c.stdout[:len(c.stdout) // 2 * 2], np.int16).astype(np.float32)


def yer_bul(uzun: np.ndarray, kisa: np.ndarray) -> tuple[float, float, float]:
    """`kisa`nın `uzun` içindeki başlangıcı (sn), tepe/gürültü, tepe/ikinci tepe."""
    if len(kisa) < SR * 2 or len(uzun) < len(kisa) or not kisa.any() or not uzun.any():
        return 0.0, 0.0, 0.0
    n = 1 << int(np.ceil(np.log2(len(uzun) + len(kisa))))
    g = np.fft.rfft(uzun, n) * np.conj(np.fft.rfft(kisa, n))
    f = np.fft.rfftfreq(n, 1 / SR)
    g = np.where((f > 100) & (f < 3500), g / (np.abs(g) + 1e-9), 0)
    k = np.fft.irfft(g, n)
    gecerli = k[:len(uzun) - len(kisa) + 1]
    i = int(np.argmax(gecerli))
    digeri = gecerli.copy()
    digeri[max(0, i - SR // 40):i + SR // 40] = 0
    return i / SR, float(gecerli[i] / (k.std() + 1e-12)), float(gecerli[i] / max(float(digeri.max()), 1e-12))


def _uzat(x: np.ndarray, oran: float) -> np.ndarray:
    if oran == 1:
        return x
    n = int(len(x) * oran)
    return np.interp(np.arange(n) / oran, np.arange(len(x)), x).astype(np.float32)


def _yakin(x: float, pay: float) -> float | None:
    o = min(ORANLAR, key=lambda o: abs(o - x))
    return o if abs(o - x) < pay else None


def oranlar(agir: dict, kucuk: dict) -> list[float]:
    """Denenecek hız oranları: önce kare hızından, o tutmazsa sürelerin oranından."""
    def kare(b: dict) -> float:
        try:
            x, y = str(b["kare"]).split("/")
            return float(x) / float(y)
        except (ValueError, ZeroDivisionError):
            return 0.0
    ka, kk = kare(agir), kare(kucuk)
    adaylar = [_yakin(ka / kk, 0.0004) if ka and kk else None, _yakin(kucuk["sure"] / agir["sure"], 0.006), 1.0]
    out: list[float] = []
    for o in adaylar:
        # 24 ile 23,976 süreden ayırt edilemez: onun yerine zaten denenen yeter
        if o is not None and o not in out:
            out.append(o)
    return out[:2]


def _hafiften(agir_url: str, agir_iz: int, agir: dict, kucuk_url: str, kucuk_iz: int, kucuk: dict) -> dict | None:
    """Uzun parça hep saniyesi daha az yer tutan dosyadan okunur: 90 GB'lık 4K'dan beş yerde birer
    dakika okumak 25-30 sn sürüyor, süre sınırına takılıp "kopyalar uymuyor" çıkıyordu (Dune 4K)."""
    if not agir["bayt"] or kucuk["bayt"] / kucuk["sure"] <= agir["bayt"] / agir["sure"]:
        return _olc(agir_url, agir_iz, agir, kucuk_url, kucuk_iz, kucuk)
    s = _olc(kucuk_url, kucuk_iz, kucuk, agir_url, agir_iz, agir)
    if not s or not s["oran"]:
        return s
    ters = 1 / s["oran"]
    return {"oran": _yakin(ters, 1e-6) or ters, "kayma": round(-s["kayma"] * ters, 3)}


def _olc(agir_url: str, agir_iz: int, agir: dict, kucuk_url: str, kucuk_iz: int, kucuk: dict) -> dict | None:
    """{"oran", "kayma"}; kopyalar tutmuyorsa {"oran": 0}; ses okunamadıysa None (hafızaya alınmaz)."""
    sure = agir["sure"]
    # saniyesi 5 MB'ı geçen dosyada 6 sn yeter (tepe karekökle azalır: 67-470 yerine 50-360), 10 sn'de 2-4 sn kazandırır
    parca = 6 if agir["bayt"] / sure > 5e6 else PARCA
    h, yh = ThreadPoolExecutor(len(YERLER)), ThreadPoolExecutor(len(YERLER))
    try:
        isler = [h.submit(_ses, agir_url, agir_iz, sure * y, parca) for y in YERLER]
        bos = False
        for oran in oranlar(agir, kucuk):
            def bak(n: int, tahmin: float, pay: float) -> tuple[float, float, float] | None:
                yer = sure * YERLER[n] * oran
                bas = max(0.0, yer + tahmin - pay)
                y = _ses(kucuk_url, kucuk_iz, bas, yer + tahmin + pay - bas + parca * oran)
                x = _uzat(isler[n].result(), oran)
                if len(x) < SR * parca / 2 or len(y) < SR * parca / 2:
                    return None
                i, tepe, fark = yer_bul(y, x)
                return bas + i - yer, tepe, fark

            def iyi(s) -> bool:
                return s is not None and s[1] >= TEPE and s[2] >= FARK

            sira = range(len(YERLER))
            sonuc: list = [None] * len(YERLER)
            bakan = {yh.submit(bak, n, 0.0, ARALIK): n for n in sira}
            for i in as_completed(bakan):
                sonuc[bakan[i]] = i.result()
                tutan = sorted(s[0] for s in sonuc if iyi(s))
                if len(tutan) >= 4 and tutan[-1] - tutan[0] <= SAPMA:
                    break       # dördü tuttu: en yavaş okunan yer beklenmez
            if not any(iyi(s) for s in sonuc):
                s0 = bak(0, 0.0, GENIS)
                if iyi(s0):
                    sonuc = list(yh.map(lambda n: bak(n, s0[0], 4), sira))
            # ikisi üçü tuttu, gerisi okunamadı: kopyalar uymuyor denmez, okunamayan yerlere bir daha bakılır
            okunmayan = [n for n in sira if sonuc[n] is None]
            tutan = [s[0] for s in sonuc if iyi(s)]
            if okunmayan and 2 <= len(tutan) < 4:
                for n, s in zip(okunmayan, yh.map(lambda n: bak(n, tutan[0], 4), okunmayan)):
                    sonuc[n] = s
            bos = bos or any(s is None for s in sonuc)
            tutan = sorted(s[0] for s in sonuc if iyi(s))
            log.info("ses esleme oran=%.5f %s", oran, " ".join("-" if s is None else f"{s[0]:+.3f}/{s[1]:.0f}" for s in sonuc))
            if len(tutan) >= 4 and tutan[-1] - tutan[0] <= SAPMA:
                return {"oran": oran, "kayma": round(tutan[len(tutan) // 2], 3)}
        if bos or any(len(i.result()) < SR * parca / 2 for i in isler):
            return None
        return {"oran": 0}
    finally:
        h.shutdown(wait=False, cancel_futures=True)
        yh.shutdown(wait=False, cancel_futures=True)


def esle(agir_url: str, agir_iz: int, agir: dict, kucuk_url: str, kucuk_iz: int, kucuk: dict) -> dict | None:
    """Kopyalar aynı kurguysa {"oran", "kayma"}, değilse None. Sonuç iki dosyanın kimliğiyle saklanır."""
    anahtar = "|".join(f"{b['bayt']}:{b['sure']:.3f}:{i}" for b, i in ((agir, agir_iz), (kucuk, kucuk_iz)))
    with _kilit:
        sira = _olcen.setdefault(anahtar, threading.Lock())
    try:
        with sira:
            s = _oku().get(anahtar)
            if s is None:
                with _ayni_anda:
                    s = _hafiften(agir_url, agir_iz, agir, kucuk_url, kucuk_iz, kucuk)
                if s is not None:
                    _yaz(anahtar, s)
    finally:
        with _kilit:
            _olcen.pop(anahtar, None)
    return s if s and s["oran"] else None
