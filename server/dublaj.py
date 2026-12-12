"""Resmî Türkçe dublaj: hak sahiplerinin Türkçe YouTube kanallarındaki tam bölüm ve filmler.

  GET /api/dublaj/resmi?ad=...&ad_tr=...&dizi=1&yil=2011&sezon=1&bolum=3
      → { "videolar": [{id, ad, kanal, sure, sezon, bolum, bu}], "toplam": n }

Yalnız KANALLAR'daki resmî kanallara bakılır; kullanıcıların yüklediği kopyalar
hiç aranmaz. Kanalların video listesi diskte tutulur, arka planda tazelenir
(ilk alış birkaç dakika sürer, sonrakiler yalnız yeni videoları sorar).
Oynatma youtube.py'nin /api/youtube/hazirla ucundan olur.
"""

from __future__ import annotations

import difflib
import json
import logging
import os
import re
import threading
import time
import unicodedata
from pathlib import Path
from typing import Callable

from fastapi import APIRouter, Depends

log = logging.getLogger("naphian.dublaj")

# Kimlik → (ad, adı Türkçe dublaj olduğunu söylemeyen videolar elensin mi)
KANALLAR: dict[str, tuple[str, bool]] = {
    "UCehmwSZGPod7JFbHJspmxzQ": ("Cartoon Network Türkiye", False),
    "UCEjjDxRBjrbZ65gABYBfROQ": ("Gumball Türkçe", False),
    "UCai9a-7GjCkWiaV7cCkIMJg": ("Cartoonito Türkiye", False),
    "UCiTtqNjfg2jLH2uraXbnwow": ("Disney Kids Türkiye", False),
    "UCwXYPDSqsv61XlpfCpcwWRA": ("Mucize - Uğur Böceği ile Kara Kedi", False),
    "UCWbaNJJJQWBOX9U9H9K52Ag": ("Maşa ile Koca Ayı", False),
    "UCOTtx7aofPmgcwMp8cLQKHw": ("Şirinler Türkçe", False),
    "UCRNLjEyCK0xwC8DM6TqJqGA": ("Winx Club Türkiye", False),
    "UC9L62qJ7c4HXrqWC-eeWQww": ("Barbie Türkiye", False),
    "UC0M8NhDag8NahumrVNhIuag": ("PAW Patrol Türkiye", False),
    "UCqHtl9mLowWQ479gcxweLZg": ("Spacetoon Türkiye", False),
    "UCIA3D9AIv1U3HovkShdnoyg": ("Transformers Türkçe", False),
    "UCXubWkywqYY41EplUGEUwQg": ("WildBrain Çocuklar", False),
    "UCYCHeTWq8auCOnmnhnQLq-w": ("Bir Film", True),
}

# Kanalda kullanılan ad, yapımın adından farklıysa: (yapım adı, ilk yıl, son yıl,
# başlıktaki adlar, en az sn, en çok sn). Aynı adlı eski ve yeni dizi süreyle ayrılır.
TAKMA: list[tuple[str, int, int, tuple[str, ...], int, int]] = [
    ("the amazing world of gumball", 0, 9999, ("gumball",), 0, 15 * 60),
    ("miraculous tales of ladybug cat noir", 0, 9999, ("mucize", "miraculous", "mucize ugur bocegi ile kara kedi"), 18 * 60, 30 * 60),
    ("miraculous tales of ladybug and cat noir", 0, 9999, ("mucize", "miraculous", "mucize ugur bocegi ile kara kedi"), 18 * 60, 30 * 60),
    ("ben 10", 0, 2015, ("ben 10",), 18 * 60, 30 * 60),
    ("ben 10", 2016, 9999, ("ben 10",), 0, 15 * 60),
    ("regular show", 0, 9999, ("surekli dizi",), 0, 30 * 60),
    ("adventure time", 0, 9999, ("adventure time", "macera zamani"), 0, 30 * 60),
    ("caillou", 0, 9999, ("caillou", "caillou turkce", "kayu"), 0, 30 * 60),
    ("the smurfs", 0, 9999, ("sirinler",), 0, 30 * 60),
    ("paw patrol", 0, 9999, ("paw patrol", "paw patrol turkiye", "pati devriyesi"), 0, 30 * 60),
    ("winx club", 0, 2024, ("winx club",), 18 * 60, 30 * 60),
]

