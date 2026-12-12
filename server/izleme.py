"""Watch Naphian: izlerken gerekenler (televizyon ve bilgisayar sayfası).

  GET  /api/profiles/{pid}/devam
      → "İzlemeye devam et" listesi, yapım başına TEK kayıt: son açılan bölüm yarımsa o,
        bittiyse sıradaki bölüm (position 0, duration 0). Film bittiyse hiç çıkmaz.
  POST /api/atla  {url?, imdb?, meta_id?, sezon?, bolum?, kitsu?}
      → {"list": [{tur: "op"|"recap"|"ed", bas, son}], "sonraki": bool | null}
        `sonraki`: sıradaki bölüm yayınlandı mı (bilinmiyorsa null)

Atlama aralıkları sırayla: videonun kendi bölüm adları (bu kopyaya göre, en doğrusu),
anime için AniSkip (çekirdek), diziler için IntroDB (introdb.app, herkese açık; yalnız
IMDb kimliği, sezon ve bölüm sorulur).
"""

from __future__ import annotations

import json
import logging
import re
import subprocess
import threading
import time
from concurrent.futures import ThreadPoolExecutor, wait
from datetime import datetime, timezone
from typing import Callable
from urllib.parse import urlparse

import httpx
from fastapi import APIRouter, Depends
from pydantic import BaseModel, Field

import dublaj
from indir import IZINLI

log = logging.getLogger("naphian.izleme")
EN_COK = 30
_havuz = ThreadPoolExecutor(8, thread_name_prefix="izleme")
_probe_yer = threading.Semaphore(3)


class Bellek:
    """Süreli küçük önbellek; hata da kısa süre tutulur (aynı adres yoklanıp durmasın)."""

    def __init__(self, sure: float, en_cok: int = 2000):
        self.sure, self.en_cok, self.d, self.kilit = sure, en_cok, {}, threading.Lock()

    def al(self, k, yap: Callable):
        with self.kilit:
            v = self.d.get(k)
        if v and v[0] > time.time():
            return v[1]
        try:
            s, sure = yap(), self.sure
        except Exception as e:  # noqa: BLE001
            log.info("%s: %s", k, type(e).__name__)
            s, sure = None, 300
        with self.kilit:
            if len(self.d) >= self.en_cok:
                self.d.clear()
            self.d[k] = (time.time() + sure, s)
        return s


_bolumler = Bellek(6 * 3600)
_intro = Bellek(24 * 3600)


def bitti(e: dict) -> bool:
    p, d = float(e.get("position") or 0), float(e.get("duration") or 0)
    return d > 0 and (d - p < 180 or p / d > 0.94)


def _cinemeta_bolumleri(kimlik: str) -> list[dict]:
    """Yayınlanmış ve duyurulmuş bölümler, sırayla: {s, b, ad, kapak, yayinda, key, imdb, kitsu}"""
    m = dublaj._cinemeta(f"meta/series/{kimlik}").get("meta") or {}
    simdi, l = datetime.now(timezone.utc), []
    for v in m.get("videos") or []:
        s, b = v.get("season"), v.get("episode") or v.get("number")
        if not isinstance(s, int) or not isinstance(b, int) or s < 1:
            continue
        try:
            yayinda = datetime.fromisoformat(str(v.get("released") or v.get("firstAired")).replace("Z", "+00:00")) <= simdi
        except (ValueError, TypeError):
            yayinda = False
        l.append({"s": s, "b": b, "kapak": v.get("thumbnail"), "yayinda": yayinda, "key": f"{kimlik}:{s}:{b}", "imdb": kimlik, "kitsu": None})
    return sorted(l, key=lambda x: (x["s"], x["b"]))


def _katalog_bolumleri(e: dict, sor: Callable) -> list[dict]:
    """Cinemeta'da olmayanlar (anime, kanaldan üretilen diziler): uygulamanın kendi kataloğu."""
    p = {"preview": {"id": e["meta_id"], "kind": "Anime" if e.get("kind") == "anime" else "Series", "stype": e.get("stype") or "series",
                     "name": e.get("title") or "", "poster": None, "year": None, "background": None, "rating": None, "description": None, "genres": []}}
    try:
        d = sor("katalog/meta", p)
    except Exception:  # noqa: BLE001
        if not (d := dublaj.yedek_detay(p)):
            raise
    l = []
    for x in d.get("episodes") or []:
        h = x["target"]
        if x["season"] < 1:
            continue
        k = h.get("kitsu")
        key = f"kitsu:{k[0]}:{k[1] or 1}" if k else f"{h.get('imdb')}:{x['season']}:{x['episode']}"
        l.append({"s": x["season"], "b": x["episode"], "kapak": x.get("thumbnail"), "yayinda": True, "key": key, "imdb": h.get("imdb"), "kitsu": k})
    return l


