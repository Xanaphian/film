"""Watch Naphian: yeni bölüm takvimi.

  POST /api/takvim  {items: [{id, kind}]}
      → {id: {durum, toplam, cikan, sonraki: {sezon, bolum, zaman, saatli}, ilk_yayin, yeni: {sezon, bolum, durum}}}
        durum: "devam" | "bitti" | "yakinda". Bilinmeyen yapım yanıtta bulunmaz.
  GET  /api/profiles/{pid}/yeni           → izlemeye hazır, daha izlenmemiş yeni bölümler
  POST /api/profiles/{pid}/yeni/goruldu   → bildirimi gösterildi

Tarihler dizide Cinemeta'dan, animede AniList'ten gelir (Kitsu kimliği üzerinden eşlenir,
AniList'te yoksa Kitsu eklentisi). Tarih hiçbir zaman tahmin edilmez: kaynak vermiyorsa yazılmaz.

Takip edilen (son aylarda izlenen ya da "Sonra izle"deki) dizilerin sıradaki bölümü çıkınca
kopyası aranır; TorBox'ta hazır değilse oraya indirtilir, hazır olunca takip edene bildirilir.
TorBox hesabı ortak olduğu için günde en çok GUNLUK_EKLE kopya indirtilir.
"""

from __future__ import annotations

import json
import logging
import re
import threading
import time
import urllib.parse
from concurrent.futures import ThreadPoolExecutor, wait
from datetime import datetime, timezone
from typing import Callable

import httpx
from fastapi import APIRouter, Depends
from pydantic import BaseModel, Field

log = logging.getLogger("naphian.takvim")

OMUR = 3 * 3600          # takvim bilgisi bu kadar saklanır
TAKIP = 120 * 86400      # bu süre içinde izlenen dizi takip ediliyor sayılır
ARAMA_SONU = 10 * 86400  # kopyası bunca gün bulunamayan bölüm bırakılır
TAKILDI = 3 * 3600       # TorBox'ta bunca sürede inmeyen kopyanın yerine başkası denenir
GUNLUK_EKLE = 20
EN_BUYUK = 12_000_000_000  # tek bölüm bundan büyük olmaz; büyükse sezon paketidir
AYLAR = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"]

SEMA = (
    """CREATE TABLE IF NOT EXISTS yeni_bolum (
  title_id TEXT NOT NULL, sezon INTEGER NOT NULL, bolum INTEGER NOT NULL,
  zaman INTEGER NOT NULL,
  durum TEXT NOT NULL DEFAULT 'bekliyor',  -- bekliyor | iniyor | hazir | yok
  data TEXT NOT NULL,                      -- {ad, kind, poster}
  tb_id INTEGER, denenen TEXT NOT NULL DEFAULT '[]',
  eklendi INTEGER NOT NULL DEFAULT 0, sonra INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (title_id, sezon, bolum))""",
    """CREATE TABLE IF NOT EXISTS yeni_bildirim (
  profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
  title_id TEXT NOT NULL, sezon INTEGER NOT NULL, bolum INTEGER NOT NULL,
  created INTEGER NOT NULL, goruldu INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (profile_id, title_id, sezon, bolum))""",
)


def _ts(s) -> int | None:
    try:
        return int(datetime.fromisoformat(str(s).replace("Z", "+00:00")).timestamp())
    except (ValueError, TypeError):
        return None


# ---------------------------------------------------------------- kaynaklar