# Tam bölüm olmayanlar: derleme, sahne, canlı tekrar, müzik, tanıtım…
ELE = re.compile(
    r"\b(derleme\w*|canli|live|marat\w+|en iyi\w*|en komik\w*|en sevimli\w*|en tatli\w*|en duygusal\w*|en buyulu\w*|sahne\w*|anlar\w*|anlari|"
    r"compil\w*|collection|koleksiyon\w*|best of|moments|scenes|fragman\w*|trailer|teaser|tanitim\w*|yakinda|klip\w*|sarki\w*|muzik\w*|music|song\w*|"
    r"karaoke|remix\w*|vlog\w*|diy|nasil yapilir|nasil cizilir|oyun\w* oyna\w*|gameplay|top 10|ilk 10|dakika uzunlugunda|\d+ dakika|\d+ dk|\d+ saat\w*|\d+ sa|"
    r"tum bolumler\w*|full episodes?|english|ingilizce|altyazili?|paket \d+|bolum koleksiyonu|tepki\w*|reaction|shorts|efsane maclar|ozet\w*|kamera arkasi|fan yapimi|neler olmustu|ilk ve son|sirlari acikliyor|bolum birden)\b"
)
# Bu kanallar kısa sahneleri de ayrı video yapar: "tam bölüm" yazmayan, numarasız ve
# kısa olanlar bölüm sayılmaz
KESIT_KANALI = {"UCehmwSZGPod7JFbHJspmxzQ", "UCai9a-7GjCkWiaV7cCkIMJg", "UCiTtqNjfg2jLH2uraXbnwow", "UCwXYPDSqsv61XlpfCpcwWRA"}
TAM = re.compile(r"\b(tam|tum|full) bolum\w*\b")
DUBLAJ = re.compile(r"\b(turkce dublaj\w*|turkish dub\w*)\b")
ONEMSIZ = re.compile(
    r"^(tam bolum\w*|tum bolum|tam film|turkce tam film|yeni bolum\w*|yeni full bolum\w*( izle)?|full bolum\w*( izle)?|yeni|full|turkce dublajli|bolum|nostaljik tam bolum|tv den once youtube\W?(da|ta)|turkce dublaj\w*|"
    r"cizgi filmler?|animasyon|cocuklar icin cizgi filmler|turk cocuk cizgi filmleri|simdi spacetoon tv de|full bolum izle|sezon \d+|\d+ sezon|"
    r"cartoon network\w*( turkiye)?|cartoonnetwork\w*|cartoonitoturkiye|disneyplustr|disney channel\w*( turkiye)?|disney turkiye|wildbrain \w+|"
    r"transformers turkce|barbie turkiye|paw patrol turkiye|masha and the bear( turkey)?)$"
)
AYIR = re.compile(r"\s*[|•▶]\s*|\s+[-–—I]\s+|\s*\[|\]\s*|\s*@")

TAM_YENILE = 14 * 86400     # silinen videolar listeden düşsün
YENI_BAK = 12 * 3600


def sade(s: str) -> str:
    s = s.replace("ı", "i").replace("İ", "i").lower()
    s = "".join(c for c in unicodedata.normalize("NFKD", s) if not unicodedata.combining(c))
    s = re.sub(r"['’`]", " ", s).replace("&", " ")
    return re.sub(r"[^a-z0-9]+", " ", s).strip()


