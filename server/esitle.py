"""Altyazıyı videonun sesine göre eşitler (parça parça, satır düzeyinde).

Neden parça parça: başka kopyadan gelen altyazıda kayma bölüm boyunca sabit
kalmaz. TV yayınından alınan altyazıda reklam araları farklı yerdedir; her
aradan sonra kayma birkaç saniye değişir (ör. +1,5 → −1,7 → −3,5 → −9 sn).
Tek bir kaydırma bunu düzeltemez.

Videonun içinde metin altyazı varsa (tam diyalog izi) konuşma çizelgesi yerine onun
satırları örnek alınır: o kopyaya göre zamanlanmıştır, sesten daha kesindir. Ses
okunurken aynı ffmpeg ile çıkarılır; dosya ikinci kez okunmaz. Uygun iz yoksa:

Nasıl:
1. Ses: akış adresinden ffmpeg ile ses izi baştan sona (izleyicinin
   bulunduğu yerden başlayarak) okunur; çok kanallıda yalnız orta kanal
   (diyalog). Okundukça işlenir, sonuç video başına diskte saklanır.
2. Konuşma: Silero VAD (sinir ağı, ONNX) her 32 ms için konuşma olasılığı
   verir. webrtcvad'a göre çok daha güvenilir (müzik/efekt altında konuşma).
3. Hizalama: önce bütün için kare hızı oranı ve kayma (FFT ile korelasyon),
   sonra 90 sn'lik pencerelerde kayma eğrisi; Viterbi ile parçalı kayma yolu
   (kısa sahte parçalar yasak), sonra satır düzeyinde kırılma yeri (yalnız
   yakın pencerelerin bulduğu kaymalar arasından; büyük boşluklarda kırılmak
   ucuz) ve her parçanın kayması topluca inceltilir.
4. Güven: düzeltilmiş altyazıyla güçlü kanıtlı pencerelerin kaymayı
   doğrulaması. Altyazı başka bir kesime/bölüme aitse "uymuyor" denir ve
   uygulama aynı dildeki başka altyazıya geçer.

Gerçek bölümde (The Vampire Diaries S06E10, BluRay REMUX) 8,8 sn'ye varan
kademeli kayma ölçüldü; bu yöntemle satırların hatası ≤ 0,5 sn'ye indi.
"""
from __future__ import annotations

import json
import os
import re
import subprocess
import tempfile
import threading
import time
from pathlib import Path

import numpy as np

SR = 16000
K = 0.02  # zaman ızgarası (20 ms)
ORANLAR = (1.0, 25 / 23.976, 23.976 / 25, 24 / 23.976, 23.976 / 24, 25 / 24, 24 / 25)
_ZAMAN = re.compile(r"(\d{1,2}):(\d{2}):(\d{2})[,.](\d{1,3})\s*-->\s*(\d{1,2}):(\d{2}):(\d{2})[,.](\d{1,3})")

# hizalama ayarları (gerçek bölümlerde ölçülerek seçildi)
GENEL_ARALIK = 150.0  # bütün için aranan kayma (± sn)
PENCERE = 90.0
ADIM = 30.0
PENCERE_ARALIK = 30.0  # pencerede genel kaymaya göre aranan (± sn)
PENCERE_CEZA = 3.0
SATIR_CEZA = 400.0
SATIR_ONSEL = 8.0
EN_AZ_PENCERE = 3


# ------------------------------------------------------------------ altyazı

SAHIPSIZ = 180          # bu kadar saniyedir sorulmayan videonun dinlenmesi bırakılır (uygulamalar en geç 25 sn'de bir sorar)


def _zaman_oku(m: re.Match) -> tuple[float, float]:
    """Zaman satırının başlangıç ve bitişi (sn). Kesir metin olarak okunur: ",040" 40 ms'dir."""
    g = m.groups()

    def sn(s, dk, sa, kesir):
        return int(s) * 3600 + int(dk) * 60 + int(sa) + int(kesir.ljust(3, "0")) / 1000

    return sn(*g[:4]), sn(*g[4:])


def araliklar(srt: str) -> list[tuple[float, float]]:
    out = []
    for m in _ZAMAN.finditer(srt):
        a, b = _zaman_oku(m)
        if b > a:
            out.append((a, b))
    return out


def _zaman_yaz(t: float) -> str:
    t = max(0, int(round(t * 1000)))
    return f"{t // 3600000:02}:{t // 60000 % 60:02}:{t // 1000 % 60:02},{t % 1000:03}"


def uygula(srt: str, gecikme: float, oran: float = 1.0) -> str:
    """Sabit dönüşüm: t → t*oran + gecikme."""
    return uygula_parcali(srt, {"oran": oran, "parcalar": [[0.0, gecikme]]})


def uygula_parcali(srt: str, harita: dict) -> str:
    """Parçalı dönüşüm. harita = {"oran": r, "parcalar": [[t0, kayma], ...]}:
    başlangıcı t0'dan (orijinal zaman) sonra olan satır t → t*r + kayma."""
    oran = float(harita.get("oran", 1.0))
    parcalar = sorted(harita.get("parcalar") or [[0.0, 0.0]])
    t0s = [p[0] for p in parcalar]
    import bisect

    def kayma(t: float) -> float:
        i = bisect.bisect_right(t0s, t + 1e-6) - 1
        return parcalar[max(0, i)][1]

    satirlar = srt.split("\n")
    zamanlar = []  # (satır no, yeni a, yeni b)
    for i, s in enumerate(satirlar):
        m = _ZAMAN.search(s) if "-->" in s else None
        if not m:
            continue
        a, b = _zaman_oku(m)
        k = kayma(a)
        zamanlar.append([i, a * oran + k, b * oran + k, m])
    # kırılma yerinde (video kısalmışsa) bir önceki satır sonrakinin üstüne binmesin
    for j in range(1, len(zamanlar)):
        onceki, su = zamanlar[j - 1], zamanlar[j]
        if onceki[2] > su[1] > onceki[1]:
            onceki[2] = max(onceki[1] + 0.3, su[1] - 0.01)
    for i, a, b, m in zamanlar:
        s = satirlar[i]
        satirlar[i] = s[:m.start()] + f"{_zaman_yaz(a)} --> {_zaman_yaz(b)}" + s[m.end():]
    return "\n".join(satirlar)


# ------------------------------------------------------------------ konuşma (VAD)

_MODEL = Path(__file__).with_name("model") / "silero_vad.onnx"
_oturum = None
_oturum_kilit = threading.Lock()


def _geri_planda():
    """Bu iş parçası ve açacakları işlemciyi en son alır: o sırada görüntüsü hazırlanan film beklemesin."""
    try:
        os.setpriority(os.PRIO_PROCESS, threading.get_native_id(), 12)
    except (AttributeError, OSError):
        pass        # Linux dışı


def _silero():
    global _oturum
    with _oturum_kilit:
        if _oturum is None:
            import onnxruntime as ort

            o = ort.SessionOptions()
            o.intra_op_num_threads = 2
            o.inter_op_num_threads = 1
            _oturum = ort.InferenceSession(str(_MODEL), o, providers=["CPUExecutionProvider"])
        return _oturum