def bolumler(e: dict, sor: Callable) -> list[dict]:
    kimlik = str(e.get("meta_id") or "")
    if not kimlik or e.get("kind") not in ("series", "anime"):
        return []

    def yap():
        if re.fullmatch(r"tt\d+", kimlik) and (l := _cinemeta_bolumleri(kimlik)):
            return l
        return _katalog_bolumleri(e, sor)

    return _bolumler.al(kimlik, yap) or []


def sonraki_kayit(e: dict, sor: Callable) -> dict | None:
    """Biten bölümün ardından gelenin kaydı; yoksa (dizi bitti, daha yayınlanmadı) None."""
    ortak = {**e, "position": 0, "duration": 0, "source_title": "", "filename": None, "yeni": True}
    if e.get("resmi"):  # resmî kanaldaki Türkçe bölüm: kanalın kendi sırası
        v = dublaj.videolar(str(e.get("meta_id") or ""), str(e.get("title") or ""))
        i = next((i for i, x in enumerate(v) if x["id"] == e["resmi"]), None)
        if i is None or v[i]["uzun"] or i + 1 >= len(v) or v[i + 1]["uzun"]:
            return None
        x = v[i + 1]
        return {**ortak, "key": "yt:" + x["id"], "hash": "yt:" + x["id"], "resmi": x["id"], "season": x["sezon"], "episode": x["bolum"],
                "source_title": x["ad"], "kapak": dublaj._kapak(x["id"])}
    l = bolumler(e, sor)
    i = next((i for i, x in enumerate(l) if x["key"] == e.get("key")), None)
    if i is None:
        i = next((i for i, x in enumerate(l) if (x["s"], x["b"]) == (e.get("season"), e.get("episode"))), None)
    if i is None or i + 1 >= len(l) or not l[i + 1]["yayinda"]:
        return None
    x = l[i + 1]
    return {**ortak, "key": x["key"], "hash": "", "season": x["s"], "episode": x["b"], "imdb": x["imdb"], "kitsu": x["kitsu"], "kapak": x["kapak"]}


def devam_listesi(kayitlar: list[dict], sor: Callable, sure: float = 6.0) -> list[dict]:
    """kayitlar: en yeni başta. Yapımın yalnız son açılan bölümü sayılır: 3. bölüme geçildiyse
    yarım kalmış 2. bölüm listede durmaz."""
    gorulen, secilen = set(), []
    for e in kayitlar:
        k = e.get("meta_id") or e.get("imdb") or e.get("title")
        if not k or k in gorulen:
            continue
        gorulen.add(k)
        secilen.append(e)
    secilen = [e for e in secilen if not bitti(e) or e.get("kind") != "movie"][:EN_COK]
    isler = {i: _havuz.submit(sonraki_kayit, e, sor) for i, e in enumerate(secilen) if bitti(e)}
    # yetişmeyen bu seferlik çıkmaz; arkada tamamlanıp bir sonraki açılışa hazır olur
    wait(isler.values(), timeout=sure)
    sonuc = []
    for i, e in enumerate(secilen):
        if i not in isler:
            sonuc.append(e)
        elif isler[i].done() and not isler[i].exception() and (s := isler[i].result()):
            sonuc.append(s)
    return sonuc


# ------------------------------------------------------------- intro / jenerik
_TUR = (("recap", re.compile(r"recap|previously|özet", re.I)),
        ("op", re.compile(r"intro|opening|açılış|^op\b|main title|title sequence", re.I)),
        ("ed", re.compile(r"credits|ending|outro|jenerik|^ed\b", re.I)))


def bolum_adlarindan(chapters: list[dict], sure: float) -> list[dict]:
    l = []
    for c in chapters:
        ad = str((c.get("tags") or {}).get("title") or "").strip()
        tur = next((t for t, r in _TUR if r.search(ad)), None)
        bas, son = float(c.get("start_time") or 0), float(c.get("end_time") or 0)
        # "Opening Credits" açılıştır; tersine baştaki "credits" jenerik değildir
        if tur == "ed" and sure and bas < sure * 0.5:
            tur = "op"
        if tur and son - bas > 5 and not (tur == "op" and (son - bas > 240 or (sure and bas > sure * 0.6))):
            l.append({"tur": tur, "bas": bas, "son": son})
    return l