def sezon_bolum(t: str) -> tuple[int | None, int | None]:
    """Sadeleştirilmiş başlıktan (sezon, bölüm)."""
    for d in (r"\bs0*(\d{1,2}) ?e0*(\d{1,3})\b", r"\bsezon (\d{1,2}) bolum (\d{1,3})\b", r"\b(\d{1,2}) sezon (\d{1,3}) bolum\b"):
        if m := re.search(d, t):
            return int(m[1]), int(m[2])
    sez = re.search(r"\bsezon (\d{1,2})\b", t) or re.search(r"\b(\d{1,2}) sezon\b", t)
    bol = re.search(r"\b(\d{1,3}) bolum\b", t)
    return (int(sez[1]) if sez else None), (int(bol[1]) if bol else None)


def _parcala(baslik: str) -> list[str]:
    return [p for p in (x.strip(" -–|:!.") for x in AYIR.split(baslik) if x) if sade(p)]


def _yalin(p: str) -> str:
    """'Beyblade X 42. Bölüm' → 'beyblade x' (başlık parçasından yapım adı)"""
    return re.sub(r"( (s\d+ e\d+|sezon \d+|\d+ sezon|bolum \d+|\d+ bolum))+$", "", " " + sade(p)).strip()


def eslestir(liste: list[list], ad: str, ad_tr: str = "", dizi: bool = True, yil: int = 0,
             sezon: int | None = None, bolum: int | None = None) -> list[dict]:
    """`liste`: [kanal, id, süre, başlık] satırları."""
    adlar = {a for a in (sade(ad), sade(ad_tr)) if len(a) >= 3}
    if not adlar:
        return []
    en_az, en_cok = (9 * 60, 35 * 60) if dizi else (55 * 60, 4 * 3600)
    if dizi:
        for yapim, y1, y2, takma, t1, t2 in TAKMA:
            if yapim in adlar and (not yil or y1 <= yil <= y2):
                adlar |= set(takma)
                en_az, en_cok = max(en_az, t1), t2
                break
    out, gorulen = [], set()
    for kanal, vid, sure, baslik in liste:
        if not en_az <= sure <= en_cok or vid in gorulen or kanal not in KANALLAR:
            continue
        t = sade(baslik)
        if KANALLAR[kanal][1] and not DUBLAJ.search(t):
            continue
        if ELE.search(t):
            continue
        parca = _parcala(baslik)
        yalin = [_yalin(p) for p in parca]
        if dizi:
            if not any(y in adlar for y in yalin):
                continue
        else:
            # filmde parantez içi özgün ad ve küçük yazım farkı olabilir
            aday = yalin + [sade(x) for p in parca for x in re.findall(r"\(([^)]+)\)", p)] + [sade(re.sub(r"\([^)]*\)", "", p)) for p in parca]
            if not any(a in adlar or any(len(n) > 8 and difflib.SequenceMatcher(None, a, n).ratio() >= 0.92 for n in adlar) for a in aday if a):
                continue
        s, b = sezon_bolum(t)
        if dizi and kanal in KESIT_KANALI and b is None and sure < 18 * 60 and not TAM.search(t):
            continue
        gorulen.add(vid)
        kalan = [p for p, y in zip(parca, yalin) if y and y not in adlar and not ONEMSIZ.match(sade(p))]
        isim = kalan[0] if dizi and kalan else "" if dizi and b is not None else parca[0] if parca else baslik
        # emoji ve süsler
        isim = re.sub(r"\s+", " ", "".join(c for c in isim if unicodedata.category(c) not in ("So", "Sk", "Cs", "Cf", "Mn", "Co", "Cn"))).strip(" -–:.,")
        # "Yeni Sezon", "Bölüm 5" gibi yalnız numaradan ibaretse
        if re.fullmatch(r"((yeni|tam) )?(sezon|bolum|\d+| )+", sade(isim)):
            isim = ""
        isim = isim or (f"{b}. bölüm" if b is not None else baslik.strip())
        bu = b is not None and b == bolum and (s == sezon or (s is None and sezon == 1))
        out.append({"id": vid, "ad": isim, "kanal": KANALLAR[kanal][0], "sure": sure, "sezon": s, "bolum": b, "bu": bu})
    # aynı bölüm iki kanalda olabilir
    tek: dict[tuple, dict] = {}
    for v in out:
        tek.setdefault((v["sezon"], v["bolum"]) if v["sezon"] and v["bolum"] else (sade(v["ad"]), v["bolum"]), v)
    return sorted(tek.values(), key=lambda v: (not v["bu"], v["sezon"] or 99, v["bolum"] or 999, sade(v["ad"])))