def konusma_olasiligi(ses: np.ndarray) -> np.ndarray:
    """16 kHz int16 ses → 20 ms ızgarada konuşma olasılığı (0..1).
    Silero 512 örneklik (32 ms) karelerle çalışır; ses 15 sn'lik akışlara
    bölünüp toplu işlenir (hız için)."""
    n_k = int(len(ses) / SR / K)
    if n_k == 0:
        return np.zeros(0, np.float32)
    try:
        s = _silero()
    except Exception:  # onnxruntime yoksa eski yöntem
        return _webrtc(ses)
    x = ses.astype(np.float32) / 32768
    n, ctx = 512, 64
    kare = len(x) // n
    per = min(kare, int(15 * SR / n))
    B = -(-kare // per)
    pad = np.zeros(B * per * n, np.float32)
    pad[:kare * n] = x[:kare * n]
    X = pad.reshape(B, per, n)
    st = np.zeros((2, B, 128), np.float32)
    onc = np.zeros((B, ctx), np.float32)
    out = np.zeros((B, per), np.float32)
    sr = np.array(SR, dtype=np.int64)
    for i in range(per):
        p, st = s.run(None, {"input": np.concatenate([onc, X[:, i]], axis=1), "state": st, "sr": sr})
        out[:, i] = p[:, 0]
        onc = X[:, i, -ctx:]
    p = out.reshape(-1)[:kare]
    t = np.arange(n_k) * K + K / 2
    return np.interp(t, np.arange(kare) * (n / SR) + n / SR / 2, p).astype(np.float32)


def _webrtc(ses: np.ndarray) -> np.ndarray:
    import webrtcvad

    vad = webrtcvad.Vad(3)
    n = int(SR * K) * 2
    b = ses.tobytes()
    return np.array([vad.is_speech(b[i:i + n], SR) for i in range(0, len(b) - n + 1, n)], dtype=np.float32)


# ------------------------------------------------------------------ hizalama

def _maske(ar, n: int, oran: float, kay: float) -> np.ndarray:
    m = np.zeros(n, np.float32)
    for a, b in ar:
        i, j = int((a * oran + kay) / K), int((b * oran + kay) / K)
        if j > 0 and i < n:
            m[max(0, i):min(n, j)] = 1
    return m


def _merkezli(konusma: np.ndarray, bilinen: np.ndarray) -> np.ndarray:
    ort = float(konusma[bilinen].mean()) if bilinen.any() else 0.0
    return np.where(bilinen, konusma - ort, 0).astype(np.float64)


def _genel(ar, c: np.ndarray, oranlar=ORANLAR, aralik=GENEL_ARALIK):
    """Bütün için en iyi (oran, kayma, belirginlik z) — FFT korelasyonu."""
    n = len(c)
    R = int(aralik / K)
    L = 1 << int(np.ceil(np.log2(n + 2 * R + 1)))
    Fc = np.conj(np.fft.rfft(c, L))
    en = None
    for oran in oranlar:
        m = _maske(ar, n + 2 * R, oran, aralik)
        kor = np.fft.irfft(np.fft.rfft(m, L) * Fc, L)[:2 * R + 1]
        j = int(kor.argmax())
        med = float(np.median(kor))
        mad = float(np.median(np.abs(kor - med))) + 1e-9
        if en is None or kor[j] > en[0]:
            en = (float(kor[j]), oran, (R - j) * K, (float(kor[j]) - med) / mad)
    return en[1], en[2], en[3]


def _pencereler(ar, c, bilinen, oran, kay, aralik=PENCERE_ARALIK):
    """Her pencere için kayma eğrisi (z). Dönen: merkezler, δ dizisi, Z."""
    n = len(c)
    m = _maske(ar, n, oran, kay)
    w, st, r = int(PENCERE / K), int(ADIM / K), int(aralik / K)
    merk, Z = [], []
    cf = c.astype(np.float32)
    for s in range(0, max(1, n - w + 1), st):
        merk.append((s + w / 2) * K)
        if bilinen[s:s + w].mean() < 0.5:
            Z.append(None)
            continue
        mm = np.zeros(w + 2 * r, np.float32)
        lo = s - r
        src = m[max(0, lo):s + w + r]
        mm[max(0, -lo):max(0, -lo) + len(src)] = src
        kor = np.correlate(mm, cf[s:s + w], mode="valid")[::-1]
        med = np.median(kor)
        mad = np.median(np.abs(kor - med)) + 1e-6
        Z.append((kor - med) / mad)
    D = 2 * r + 1
    Z = np.array([z if z is not None else np.zeros(D) for z in Z]) if merk else np.zeros((1, D))
    d = (np.arange(D) - r) * K
    # 20 ms → 40 ms (her ikiliden en iyisi)
    D2 = D // 2
    Z = Z[:, :D2 * 2].reshape(len(Z), D2, 2).max(axis=2)
    d = d[:D2 * 2].reshape(D2, 2).mean(axis=1)
    return np.array(merk or [0.0]), d, Z


def _viterbi(skor: np.ndarray, ceza) -> np.ndarray:
    """skor (L, D): her adımda aynı durumda kal ya da ceza ödeyip değiştir."""
    L, D = skor.shape
    ceza = np.broadcast_to(np.asarray(ceza, dtype=np.float64), (L,))
    dp = skor[0].astype(np.float64).copy()
    geri = np.zeros((L, D), np.int32)
    geri[0] = np.arange(D)
    ar = np.arange(D)
    for i in range(1, L):
        m = int(dp.argmax())
        gec = dp[m] - ceza[i]
        kal = dp >= gec
        geri[i] = np.where(kal, ar, m)
        dp = np.where(kal, dp, gec) + skor[i]
    yol = np.zeros(L, np.int64)
    yol[-1] = int(dp.argmax())
    for i in range(L - 1, 0, -1):
        yol[i - 1] = geri[i][yol[i]]
    return yol


def _kisa_parcalar(yol: np.ndarray, Z: np.ndarray, en_az: int) -> np.ndarray:
    """en_az pencereden kısa parçaları daha iyi uyan komşusuna katar."""
    yol = yol.copy()
    while True:
        parcalar, i = [], 0
        while i < len(yol):
            j = i
            while j + 1 < len(yol) and yol[j + 1] == yol[i]:
                j += 1
            parcalar.append((i, j))
            i = j + 1
        kisa = [k for k in sorted(range(len(parcalar)), key=lambda k: parcalar[k][1] - parcalar[k][0])
                if parcalar[k][1] - parcalar[k][0] + 1 < en_az]
        if len(parcalar) <= 1 or not kisa:
            return yol
        k = kisa[0]
        i, j = parcalar[k]
        secenek = [yol[parcalar[x][0]] for x in (k - 1, k + 1) if 0 <= x < len(parcalar)]
        yol[i:j + 1] = max(secenek, key=lambda dd: Z[i:j + 1, dd].sum())


def _satir_skor(ar, c, oran, kay, A):
    n = len(c)
    P = np.concatenate([[0.0], np.cumsum(c)])
    a = np.array([x[0] for x in ar]) * oran + kay
    b = np.array([x[1] for x in ar]) * oran + kay
    ia = np.clip(((a[:, None] + A[None, :]) / K).astype(np.int64), 0, n)
    ib = np.clip(((b[:, None] + A[None, :]) / K).astype(np.int64), 0, n)
    return P[ib] - P[ia], a, b


def _incelt(ar, c, oran, ks, yaricap=2.0):
    """Aynı kaymadaki ardışık satırların kaymasını topluca inceltir."""
    ks = ks.copy()
    d = np.arange(-yaricap, yaricap + 1e-9, K)
    i = 0
    while i < len(ks):
        j = i
        while j + 1 < len(ks) and abs(ks[j + 1] - ks[i]) < 1e-6:
            j += 1
        top = _satir_skor(ar[i:j + 1], c, oran, ks[i], d)[0].sum(axis=0)
        idx = np.flatnonzero(top >= top.max() - 1e-9)
        ks[i:j + 1] = ks[i] + d[idx[len(idx) // 2]]
        i = j + 1
    return ks


def _parcali(ar, c, bilinen, oran, kay):
    merk, d, Z = _pencereler(ar, c, bilinen, oran, kay)
    Zc = np.clip(Z, -3, None)
    yol = _kisa_parcalar(_viterbi(Zc, PENCERE_CEZA), Zc, EN_AZ_PENCERE)
    pd = np.round(d[yol], 2)
    A = np.array(sorted(set(pd)))
    skor, a, b = _satir_skor(ar, c, oran, kay, A)
    sz = np.interp((a + b) / 2, merk, np.arange(len(merk))).round().astype(int).clip(0, len(merk) - 1)
    # satır yalnız kendi zamanına yakın pencerelerin bulduğu kaymalardan birini alabilir
    izin = np.zeros(skor.shape, bool)
    pidx = np.searchsorted(A, pd)
    for s in range(-2, 3):
        izin[np.arange(len(ar)), pidx[np.clip(sz + s, 0, len(merk) - 1)]] = True
    skor = skor + np.where(np.abs(A[None, :] - pd[sz][:, None]) < 1e-6, SATIR_ONSEL, 0.0)
    skor = np.where(izin, skor, -1e9)
    bosluk = np.concatenate([[0.0], np.maximum(0, a[1:] - b[:-1])])
    ks = kay + A[_viterbi(skor, SATIR_CEZA / (1 + bosluk / 2.0))]
    for _ in range(2):
        ks = _incelt(ar, c, oran, ks)
    return ks


def _toplam(ar, c, oran, ks) -> float:
    n = len(c)
    P = np.concatenate([[0.0], np.cumsum(c)])
    a = np.array([x[0] for x in ar]) * oran + ks
    b = np.array([x[1] for x in ar]) * oran + ks
    return float((P[np.clip((b / K).astype(np.int64), 0, n)] - P[np.clip((a / K).astype(np.int64), 0, n)]).sum())


def _guven(ar, c, bilinen, oran, ks) -> tuple[float, int, int]:
    """(tutarlılık, güçlü pencere, dolu pencere): düzeltilmiş altyazıyla güçlü
    kanıtlı pencerelerin ne kadarı kaymayı doğruluyor."""
    ar2 = [(a * oran + k, b * oran + k) for (a, b), k in zip(ar, ks)]
    _, d, Z = _pencereler(ar2, c, bilinen, 1.0, 0.0, aralik=15.0)
    dolu = Z.any(axis=1)
    zm = Z.max(axis=1)
    guclu = dolu & (zm >= 5)
    ok = guclu & (np.abs(d[Z.argmax(axis=1)]) <= 0.4)
    return float(ok.sum() / max(1, guclu.sum())), int(guclu.sum()), int(dolu.sum())


def hizala(srt: str, konusma: np.ndarray, bilinen: np.ndarray) -> dict:
    """Altyazıyı konuşma çizelgesine oturtur.
    Dönen: {"harita": {"oran", "parcalar"}, "z", "tutarlilik", "guclu", "dolu",
    "uymuyor": bool, "uygula": bool, "oturuyor": bool, "degisim": en büyük düzeltme (sn)}."""
    ar = araliklar(srt)
    if len(ar) < 20 or bilinen.sum() < int(60 / K):
        raise ValueError("yetersiz veri")
    ar.sort()
    c = _merkezli(konusma, bilinen)
    oran0, _, _ = _genel(ar, c)
    en = None
    for oran in sorted({1.0, oran0}):
        _, kay, z = _genel(ar, c, (oran,))
        ks = _parcali(ar, c, bilinen, oran, kay)
        s = _toplam(ar, c, oran, ks) * (1.003 if oran == 1.0 else 1.0)  # 1.0'a hafif öncelik
        if en is None or s > en[0]:
            en = (s, oran, ks, z)
    _, oran, ks, z = en
    tut, guclu, dolu = _guven(ar, c, bilinen, oran, ks)
    # parçalar: art arda aynı kaymadaki satırlar
    parcalar = []
    for (a, _), k in zip(ar, ks):
        k = round(float(k), 3)
        if not parcalar or abs(parcalar[-1][1] - k) > 1e-6:
            parcalar.append([round(a - 0.001, 3) if parcalar else 0.0, k])
    degisim = max(abs(a * oran + k - a) for (a, _), k in zip(ar, ks))
    # dinlenen yerde yeterli kanıt varken altyazı konuşmalarla örtüşmüyorsa başka kesim/bölüm
    # (iki kanıt birden zayıf olmalı: doğru altyazıda z ilk dakikalardan 9'un üstünde)
    uymuyor = dolu >= 8 and z < 6 and guclu < 0.25 * dolu
    emin = not uymuyor and z >= 7 and tut >= 0.5
    uygula = emin and degisim >= 0.15
    return {"harita": {"oran": float(oran), "parcalar": parcalar}, "z": round(float(z), 1), "tutarlilik": round(tut, 2),
            "guclu": guclu, "dolu": dolu, "uymuyor": bool(uymuyor), "uygula": bool(uygula),
            "oturuyor": bool(emin and not uygula), "degisim": round(float(degisim), 2)}


# ------------------------------------------------------------------ erken (başlangıç yeri) hizalama
ERKEN_ONCE = 30.0     # başlangıçtan önce dinlenen (sn)
ERKEN_SONRA = 120.0   # başlangıçtan sonra dinlenen (sn)
ERKEN_ARALIK = 150.0  # aranan kayma (± sn)
ERKEN_SINIR = 400.0   # bundan az ses biliniyorsa yalnız erken hizalama kullanılır


def _kor(m: np.ndarray, c: np.ndarray, x: int, y: int, R: int) -> np.ndarray:
    """m (altyazı maskesi) ile c[x:y] (konuşma) korelasyonu, kayma ±R: dizin j → kayma (R-j)*K."""
    cc = c[x:y]
    seg = np.zeros(len(cc) + 2 * R, np.float64)
    s0 = x - R
    src = m[max(0, s0):y + R]
    seg[max(0, -s0):max(0, -s0) + len(src)] = src
    L = 1 << int(np.ceil(np.log2(len(seg) + len(cc))))
    return np.fft.irfft(np.fft.rfft(seg, L) * np.conj(np.fft.rfft(cc, L)), L)[:2 * R + 1]


def bolge(bas: float, n: int) -> tuple[int, int]:
    """Başlangıç yerinin çevresi (ızgara dizinleri)."""
    a = int(max(0.0, bas - ERKEN_ONCE) / K)
    b = min(n, int((bas + ERKEN_SONRA) / K))
    return a, b


def erken_hizala(srt: str, konusma: np.ndarray, bilinen: np.ndarray, bas: float) -> dict | None:
    """Yalnız başlangıç yerinin çevresi (~2,5 dk) dinlenmişken: oradaki kaymayı bulur.
    Bölgenin iki yarısı aynı kaymayı vermezse (kanıt zayıf) uygulanmaz.
    Bütün bölüm dinlendikçe hizala() bunun yerine geçer."""
    ar = sorted(araliklar(srt))
    a, b = bolge(bas, len(konusma))
    if len(ar) < 10 or b - a < int(90 / K) or bilinen[a:b].mean() < 0.95:
        return None
    bil = np.zeros(len(bilinen), bool)
    bil[a:b] = bilinen[a:b]
    c = _merkezli(konusma, bil)
    R = int(ERKEN_ARALIK / K)
    en = None
    for oran in ORANLAR:
        m = _maske(ar, b + R + 10, oran, 0.0)
        kor = _kor(m, c, a, b, R)
        j = int(kor.argmax())
        med = float(np.median(kor))
        mad = float(np.median(np.abs(kor - med))) + 1e-9
        z = (float(kor[j]) - med) / mad
        if oran != 1.0:
            z /= 1.15  # kare hızı farkı daha az görülür
        if en is None or z > en[0]:
            en = (z, oran, (R - j) * K, m, float(kor[j]), mad)
        if oran == 1.0:
            dokunma = float(kor[R])  # altyazı olduğu gibi kalsa
    z, oran, kay, m, tepe, mad = en
    h = (a + b) // 2
    yarilar = [(R - int(_kor(m, c, x, y, R).argmax())) * K for x, y in ((a, h), (h, b))]
    tutarli = abs(yarilar[0] - yarilar[1]) <= 1.0
    ustunluk = (tepe - dokunma) / mad
    degisim = abs((oran - 1.0) * bas + kay)
    # kayıtlı bölümlerde (720 deneme): 207 düzeldi, hiçbiri bozulmadı; küçük (<1 sn)
    # kaymalar bütün bölüm dinlenince düzelir
    uygula = tutarli and z >= 4.5 and ustunluk >= 1.0 and degisim >= 1.0
    return {"harita": {"oran": float(oran), "parcalar": [[0.0, round(float(kay), 3)]]}, "z": round(float(z), 1),
            "uygula": bool(uygula), "tutarli": bool(tutarli), "degisim": round(float(degisim), 2)}


# ------------------------------------------------------------------ gömülü altyazı örnek

def gomulu_cizelge(izler: list[list[tuple[float, float]]], konusma: np.ndarray, bilinen: np.ndarray) -> np.ndarray | None:
    """Gömülü altyazının satırlarından konuşma çizelgesi (0/1). Seyrek iz (yalnız
    tabela/yabancı replik) ya da sesle açıkça uyuşmayan iz kullanılmaz: None."""
    sure = float(bilinen.sum()) * K
    ar = max(izler, key=len, default=[])
    if sure < 120 or len(ar) < 3 * sure / 60:
        return None
    n = len(konusma)
    # hatalı birleştirilmiş dosyada gömülü altyazı da kayık olabilir
    _, kay, z = _genel(ar, _merkezli(konusma, bilinen), (1.0,), 60.0)
    if z >= 8 and abs(kay) > 1.5:
        return None
    return _maske(ar, n, 1.0, 0.0)


# ------------------------------------------------------------------ ses okuma işi

_METIN_IZI = ("subrip", "srt", "ass", "ssa", "mov_text", "webvtt", "text")
_EKSIK_IZ = re.compile(r"forced|sign|song|zorunlu|karaoke", re.I)
_DIL = {"tr": "tur", "tr-tr": "tur", "en": "eng", "en-us": "eng", "en-gb": "eng"}


def gomulu_izler(streams: list[dict]) -> list[tuple[int, str]]:
    """Örnek alınacak gömülü altyazılar: (altyazı izleri içindeki sıra, dil). Resim
    biçimliler (PGS/VobSub) ve yalnız tabela/yabancı replik taşıyanlar alınmaz.
    Türkçe ve İngilizce, ikisi de yoksa ilk uygun iz."""
    aday = []
    for i, s in enumerate(x for x in streams if x.get("codec_type") == "subtitle"):
        e, h = s.get("tags") or {}, s.get("disposition") or {}
        if s.get("codec_name") not in _METIN_IZI or h.get("forced") or _EKSIK_IZ.search(str(e.get("title") or "")):
            continue
        dil = str(e.get("language") or "").lower()
        aday.append((bool(h.get("hearing_impaired")) or "sdh" in str(e.get("title") or "").lower(), i, _DIL.get(dil, dil)))
    aday.sort()
    sec = [next((x for x in aday if x[2] == dil), None) for dil in ("tur", "eng")]
    return [(x[1], x[2]) for x in (sec if any(sec) else aday[:1]) if x]


def _probe(url: str, diller: tuple[str, ...]) -> tuple[float, int, int, list[tuple[int, str]]]:
    """(süre, ses izi sırası, kanal sayısı, gömülü altyazılar). Ses: oynatıcının da
    seçeceği dildeki iz (tercih sırasıyla), yoksa ilk ses izi."""
    r = subprocess.run(
        ["ffprobe", "-v", "error", "-rw_timeout", "15000000", "-show_entries",
         "format=duration:stream=codec_type,codec_name,channels:stream_tags=language,title"
         ":stream_disposition=forced,hearing_impaired", "-of", "json", url],
        capture_output=True, timeout=40, check=True)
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
    return sure, sira, int(sesler[sira].get("channels") or 2), gomulu_izler(d.get("streams", []))


class Dinleme:
    """Bir videonun sesini arka planda okuyup konuşma çizelgesini çıkarır.
    İzleyicinin bulunduğu yerden sona, sonra baştan oraya kadar okur."""

    BLOK = 60.0  # bu kadar saniyelik ses birikince işlenir

    def __init__(self, anahtar: str, klasor: Path | None):
        self.anahtar = anahtar
        self.dosya = klasor / (re.sub(r"[^0-9a-z]", "_", anahtar)[:120] + ".npz") if klasor else None
        self.kilit = threading.Lock()
        self.sure = 0.0
        self.konusma = np.zeros(0, np.float32)
        self.bilinen = np.zeros(0, bool)
        self.surum = 0  # her yeni blokta artar
        self.bitti = False
        self.hata: str | None = None
        self.calisiyor = False
        self.son_istek = time.time()
        self.iz: tuple[int, int] | None = None  # (ses izi, kanal sayısı)
        self.gomulu_iz: list[tuple[int, str]] = []
        # dil → {(başlangıç ms, metin): (başlangıç, bitiş)}
        self.gomulu: dict[str, dict[tuple[int, str], tuple[float, float]]] = {}
        self._ornek: tuple[int, np.ndarray | None] = (-1, None)
        self.oncelikli = False  # izleyicinin sardığı yer şu an okunuyor
        self.oncelik_no = 0     # kaç kez böyle bir yer okundu
        self._yukle()

    def _yukle(self):
        if not (self.dosya and self.dosya.exists()):
            return
        try:
            v = np.load(self.dosya)
            self.sure = float(v["sure"])
            self.konusma = v["konusma"].astype(np.float32) / 255
            self.bilinen = v["bilinen"].astype(bool)
            self.bitti = bool(v["bitti"])
            if "gomulu" in v:
                self.gomulu = {dil: {(int(a * 1000), m): (a, b) for a, b, m in l} for dil, l in json.loads(str(v["gomulu"])).items()}
            self.surum = 1
        except Exception:
            pass

    def _kaydet(self):
        if not self.dosya:
            return
        try:
            tmp = self.dosya.with_suffix(".tmp.npz")
            with self.kilit:
                gomulu = json.dumps({dil: [(a, b, m) for (_, m), (a, b) in x.items()] for dil, x in self.gomulu.items()})
            np.savez_compressed(tmp, sure=self.sure, konusma=(self.konusma * 255).round().astype(np.uint8),
                                bilinen=self.bilinen, bitti=self.bitti, gomulu=np.array(gomulu))
            os.replace(tmp, self.dosya)
        except OSError:
            pass

    def kapsam(self) -> float:
        return float(self.bilinen.mean()) if len(self.bilinen) else 0.0

    def anlik(self):
        """(konuşma çizelgesi, bilinen yerler, sürüm, gömülü altyazıdan mı)"""
        with self.kilit:
            konusma, bilinen, surum = self.konusma.copy(), self.bilinen.copy(), self.surum
            izler = [sorted(x.values()) for x in self.gomulu.values()]
            eski = self._ornek
        if eski[0] != surum:
            eski = (surum, gomulu_cizelge(izler, konusma, bilinen))
            with self.kilit:
                self._ornek = eski
        return (konusma if eski[1] is None else eski[1]), bilinen, surum, eski[1] is not None

    def gomulu_srt(self, dil: str) -> str:
        with self.kilit:
            l = sorted((a, b, m) for (_, m), (a, b) in self.gomulu.get(dil, {}).items())
        return "\n\n".join(f"{i + 1}\n{_zaman_yaz(a)} --> {_zaman_yaz(b)}\n{m}" for i, (a, b, m) in enumerate(l))

    def _gomulu_ekle(self, bas: float, dil: str, yol: Path, son: bool):
        try:
            metin = yol.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n")
        except OSError:
            return
        bloklar = metin.split("\n\n")
        if not son:
            bloklar = bloklar[:-1]  # sonuncusu yarım yazılmış olabilir
        yeni = {}
        for b in bloklar:
            m = _ZAMAN.search(b)
            yazi = b[m.end():].strip() if m else ""
            if yazi:
                x, z = _zaman_oku(m)
                if z > x:
                    yeni[(int(round((bas + x) * 1000)), yazi)] = (round(bas + x, 3), round(bas + z, 3))
        with self.kilit:
            g = self.gomulu.setdefault(dil, {})
            for (t, yazi), v in yeni.items():
                # aynı yer iki kez okunduysa (başlangıç çevresi + olağan okuma) zaman birkaç ms oynar
                if not any((t + k, yazi) in g for k in range(-60, 61)):
                    g[(t, yazi)] = v

    def baslat(self, url: str, baslangic: float, diller: tuple[str, ...], sinir: threading.Semaphore):
        with self.kilit:
            self.son_istek = time.time()
            if self.calisiyor or self.bitti:
                return
            self.calisiyor = True
            self.hata = None
        threading.Thread(target=self._calis, args=(url, baslangic, diller, sinir), daemon=True).start()

    def _calis(self, url, baslangic, diller, sinir):
        _geri_planda()
        try:
            # başlangıç yeri ayrı sıradan geçer: başkalarının uzun süren tam dinlemesi
            # yeni açılan videoyu bekletmesin
            with _erken_sinir:
                sure, iz, kanal, gomulu_iz = _probe(url, diller)
                with self.kilit:
                    self.iz, self.gomulu_iz = (iz, kanal), gomulu_iz
                    if len(self.konusma) != int(sure / K):
                        self.sure = sure
                        self.konusma = np.zeros(int(sure / K), np.float32)
                        self.bilinen = np.zeros(int(sure / K), bool)
                b0 = max(0.0, min(baslangic - ERKEN_ONCE, sure - 120))
                # başlangıç yerinin çevresi önce, parça parça aynı anda: oynatma başlamadan eşitlenebilsin
                ilk = [(t, min(t + 30.0, sure)) for t in np.arange(b0, min(sure, b0 + ERKEN_ONCE + ERKEN_SONRA), 30.0)]
                isler = [threading.Thread(target=self._oku_sessiz, args=(url, float(x), y, iz, kanal), daemon=True)
                         for x, y in ilk]
                for t in isler:
                    t.start()
                for t in isler:
                    t.join()
            with sinir:
                araliklar_ = [(b0, sure)] + ([(0.0, b0)] if b0 > 0 else [])
                for bas, son in araliklar_:
                    self._oku(url, bas, son, iz, kanal)
                with self.kilit:
                    self.bitti = bool(self.bilinen.mean() > 0.97)
                    self.surum += 1
                self._kaydet()
        except Exception as e:  # ağ, ffmpeg, bozuk dosya
            with self.kilit:
                self.hata = str(e)[:200]
            self._kaydet()
        finally:
            with self.kilit:
                self.calisiyor = False

    def _oku_sessiz(self, *a):
        try:
            self._oku(*a, atla=False)
        except Exception:
            pass  # sıradaki okuma bu kısmı yeniden dener

    def oncelik(self, url: str, konum: float):
        """İzleyici henüz dinlenmemiş bir yere sardıysa orası sıradan önce okunur."""
        with self.kilit:
            if self.bitti or not self.calisiyor or self.oncelikli or not self.iz or not len(self.bilinen):
                return
            sure, (iz, kanal) = self.sure, self.iz
            b0 = max(0.0, min(konum - ERKEN_ONCE, sure - 120))
            parcalar = []
            for t in np.arange(b0, min(sure, b0 + ERKEN_ONCE + ERKEN_SONRA), 30.0):
                i, j = int(t / K), int(min(t + 30.0, sure) / K)
                if j > i and self.bilinen[i:j].mean() < 0.9:
                    parcalar.append((float(t), min(float(t) + 30.0, sure)))
            # bir-iki parça eksikse olağan okuma zaten oraya geliyordur
            if len(parcalar) < 3:
                return
            self.oncelikli = True

        def calis():
            _geri_planda()
            try:
                isler = [threading.Thread(target=self._oku_sessiz, args=(url, x, y, iz, kanal), daemon=True) for x, y in parcalar]
                for t in isler:
                    t.start()
                for t in isler:
                    t.join()
            finally:
                with self.kilit:
                    self.oncelikli = False
                    self.oncelik_no += 1

        threading.Thread(target=calis, daemon=True).start()

    def bolge_hazir(self, bas: float) -> bool:
        with self.kilit:
            if not len(self.bilinen):
                return False
            a, b = bolge(bas, len(self.bilinen))
            return b > a and float(self.bilinen[a:b].mean()) >= 0.95

    def _oku(self, url, bas, son, iz, kanal, atla=True):
        with tempfile.TemporaryDirectory(prefix="naphian-alt-", ignore_cleanup_errors=True) as k:
            geldi = self._oku_ffmpeg(url, bas, son, iz, kanal, atla, Path(k))
        if not geldi and self.gomulu_iz:
            self.gomulu_iz = []  # bozuk altyazı izi ses okumasını da düşürmesin
            self._oku_ffmpeg(url, bas, son, iz, kanal, atla, None)

    def _oku_ffmpeg(self, url, bas, son, iz, kanal, atla, klasor: Path | None) -> bool:
        # bu aralıkta zaten bilinen baştaki kısmı atla (önceki çalışmadan)
        i0 = int(bas / K)
        while atla and i0 < int(son / K) and self.bilinen[i0:i0 + int(self.BLOK / K)].all():
            i0 += int(self.BLOK / K)
        bas = i0 * K
        if bas >= son - 1:
            return True
        af = ["-af", "pan=mono|c0=FC"] if kanal >= 3 else ["-ac", "1"]
        # altyazılar aynı okumada ayrı dosyalara yazılır
        altlar = [(dil, klasor / f"{n}.srt", n) for n, dil in self.gomulu_iz] if klasor else []
        # Süre her çıkışa yazılır: yalnız girişte verilirse ffmpeg 6.1 altyazı izi varken
        # durmayıp dosyayı okumayı sürdürüyor, bellek 1 GB'ı geçip sunucuyu düşürüyordu.
        sure = ("-t", f"{son - bas:.2f}")
        alt_arg = [x for _, yol, n in altlar for x in ("-map", f"0:s:{n}", *sure, "-c:s", "srt", "-flush_packets", "1", "-f", "srt", str(yol))]
        p = subprocess.Popen(
            ["nice", "-n", "5", "ffmpeg", "-v", "quiet", "-nostdin", "-rw_timeout", "20000000", "-reconnect", "1",
             "-reconnect_streamed", "1", "-reconnect_delay_max", "10", "-ss", f"{bas:.2f}",
             *sure, "-i", url, "-map", f"0:a:{iz}", *sure, "-vn", *af, "-ar", str(SR), "-f", "s16le", "-", *alt_arg],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        blok = int(self.BLOK * SR) * 2
        t = bas
        geldi = False
        try:
            while True:
                if time.time() - self.son_istek > SAHIPSIZ:
                    break  # kimse sormuyor (izleyici çıktı): yarıda bırak, kaldığı yer saklı
                veri = p.stdout.read(blok)
                if not veri:
                    break
                geldi = True
                for dil, yol, _ in altlar:
                    self._gomulu_ekle(bas, dil, yol, False)
                ses = np.frombuffer(veri[:len(veri) // 2 * 2], dtype=np.int16)
                v = konusma_olasiligi(ses)
                i = int(round(t / K))
                j = min(len(self.konusma), i + len(v))
                with self.kilit:
                    self.konusma[i:j] = v[:j - i]
                    self.bilinen[i:j] = True
                    self.surum += 1
                t += len(ses) / SR
                if self.surum % 10 == 0:
                    self._kaydet()
            if geldi and altlar:
                try:
                    p.wait(timeout=5)  # altyazı dosyaları kapansın
                except subprocess.TimeoutExpired:
                    pass
                for dil, yol, _ in altlar:
                    self._gomulu_ekle(bas, dil, yol, True)
                with self.kilit:
                    self.surum += 1
        finally:
            p.kill()
            p.wait()
        return geldi


# ------------------------------------------------------------------ sunucu ucu
import hashlib  # noqa: E402
import logging  # noqa: E402
from typing import Callable  # noqa: E402
from urllib.parse import urlparse  # noqa: E402

from fastapi import APIRouter, Depends, HTTPException  # noqa: E402
from pydantic import BaseModel, Field  # noqa: E402

log = logging.getLogger("naphian.esitle")
# Yalnız TorBox akış adresleri (ffmpeg başka yerlere istek atmasın).
IZINLI = (".tb-cdn.st", ".torbox.app")
_ayni_anda = threading.Semaphore(3)  # aynı anda baştan sona okunan video sayısı
_erken_sinir = threading.Semaphore(6)  # aynı anda başlangıç yeri okunan video sayısı
_dinlemeler: dict[str, Dinleme] = {}
_dinleme_kilit = threading.Lock()
_sonuc_onbellek: dict[tuple[str, str, int], dict] = {}
_sonuc_kilit = threading.Lock()
# (video, altyazı + metin özeti) → o metne en son verilen harita
_verilen: dict[tuple[str, str], dict] = {}
_icindeki: dict[tuple[str, str], dict] = {}  # (adres, metin özeti) → videonun kendi altyazısına göre sonuç
OYNAMA = 0.25  # iki sonuç arasındaki fark bundan azsa eskisi kalır (ekrandaki altyazı oynayıp durmasın)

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
CREATE TABLE IF NOT EXISTS altyazi_harita (
  video TEXT NOT NULL,
  sub TEXT NOT NULL,
  harita TEXT NOT NULL,
  uymuyor INTEGER NOT NULL,
  z REAL NOT NULL,
  created INTEGER NOT NULL,
  PRIMARY KEY (video, sub)
);
"""


def _klasor() -> Path | None:
    d = Path(os.environ.get("DATA_DIR", "data")) / "konusma"
    try:
        d.mkdir(parents=True, exist_ok=True)
        return d
    except OSError:
        return None


def dinleme(video: str) -> Dinleme:
    with _dinleme_kilit:
        d = _dinlemeler.get(video)
        if d is None:
            d = _dinlemeler[video] = Dinleme(video, _klasor())
            # eskileri bellekten at (diskte kalır)
            if len(_dinlemeler) > 40:
                for k, x in sorted(_dinlemeler.items(), key=lambda kv: kv[1].son_istek)[:10]:
                    if not x.calisiyor:
                        _dinlemeler.pop(k, None)
        return d


def harita(db, video: str, sub: str) -> dict | None:
    """Kalıcı (ses tamamen dinlenerek bulunmuş) düzeltme. {"harita", "uymuyor"}"""
    if not video:
        return None
    with db() as c:
        r = c.execute("SELECT harita, uymuyor FROM altyazi_harita WHERE video=? AND sub=?", (video, sub)).fetchone()
    if not r:
        return None
    return {"harita": json.loads(r["harita"]), "uymuyor": bool(r["uymuyor"])}


def oto(db, video: str, sub: str) -> tuple[float, float] | None:
    """Eski sürümün sesten bulduğu (oran, gecikme)."""
    if not video:
        return None
    with db() as c:
        r = c.execute("SELECT oran, gecikme FROM altyazi_oto WHERE video=? AND sub=?", (video, sub)).fetchone()
    return (r["oran"], r["gecikme"]) if r else None


def onbellege_yaz(db, video: str, metin: str, sonuc: dict) -> None:
    """Eski uç için: bu metin zaten düzeltilmiş (yeniden hesaplanmasın)."""
    ozet = hashlib.sha1(metin.encode("utf-8", "replace")).hexdigest()
    with db() as c:
        c.execute("INSERT OR REPLACE INTO altyazi_esitleme VALUES (?,?,?,?,?,?)",
                  (video, ozet, sonuc["gecikme"], sonuc["oran"], sonuc["belirginlik"], int(time.time())))


def _metin_anahtari(video: str, sub: str, srt: str) -> tuple[str, str]:
    return video, sub + hashlib.sha1(srt.encode("utf-8", "replace")).hexdigest()[:16]


def harita_farki(ar, h1: dict, h2: dict) -> float:
    """İki haritanın satır başlangıçlarında verdiği en büyük fark (sn)."""
    def yeni(h):
        a = np.array([x[0] for x in ar])
        p = sorted(h["parcalar"])
        i = np.clip(np.searchsorted([x[0] for x in p], a + 1e-6, side="right") - 1, 0, None)
        return a * h["oran"] + np.array([x[1] for x in p])[i]

    return float(np.abs(yeni(h1) - yeni(h2)).max()) if len(ar) else 0.0


def verilecek(video: str, sub: str, srt: str, s: dict) -> str | None:
    """Uygulamaya gidecek metin. None: bir şey değişmedi/kanıt yetersiz (eldeki kalsın)."""
    if s["uygula"]:
        h = s["harita"]
    elif s.get("oturuyor"):
        # metin zaten doğru: önce verilmiş erken düzeltme varsa geri alınmalı
        h = {"oran": 1.0, "parcalar": [[0.0, 0.0]]}
    else:
        return None
    k = _metin_anahtari(video, sub, srt)
    with _sonuc_kilit:
        eski = _verilen.get(k)
    if eski is not None and harita_farki(araliklar(srt), eski, h) < OYNAMA:
        h = eski
    with _sonuc_kilit:
        if len(_verilen) > 1000:
            _verilen.clear()
        _verilen[k] = h
    return uygula_parcali(srt, h)


def _hizala_onbellekli(d: Dinleme, sub: str, srt: str) -> dict | None:
    konusma, bilinen, surum, gomulu = d.anlik()
    if not len(bilinen):
        return None
    ozet = hashlib.sha1(srt.encode("utf-8", "replace")).hexdigest()[:16]
    # ses ilerledikçe (her ~%3'te) yeniden hesaplanır
    anahtar = (d.anahtar, sub + ozet + ("g" if gomulu else ""), -1 if d.bitti else (int(bilinen.mean() * 33) * 1000 + d.oncelik_no) * 10 + min(surum, 3))
    with _sonuc_kilit:
        if anahtar in _sonuc_onbellek:
            return _sonuc_onbellek[anahtar]
    try:
        s = hizala(srt, konusma, bilinen)
    except ValueError:
        return None
    s["kapsam"] = round(float(bilinen.mean()), 3)
    with _sonuc_kilit:
        if len(_sonuc_onbellek) > 500:
            _sonuc_onbellek.clear()
        _sonuc_onbellek[anahtar] = s
    return s


class AltyaziIn(BaseModel):
    sub: str = Field(pattern=r"^[0-9a-f]{16}$")
    srt: str = Field(max_length=900_000)


class Esitle2In(BaseModel):
    url: str = Field(max_length=2000)
    video: str = Field(max_length=220)
    baslangic: float = Field(default=0.0, ge=0, le=100_000)
    konum: float | None = Field(default=None, ge=0, le=100_000)  # şu an izlenen yer
    diller: list[str] = Field(default_factory=lambda: ["tur", "eng"], max_length=6)
    altyazilar: list[AltyaziIn] = Field(max_length=12)
    gomulu: bool = False  # videonun içindeki Türkçe altyazı da istensin (tarayıcı kendisi okuyamaz)


class EsitleIn(BaseModel):
    url: str = Field(max_length=2000)
    video: str = Field(max_length=220)
    sub: str = Field(pattern=r"^[0-9a-f]{16}$")
    srt: str = Field(max_length=900_000)
    diller: list[str] = Field(default_factory=lambda: ["tur", "eng"], max_length=6)


def birlestir(harita_: dict, oran1: float, gecikme1: float) -> dict:
    """Metne önce t → t*oran1 + gecikme1, sonra harita_ uygulanmışsa: ikisinin
    birleşimi (orijinal metne göre tek harita)."""
    o2 = float(harita_.get("oran", 1.0))
    parcalar = [[0.0 if i == 0 else round((t0 - gecikme1) / oran1, 3), round(gecikme1 * o2 + k, 3)]
                for i, (t0, k) in enumerate(harita_["parcalar"])]
    return {"oran": oran1 * o2, "parcalar": parcalar}


def make_router(current_account: Callable[..., int], db, duzeltme: Callable[[str, str], tuple[float, float]],
                kayma_sil: Callable[[str, str], None], cekirdek: Callable[[str, dict], dict] | None = None) -> APIRouter:
    """duzeltme(video, sub): kalıcı harita yokken indirilen metne uygulanmış
    (oran, gecikme) (eski eşitleme ya da elle kayma). kayma_sil(video, sub):
    kalıcı harita yazılınca eski elle kaymaları siler (onlar eski, hatalı
    eşitlemeye göre yapılmıştı)."""
    with db() as c:
        c.executescript(TABLOLAR)
    r = APIRouter()

    def denetle(url: str, video: str) -> str:
        u = urlparse(url)
        if u.scheme != "https" or not (u.hostname or "").endswith(IZINLI):
            raise HTTPException(400, "Bu adres eşitlenemez")
        video = video.strip().lower()
        if not video.startswith(("h:", "f:")):
            raise HTTPException(400, "Geçersiz video")
        return video

    def kalici_yaz(video: str, sub: str, s: dict):
        # gönderilen metne o ana kadar uygulanmış olanla birleştir: harita orijinale göre saklanır
        o1, g1 = duzeltme(video, sub)
        h = birlestir(s["harita"] if s["uygula"] else {"oran": 1.0, "parcalar": [[0.0, 0.0]]}, o1, g1)
        with db() as c:
            c.execute("INSERT OR REPLACE INTO altyazi_harita VALUES (?,?,?,?,?,?)",
                      (video, sub, json.dumps(h), int(s["uymuyor"]), s["z"], int(time.time())))
        kayma_sil(video, sub)

    def icindeki(url: str, srt: str | None) -> dict | None:
        """Videonun içinde altyazı varsa zamanları dosyanın dizininden okunur (<1 sn, ses
        dinlenmez): {"var", "turkce", "durum", "srt"}. None: öğrenilemedi."""
        if cekirdek is None:
            return None
        k = (url, hashlib.sha1((srt or "").encode("utf-8", "replace")).hexdigest())
        with _sonuc_kilit:
            if k in _icindeki:
                return _icindeki[k]
        try:
            c = cekirdek("altyazi/oturt", {"url": url, "altyazilar": [] if srt is None else [srt]})
            s = {"var": bool(c["var"]), "turkce": bool(c["turkce"]), **(c["sonuc"][0] if c.get("sonuc") else {})}
        except Exception as e:  # çekirdek kapalı ya da eski: ses yolu sürer
            log.warning("videonun altyazısı okunamadı: %s", str(e)[:150])
            return None
        with _sonuc_kilit:
            if len(_icindeki) > 300:
                _icindeki.clear()
            _icindeki[k] = s
        return s

    @r.post("/api/altyazi/esitle2")
    def esitle2(body: Esitle2In, acc: int = Depends(current_account)):
        """Seçilen altyazıları videonun sesine oturtur. Ses arka planda baştan sona
        dinlenir; uygulama bu ucu durum "tamam" olana kadar 10-20 sn'de bir sorar,
        her seferinde o ana kadarki en iyi düzeltmeyi alır.
        Her altyazı için: srt (düzeltilmiş metin; değişiklik gerekmiyorsa null),
        uymuyor (bu videoya ait değil: başka altyazıya geçilmeli), uyum (0..1).
        Altyazılar henüz indirilmemişken boş listeyle çağrılırsa yalnız dinleme başlar."""
        video = denetle(body.url, body.video)
        d = dinleme(video)
        # Önce videonun kendi altyazısının zamanları. Hepsi onunla yerine oturduysa ses hiç
        # dinlenmez (içindeki Türkçe altyazı isteniyorsa o dinlerken çıkarılır).
        ic = {a.sub: icindeki(body.url, a.srt) for a in body.altyazilar}
        ilk = next(iter(ic.values()), None) if ic else icindeki(body.url, None)
        oturan = {k for k, x in ic.items() if x and x.get("durum") in ("dogru", "duzeldi")}
        if ilk and ilk["var"] and len(oturan) == len(ic) and not (body.gomulu and ilk["turkce"]):
            return {"durum": "tamam", "kapsam": 1.0, "hazir": True, "sonuclar": [
                {"sub": k, "srt": x.get("srt"), "uymuyor": False, "uyum": 1.0, "kesin": True} for k, x in ic.items()]}
        d.baslat(body.url, body.baslangic, tuple(x[:3].lower() for x in body.diller), _ayni_anda)
        if body.konum is not None:
            d.oncelik(body.url, body.konum)
        sonuclar = []
        for a in body.altyazilar:
            if a.sub in oturan:
                sonuclar.append({"sub": a.sub, "srt": ic[a.sub].get("srt"), "uymuyor": False, "uyum": 1.0, "kesin": True})
                continue
            kalici = harita(db, video, a.sub)
            if kalici is not None:
                # indirilirken zaten uygulandı; metin harita yazılmadan önce indirildiyse
                # (yanıtı yolda kaybolan ya da aynı anda izleyen biri) o metnin son hâli
                with _sonuc_kilit:
                    h = _verilen.get(_metin_anahtari(video, a.sub, a.srt))
                sonuclar.append({"sub": a.sub, "srt": uygula_parcali(a.srt, h) if h else None, "uymuyor": kalici["uymuyor"], "uyum": 1.0,
                                 "kesin": True})
                continue
            konusma, bilinen, _, _ = d.anlik()
            if not d.bitti and len(bilinen) and bilinen.sum() * K < ERKEN_SINIR:
                # yalnız başlangıç yeri dinlendi: oradaki kaymayı uygula (gerisi dinlendikçe gelir)
                e = erken_hizala(a.srt, konusma, bilinen, body.baslangic)
                sonuclar.append({"sub": a.sub, "srt": verilecek(video, a.sub, a.srt, e) if e else None,
                                 "uymuyor": False, "uyum": 0.0, "kesin": False, "z": e["z"] if e else 0.0, "parca": 1,
                                 "erken": True})
                continue
            s = _hizala_onbellekli(d, a.sub, a.srt)
            if s is None:
                sonuclar.append({"sub": a.sub, "srt": None, "uymuyor": False, "uyum": 0.0, "kesin": False})
                continue
            if d.bitti and s["dolu"] >= 8:
                kalici_yaz(video, a.sub, s)
            sonuclar.append({"sub": a.sub, "srt": verilecek(video, a.sub, a.srt, s),
                             "uymuyor": s["uymuyor"], "uyum": s["tutarlilik"] if not s["uymuyor"] else 0.0,
                             "kesin": d.bitti, "z": s["z"], "parca": len(s["harita"]["parcalar"])})
        durum = "tamam" if d.bitti else ("hata" if d.hata and not d.calisiyor else "dinleniyor")
        # hazir: başlangıç yeri için düzeltme çıktı (uygulama oynatmayı bunu bekleyerek başlatır)
        hazir = durum != "dinleniyor" or all(x["kesin"] for x in sonuclar) or d.bolge_hazir(body.baslangic)
        yanit = {"durum": durum, "kapsam": round(d.kapsam(), 3), "hazir": bool(hazir), "sonuclar": sonuclar}
        if body.gomulu and len(d.gomulu.get("tur", ())) >= 3 * d.kapsam() * d.sure / 60:
            yanit["gomulu"] = {"dil": "tur", "srt": d.gomulu_srt("tur"), "tam": d.bitti}
        return yanit

    @r.post("/api/altyazi/esitle")
    def esitle_ucu(body: EsitleIn, acc: int = Depends(current_account)):
        """Eski uygulamalar için: tek altyazı, sonuç gelene kadar bekler (en çok
        ~2 dk). Dönen srt düzeltilmiş metin ya da null."""
        video = denetle(body.url, body.video)
        kalici = harita(db, video, body.sub)
        if kalici is not None:
            return {"gecikme": 0.0, "oran": 1.0, "belirginlik": 0.0, "srt": None}
        d = dinleme(video)
        d.baslat(body.url, 0.0, tuple(x[:3].lower() for x in body.diller), _ayni_anda)
        bitis = time.time() + 110
        s = None
        while time.time() < bitis:
            time.sleep(5)
            d.son_istek = time.time()
            s = _hizala_onbellekli(d, body.sub, body.srt)
            if d.bitti or (not d.calisiyor and d.hata) or (s and s["kapsam"] > 0.5):
                break
        if d.bitti and s and s["dolu"] >= 8:
            kalici_yaz(video, body.sub, s)
        ok = bool(s and s["uygula"])
        return {"gecikme": 0.0, "oran": 1.0, "belirginlik": s["z"] if s else 0.0,
                "srt": uygula_parcali(body.srt, s["harita"]) if ok else None}

    return r


if __name__ == "__main__":
    # Deneme: python esitle.py <ses.raw (16k s16le mono)> <altyazı.srt>...
    import sys

    ses = np.fromfile(sys.argv[1], dtype=np.int16)
    t = time.time()
    v = konusma_olasiligi(ses)
    print(f"konuşma: {time.time() - t:.1f} sn")
    for yol in sys.argv[2:]:
        t = time.time()
        s = hizala(open(yol, encoding="utf-8", errors="replace").read(), v, np.ones(len(v), bool))
        print(yol, {k: v_ for k, v_ in s.items() if k != "harita"}, len(s["harita"]["parcalar"]), "parça",
              f"{time.time() - t:.1f} sn")