def _videodan(url: str) -> list[dict]:
    u = urlparse(url)
    if u.scheme != "https" or not (u.hostname or "").endswith(IZINLI):
        return []
    with _probe_yer:
        r = subprocess.run(["ffprobe", "-v", "error", "-rw_timeout", "8000000", "-show_chapters", "-show_entries", "format=duration", "-of", "json", url],
                           capture_output=True, timeout=20, check=True)
    d = json.loads(r.stdout)
    return bolum_adlarindan(d.get("chapters") or [], float((d.get("format") or {}).get("duration") or 0))


def introdb_oku(v: dict) -> list[dict]:
    l = []
    for ad, tur in (("intro", "op"), ("recap", "recap"), ("outro", "ed")):
        x = v.get(ad)
        if not isinstance(x, dict) or x.get("start_sec") is None or x.get("end_sec") is None:
            continue
        bas, son = float(x["start_sec"]), float(x["end_sec"])
        if 5 < son - bas < (600 if tur == "ed" else 300):
            l.append({"tur": tur, "bas": bas, "son": son})
    return l


def _introdb(imdb: str, sezon: int, bolum: int) -> list[dict]:
    r = httpx.get("https://api.introdb.app/segments", params={"imdb_id": imdb, "season": sezon, "episode": bolum}, timeout=8)
    r.raise_for_status()
    return introdb_oku(r.json())


class AtlaIn(BaseModel):
    url: str = Field(default="", max_length=2000)
    imdb: str | None = Field(default=None, max_length=20)
    meta_id: str | None = Field(default=None, max_length=60)
    sezon: int | None = None
    bolum: int | None = None
    kitsu: list | None = Field(default=None, max_length=2)


def atla_listesi(b: AtlaIn, sor: Callable) -> list[dict]:
    def video():
        return _videodan(b.url) if b.url else []

    def acik():
        if b.kitsu:
            k, n = str(b.kitsu[0]), int(b.kitsu[-1] or 1) if len(b.kitsu) > 1 else 1
            v = _intro.al(("kitsu", k, n), lambda: sor("atla/anime", {"kitsu": k, "episode": n}))
            return [{"tur": x["kind"], "bas": x["start"], "son": x["end"]} for x in v or []]
        if b.sezon and b.bolum and re.fullmatch(r"tt\d{7,8}", b.imdb or ""):
            return _intro.al((b.imdb, b.sezon, b.bolum), lambda: _introdb(b.imdb, b.sezon, b.bolum)) or []
        return []

    l: list[dict] = []
    for is_ in [_havuz.submit(video), _havuz.submit(acik)]:
        try:
            for x in is_.result(timeout=25):
                # aynı türden ikincisi alınmaz: videonun kendi bölümleri önce geldi
                if all(x["tur"] != y["tur"] for y in l):
                    l.append(x)
        except Exception as e:  # noqa: BLE001
            log.info("atlama: %s", type(e).__name__)
    return sorted(l, key=lambda x: x["bas"])


def make_router(current_account: Callable, own_profile: Callable, db: Callable, sor: Callable) -> APIRouter:
    r = APIRouter()

    @r.get("/api/profiles/{pid}/devam")
    def devam(pid: int, acc: int = Depends(current_account)):
        own_profile(acc, pid)
        with db() as c:
            s = c.execute("SELECT data FROM history WHERE profile_id=? ORDER BY updated DESC LIMIT 200", (pid,)).fetchall()
        return devam_listesi([json.loads(x["data"]) for x in s], sor)

    @r.post("/api/atla")
    def atla(body: AtlaIn, acc: int = Depends(current_account)):
        sonraki = None
        if re.fullmatch(r"tt\d+", body.meta_id or "") and body.sezon and body.bolum:
            l = bolumler({"meta_id": body.meta_id, "kind": "series"}, sor)
            i = next((i for i, x in enumerate(l) if (x["s"], x["b"]) == (body.sezon, body.bolum)), None)
            if i is not None:
                sonraki = i + 1 < len(l) and l[i + 1]["yayinda"]
        return {"list": atla_listesi(body, sor), "sonraki": sonraki}

    return r