def videolardan(m: dict, simdi: int, anime: bool = False) -> dict | None:
    """Stremio detayından (Cinemeta, Kitsu eklentisi) takvim bilgisi."""
    cikan, gelecek = 0, []
    for v in m.get("videos") or []:
        s, b = v.get("season") if v.get("season") is not None else 1, v.get("episode") or v.get("number")
        if not isinstance(s, int) or not isinstance(b, int) or s < 1:
            continue
        z = _ts(v.get("released") or v.get("firstAired"))
        if z is None or z <= simdi:
            cikan += 1
        else:
            gelecek.append((z, s, b))
    if not cikan and not gelecek:
        return None
    durum = str(m.get("status") or "").lower()
    bitti = durum in ("ended", "finished", "canceled", "cancelled") and not gelecek
    r = {"durum": "bitti" if bitti else "yakinda" if not cikan else "devam", "cikan": cikan, "toplam": None if not anime else cikan + len(gelecek),
         "sonraki": None, "ilk_yayin": None}
    if gelecek:
        z, s, b = min(gelecek)
        # tam gece yarısı: kaynak yalnız günü biliyor
        r["sonraki"] = {"sezon": s, "bolum": b, "zaman": z, "saatli": z % 86400 != 0}
    return r


def anilistten(m: dict) -> dict:
    n, t = m.get("nextAiringEpisode"), m.get("episodes")
    st = m.get("status")
    durum = {"FINISHED": "bitti", "CANCELLED": "bitti", "NOT_YET_RELEASED": "yakinda"}.get(st, "devam")
    cikan = t if durum == "bitti" else 0 if durum == "yakinda" else (n["episode"] - 1 if n else None)
    r = {"durum": durum, "cikan": cikan, "toplam": t, "sonraki": None, "ilk_yayin": None}
    if n and n.get("airingAt"):
        r["sonraki"] = {"sezon": 1, "bolum": n["episode"], "zaman": n["airingAt"], "saatli": True}
    elif durum == "yakinda" and (d := m.get("startDate") or {}).get("year"):
        ay = AYLAR[d["month"] - 1] if d.get("month") else ""
        r["ilk_yayin"] = " ".join(str(x) for x in (d.get("day") if ay else None, ay, d["year"]) if x)
    return r


def _json(r: httpx.Response) -> dict:
    r.raise_for_status()
    return r.json()


_http = httpx.Client(timeout=20, follow_redirects=True, headers={"User-Agent": "Mozilla/5.0"})


def _kitsudan_anilist(kimlikler: list[str]) -> dict[str, tuple[str, int]]:
    """Kitsu kimliği → ("id"|"idMal", numara)"""
    v = _json(_http.get("https://kitsu.io/api/edge/anime", headers={"Accept": "application/vnd.api+json"}, params={
        "filter[id]": ",".join(kimlikler), "include": "mappings", "page[limit]": "20",
        "fields[anime]": "mappings", "fields[mappings]": "externalSite,externalId"}))
    es = {x["id"]: x["attributes"] for x in v.get("included") or [] if x.get("type") == "mappings"}
    cikti = {}
    for a in v.get("data") or []:
        l = [es.get(x["id"]) or {} for x in ((a.get("relationships") or {}).get("mappings") or {}).get("data") or []]
        for site, alan in (("anilist/anime", "id"), ("myanimelist/anime", "idMal")):
            n = next((x["externalId"] for x in l if x.get("externalSite") == site and str(x.get("externalId")).isdigit()), None)
            if n:
                cikti[a["id"]] = (alan, int(n))
                break
    return cikti


def _anilist(alan: str, numaralar: list[int]) -> dict[int, dict]:
    q = ("query($l:[Int]){Page(perPage:50){media(%s_in:$l,type:ANIME){id idMal status episodes startDate{year month day} "
         "nextAiringEpisode{airingAt episode}}}}" % alan)
    v = _json(_http.post("https://graphql.anilist.co", json={"query": q, "variables": {"l": numaralar}}))
    return {m[alan]: m for m in v["data"]["Page"]["media"]}


# -------------------------------------------------------------- kopya seçimi