# ------------------------------------------------------------------ kanal listesi


def _kanal_al(kanal: str, en_cok: int | None) -> list[list]:
    from yt_dlp import YoutubeDL

    ayar = {"quiet": True, "no_warnings": True, "extract_flat": True, "skip_download": True, "cachedir": False,
            # başlıklar Türkçe gelsin (yoksa sunucunun diline göre çevrilmiş olabilir)
            "extractor_args": {"youtube": {"lang": ["tr"]}}}
    if en_cok:
        ayar["playlistend"] = en_cok
    with YoutubeDL(ayar) as ydl:
        info = ydl.extract_info(f"https://www.youtube.com/channel/{kanal}/videos", download=False) or {}
    return [[kanal, e["id"], int(e.get("duration") or 0), e.get("title") or ""] for e in info.get("entries") or []
            if e and e.get("id") and (e.get("duration") or 0) >= 9 * 60]


class Liste:
    def __init__(self, dosya: Path):
        self.dosya = dosya
        self.kanallar: dict[str, dict] = {}      # kanal → {tam, bakildi, videolar}
        try:
            self.kanallar = json.loads(dosya.read_text("utf-8"))
        except (OSError, ValueError):
            pass

    def videolar(self) -> list[list]:
        return [v for k in KANALLAR for v in self.kanallar.get(k, {}).get("videolar", [])]

    def tazele(self, al: Callable[[str, int | None], list[list]] = _kanal_al) -> None:
        for kanal in KANALLAR:
            simdi = time.time()
            e = self.kanallar.get(kanal)
            tam = not e or simdi - e["tam"] > TAM_YENILE
            if not tam and simdi - e["bakildi"] < YENI_BAK:
                continue
            try:
                yeni = al(kanal, None if tam else 60)
            except Exception as h:  # yt-dlp hataları çok çeşitli; eldeki liste kalır
                log.warning("kanal alınamadı %s: %s", KANALLAR[kanal][0], h)
                continue
            if tam:
                # geçici kesinti listeyi boşaltmasın
                if e and len(yeni) < len(e["videolar"]) // 2:
                    log.warning("kanal eksik geldi %s: %d", KANALLAR[kanal][0], len(yeni))
                    continue
                kayit = {"tam": simdi, "bakildi": simdi, "videolar": yeni}
            else:
                var = {v[1] for v in yeni}
                kayit = {**e, "bakildi": simdi, "videolar": yeni + [v for v in e["videolar"] if v[1] not in var]}
            self.kanallar = {**self.kanallar, kanal: kayit}
            gecici = self.dosya.with_suffix(".yeni")
            gecici.write_text(json.dumps(self.kanallar, ensure_ascii=False), "utf-8")
            os.replace(gecici, self.dosya)


def make_router(current_account: Callable[..., int], klasor: Path, arka_planda: bool = True) -> APIRouter:
    r = APIRouter()
    liste = Liste(klasor / "resmi_dublaj.json")

    def dongu():
        while True:
            try:
                liste.tazele()
            except Exception:
                log.exception("resmî dublaj listesi tazelenemedi")
            time.sleep(1800)

    if arka_planda:
        threading.Thread(target=dongu, daemon=True, name="resmi-dublaj").start()

    @r.get("/api/dublaj/resmi")
    def resmi(ad: str, ad_tr: str = "", dizi: bool = True, yil: int = 0, sezon: int | None = None, bolum: int | None = None,
              acc: int = Depends(current_account)):
        v = eslestir(liste.videolar(), ad[:200], ad_tr[:200], dizi, yil, sezon, bolum)
        return {"videolar": v[:400], "toplam": len(v)}

    return r