def bolume_uyar(k: dict, sezon: int, bolum: int, anime: bool) -> bool:
    """Kopya gerçekten bu bölüm mü? Aramada dönen eski sezon paketi "yeni bölüm hazır" dedirtmesin."""
    for ad in (k.get("filename"), k.get("title")):
        if not ad:
            continue
        if x := re.search(r"s(\d{1,2})[ ._-]*e(\d{1,4})(?:[ ._-]*(?:-|e)[ ._-]*(\d{1,4}))?(?!\d)", ad, re.I):
            s, a, b = int(x[1]), int(x[2]), int(x[3] or x[2])
            # animede sezon numarası kaynaktan kaynağa değişir, bölüm numarası tutmalı
            return (anime or s == sezon) and a <= bolum <= max(a, b)
        if anime:
            sade = re.sub(r"\[[^\]]*\]|\([^)]*\)|\b\d{3,4}p\b|\b(?:19|20)\d\d\b|[xh][ .]?26[45]|\b10.?bit\b|\.\w{3}$", " ", ad, flags=re.I)
            sade = re.sub(r"\b(?:s|season|part|cour)\s*\d+|\b\d+(?:st|nd|rd|th)\b", " ", sade, flags=re.I)
            l = re.findall(r"(?:^|[^\w.])(?:ep?\.?\s*)?(\d{1,4})(?:v\d)?(?=$|[^\w])", sade, re.I)
            if l:
                return int(l[-1]) == bolum
    return False


def kopya_sec(l: list[dict], sezon: int, bolum: int, anime: bool, denenen: list[str]) -> dict | None:
    """Önce hemen açılan; yoksa indirtilecek en iyi kopya: 1080p, makul boyutta, kaynağı bol."""
    def uygun(k):
        t = k.get("tags") or []
        return "CAM" not in t and k.get("audio_tr") is not False and bolume_uyar(k, sezon, bolum, anime)

    l = [k for k in l if uygun(k)]
    if h := next((k for k in l if k.get("cached")), None):
        return h
    def puan(k):
        t = k.get("tags") or []
        coz = 3 if "1080p" in t else 2 if "720p" in t else 1 if "4K" in t else 0
        return (coz - ("AV1" in t), min(k.get("seeders") or 0, 500))

    l = [k for k in l if (k.get("seeders") or 0) >= 3 and 0 < (k.get("size") or 1) < EN_BUYUK and k["hash"] not in denenen]
    return max(l, key=puan, default=None)


# -------------------------------------------------------------------- takvim


class Takvim:
    def __init__(self, db: Callable, sor: Callable):
        self.db, self.sor = db, sor
        self.kilit = threading.Lock()
        self.bilinen: dict[str, tuple[float, dict | None]] = {}
        self.eslesen: dict[str, tuple[str, int]] = {}
        self.imdb: dict[str, str] = {}
        self.havuz = ThreadPoolExecutor(6, thread_name_prefix="takvim")
        self.suren: dict[str, object] = {}
        with db() as c:
            for s in SEMA:
                c.execute(s)

    def _yaz(self, k: str, b: dict | None, sure: float = OMUR) -> None:
        bitis = time.time() + sure
        # sıradaki bölüm bu arada çıkıyorsa bilgi o anda eskir
        if b and b["sonraki"]:
            bitis = min(bitis, max(b["sonraki"]["zaman"] + 60, time.time() + 600))
        with self.kilit:
            if len(self.bilinen) > 20000:
                self.bilinen.clear()
            self.bilinen[k] = (bitis, b)

    def _dizi(self, k: str) -> None:
        try:
            tt = k
            if k.startswith("tmdb:"):
                tt = self.imdb.get(k) or self.sor("tmdb/imdb_of", {"id": int(k.rsplit(":", 1)[1]), "tv": True}) or ""
                self.imdb[k] = tt
            b = None
            if re.fullmatch(r"tt\d+", tt):
                b = videolardan(_json(_http.get(f"https://v3-cinemeta.strem.io/meta/series/{tt}.json")).get("meta") or {}, int(time.time()))
            self._yaz(k, b)
        except Exception as e:  # noqa: BLE001
            log.info("%s: %s", k, type(e).__name__)
            self._yaz(k, None, 600)

    def _animeler(self, l: list[str]) -> None:
        """l: en çok 20 Kitsu kimliği ("kitsu:123")"""
        try:
            eksik = [k.split(":")[1] for k in l if k not in self.eslesen]
            if eksik:
                self.eslesen.update({f"kitsu:{k}": v for k, v in _kitsudan_anilist(eksik).items()})
            bulunan = {}
            for alan in ("id", "idMal"):
                n = {self.eslesen[k][1]: k for k in l if self.eslesen.get(k, ("",))[0] == alan}
                if n:
                    bulunan.update({n[i]: anilistten(m) for i, m in _anilist(alan, list(n)).items() if i in n})
        except Exception as e:  # noqa: BLE001
            log.info("anime takvimi: %s", type(e).__name__)
            bulunan = {}
        for k in l:
            b = bulunan.get(k)
            try:
                if b is None:
                    b = videolardan(_json(_http.get(f"https://anime-kitsu.strem.fun/meta/anime/{k}.json")).get("meta") or {}, int(time.time()), True)
                self._yaz(k, b)
            except Exception as e:  # noqa: BLE001
                log.info("%s: %s", k, type(e).__name__)
                self._yaz(k, None, 600)

    def bak(self, kimlikler: list[str], sure: float) -> dict[str, dict]:
        """Bilinenler hemen döner; eksikler en çok `sure` saniye beklenir, yetişmeyen arkada tamamlanır."""
        simdi = time.time()
        with self.kilit:
            taze = {k for k in kimlikler if self.bilinen.get(k, (0,))[0] > simdi}
            self.suren = {k: f for k, f in self.suren.items() if not f.done()}
            yeni = [k for k in dict.fromkeys(kimlikler) if k not in taze and k not in self.suren]
            anime = [k for k in yeni if re.fullmatch(r"kitsu:\d+", k)]
            for i in range(0, len(anime), 20):
                f = self.havuz.submit(self._animeler, anime[i:i + 20])
                self.suren.update({k: f for k in anime[i:i + 20]})
            for k in yeni:
                if re.fullmatch(r"tt\d+|tmdb:[\w:]*\d+", k):
                    self.suren[k] = self.havuz.submit(self._dizi, k)
            isler = {self.suren[k] for k in kimlikler if k in self.suren}
        if isler:
            wait(isler, timeout=sure)
        with self.kilit:
            return {k: v[1] for k in kimlikler if (v := self.bilinen.get(k)) and v[1]}

    # ------------------------------------------------------ yeni bölüm hazırlığı

    def takipciler(self) -> dict[str, dict]:
        """yapım kimliği → {ad, kind, poster, kim: {profil}}"""
        simdi, l = int(time.time()), {}

        def ekle(pid, kimlik, ad, kind, poster):
            if kind in ("series", "anime") and re.fullmatch(r"kitsu:\d+|tt\d+|tmdb:[\w:]*\d+", kimlik or ""):
                x = l.setdefault(kimlik, {"ad": ad or "", "kind": kind, "poster": poster, "kim": set()})
                x["kim"].add(pid)

        with self.db() as c:
            gecmis = c.execute("SELECT profile_id, data FROM history WHERE updated > ?", (simdi - TAKIP,)).fetchall()
            liste = c.execute("SELECT profile_id, title_id, data FROM marks WHERE list='later'").fetchall()
        for r in gecmis:
            e = json.loads(r["data"])
            ekle(r["profile_id"], str(e.get("meta_id") or ""), e.get("title"), e.get("kind"), e.get("poster"))
        for r in liste:
            e = json.loads(r["data"])
            ekle(r["profile_id"], r["title_id"], e.get("name"), e.get("kind"), e.get("poster"))
        return l

    def _hedef(self, r, d: dict) -> dict:
        k, s, b = r["title_id"], r["sezon"], r["bolum"]
        h = {"title": d["ad"], "imdb": None, "season": s, "episode": b, "kitsu": None, "turkish": False, "ses_dili": None}
        if k.startswith("kitsu:"):
            h["kitsu"] = [k.split(":")[1], b]
            h["season"] = None
            h["episode"] = None
            try:
                m = self.sor("katalog/meta", {"preview": {"id": k, "kind": "Anime", "stype": "anime", "name": d["ad"], "poster": None, "year": None,
                                                          "background": None, "rating": None, "description": None, "genres": []}})
                if x := next((x["target"] for x in m.get("episodes") or [] if x["episode"] == b and x["season"] > 0), None):
                    return x
            except Exception as e:  # noqa: BLE001
                log.info("%s hedefi: %s", k, type(e).__name__)
        else:
            h["imdb"] = self.imdb.get(k) if k.startswith("tmdb:") else k
        return h

    def _guncelle(self, r, **alan) -> None:
        with self.db() as c:
            c.execute(f"UPDATE yeni_bolum SET {', '.join(a + '=?' for a in alan)} WHERE title_id=? AND sezon=? AND bolum=?",
                      (*alan.values(), r["title_id"], r["sezon"], r["bolum"]))

    def _hazir(self, r, takip: dict[str, dict]) -> None:
        simdi = int(time.time())
        self._guncelle(r, durum="hazir", eklendi=simdi)
        with self.db() as c:
            for pid in (takip.get(r["title_id"]) or {}).get("kim", ()):
                c.execute("INSERT OR IGNORE INTO yeni_bildirim (profile_id, title_id, sezon, bolum, created) VALUES (?,?,?,?,?)",
                          (pid, r["title_id"], r["sezon"], r["bolum"], simdi))
        log.info("yeni bölüm hazır: %s S%sB%s", r["title_id"], r["sezon"], r["bolum"])

    def _hazirla(self, r, takip: dict[str, dict]) -> None:
        simdi = int(time.time())
        denenen = json.loads(r["denenen"])
        if r["durum"] == "iniyor":
            try:
                t = self.sor("torbox/torrent", {"id": r["tb_id"]})
                if t.get("download_present"):
                    return self._hazir(r, takip)
            except Exception as e:  # noqa: BLE001
                log.info("kopya durumu: %s", type(e).__name__)
            if simdi - r["eklendi"] < TAKILDI:
                return None
        yas = simdi - r["zaman"]
        if yas > ARAMA_SONU or len(denenen) >= 4:
            return self._guncelle(r, durum="yok")
        sonra = simdi + (600 if yas < 6 * 3600 else 1800 if yas < 2 * 86400 else 3 * 3600)
        self._guncelle(r, durum="bekliyor", sonra=sonra)
        d = json.loads(r["data"])
        l = self.sor("kaynak/bul", {"target": self._hedef(r, d)})[0]
        k = kopya_sec(l, r["sezon"], r["bolum"], r["title_id"].startswith("kitsu:"), denenen)
        if not k:
            return None
        if k.get("cached"):
            return self._hazir(r, takip)
        with self.db() as c:
            n = c.execute("SELECT COUNT(*) FROM yeni_bolum WHERE tb_id IS NOT NULL AND eklendi > ?", (simdi - 86400,)).fetchone()[0]
        if n >= GUNLUK_EKLE:
            return None
        m = f"magnet:?xt=urn:btih:{k['hash']}&dn={urllib.parse.quote(k['title'])}"
        tb = self.sor("torbox/add_magnet", {"magnet": m, "hash": k["hash"], "on": True})
        return self._guncelle(r, durum="iniyor", tb_id=tb, denenen=json.dumps([*denenen, k["hash"]]), eklendi=simdi, sonra=simdi + 60)

    def tur(self) -> None:
        """Takip edilenlerin sıradaki bölümünü not eder, günü gelenleri hazırlar."""
        takip = self.takipciler()
        simdi = int(time.time())
        bilgi = {}
        l = list(takip)
        for i in range(0, len(l), 60):
            bilgi.update(self.bak(l[i:i + 60], 60))
        with self.db() as c:
            for k, b in bilgi.items():
                s = b["sonraki"]
                if not s or s["zaman"] > simdi + 30 * 86400:
                    continue
                d = json.dumps({a: takip[k][a] for a in ("ad", "kind", "poster")})
                # bölüm ertelendiyse tarihi düzelir
                c.execute("INSERT INTO yeni_bolum (title_id, sezon, bolum, zaman, data) VALUES (?,?,?,?,?) "
                          "ON CONFLICT DO UPDATE SET zaman=excluded.zaman, data=excluded.data WHERE durum='bekliyor'",
                          (k, s["sezon"], s["bolum"], s["zaman"], d))
            isler = c.execute("SELECT * FROM yeni_bolum WHERE durum IN ('bekliyor','iniyor') AND zaman <= ? AND sonra <= ? ORDER BY zaman DESC LIMIT 20",
                              (simdi, simdi)).fetchall()
            c.execute("DELETE FROM yeni_bolum WHERE zaman < ?", (simdi - 60 * 86400,))
        for r in isler:
            if r["title_id"] not in takip:
                self._guncelle(r, durum="yok")
                continue
            try:
                self._hazirla(r, takip)
            except Exception as e:  # noqa: BLE001
                log.warning("yeni bölüm %s: %s", r["title_id"], str(e)[:150])

    def dongu(self) -> None:
        time.sleep(60)
        while True:
            try:
                self.tur()
            except Exception as e:  # noqa: BLE001
                log.warning("takvim turu: %s", str(e)[:200])
            time.sleep(300)

    def yeniler(self, kimlikler) -> dict[str, dict]:
        """Son günlerde çıkan bölümün durumu (kartta "12. bölüm hazır")"""
        with self.db() as c:
            l = c.execute("SELECT title_id, sezon, bolum, durum FROM yeni_bolum WHERE zaman BETWEEN ? AND ? AND durum != 'yok' ORDER BY zaman",
                          (int(time.time()) - 4 * 86400, int(time.time()))).fetchall()
        k = set(kimlikler)
        return {r["title_id"]: {"sezon": r["sezon"], "bolum": r["bolum"], "durum": r["durum"]} for r in l if r["title_id"] in k}


class Yapim(BaseModel):
    id: str = Field(max_length=64)


class TakvimIn(BaseModel):
    items: list[Yapim] = Field(max_length=100)


def make_router(current_account: Callable, own_profile: Callable, db: Callable, sor: Callable) -> APIRouter:
    r = APIRouter()
    t = Takvim(db, sor)
    threading.Thread(target=t.dongu, daemon=True, name="takvim").start()

    @r.post("/api/takvim")
    def takvim(body: TakvimIn, acc: int = Depends(current_account)):
        l = [x.id for x in body.items]
        cikan = t.yeniler(l)
        return {k: {**b, "yeni": cikan.get(k)} for k, b in t.bak(l, 12).items()}

    @r.get("/api/profiles/{pid}/yeni")
    def yeni(pid: int, acc: int = Depends(current_account)):
        own_profile(acc, pid)
        with db() as c:
            l = c.execute("SELECT b.*, y.data FROM yeni_bildirim b JOIN yeni_bolum y USING (title_id, sezon, bolum) "
                          "WHERE b.profile_id=? AND b.created > ? ORDER BY b.created DESC LIMIT 30", (pid, int(time.time()) - 14 * 86400)).fetchall()
            izlenen = set()
            for x in c.execute("SELECT data FROM history WHERE profile_id=? ORDER BY updated DESC LIMIT 300", (pid,)):
                e = json.loads(x["data"])
                izlenen.add((e.get("meta_id"), e.get("season"), e.get("episode")))
                if e.get("kitsu"):
                    izlenen.add((e.get("meta_id"), 1, e["kitsu"][1]))
        return [{"id": x["title_id"], "sezon": x["sezon"], "bolum": x["bolum"], "goruldu": bool(x["goruldu"]), **json.loads(x["data"])}
                for x in l if (x["title_id"], x["sezon"], x["bolum"]) not in izlenen]

    @r.post("/api/profiles/{pid}/yeni/goruldu")
    def goruldu(pid: int, acc: int = Depends(current_account)):
        own_profile(acc, pid)
        with db() as c:
            c.execute("UPDATE yeni_bildirim SET goruldu=1 WHERE profile_id=?", (pid,))
        return {"ok": True}

    return r
