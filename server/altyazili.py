"""Hak sahiplerinin Türkçe kanallarında Türkçe altyazıyla tam yayınlanan Çin dizileri.

Diziler biter bitmez değişmediği için bölümler altyazili.json'da hazır durur (Aralık 2026'da
kanalların oynatma listelerinden çıkarıldı); sunucu kanalları taramaz. Yeni dizi bir satırdır:
  {"kimlik": IMDb, "ad", "ozgun", "yil", "kanal", "v": [[sezon, bölüm, video, saniye]…]}
IMDb kimliği yazılmamışsa Cinemeta'dan bulunur (`kimlik_bul`); bulunana kadar dizi görünmez.
Türkçe seslendirme olmadıkları için "Türkçe dublaj" satırlarına girmezler.
"""

from __future__ import annotations

import difflib
import json
import re
from pathlib import Path
from typing import Callable
from urllib.parse import quote

DIZILER: list[dict] = json.loads(Path(__file__).with_name("altyazili.json").read_text("utf-8"))
ULKELER = ("china", "taiwan", "hong kong")


def videolar(d: dict) -> list[dict]:
    """Sitenin resmî video biçimi. Numaralar katalogdakiyle aynı olduğundan `kart` baştan bellidir."""
    cok = len({v[0] for v in d["v"]}) > 1 or d["v"][0][0] > 1
    return [{"id": vid, "ad": f"{b}. bölüm", "kanal": d["kanal"], "sure": sure, "sezon": s if cok else None, "bolum": b, "uzun": False, "kart": [s, b],
             "altyazili": True} for s, b, vid, sure in d["v"]]


def kimlik_bul(d: dict, sor: Callable[[str], dict], sade: Callable[[str], str]) -> dict:
    """{id, yil} ya da {}. "Youth", "Babel" gibi adlar çok: ad tutmalı, yapım Çin'den olmalı;
    yıl, bilinmiyorsa bölüm sayısı da tutmalı. Birden çok uyan varsa seçilmez."""
    ad, yil, son = sade(d["ozgun"]), d.get("yil") or 0, max(b for s, b, *_ in d["v"])
    uyan = []
    for m in (sor(f"catalog/series/top/search={quote(d['ozgun'], safe='')}").get("metas") or [])[:12]:
        y = int((re.findall(r"\d{4}", str(m.get("releaseInfo") or "")) or [0])[0])
        kimlik = str(m.get("id") or "")
        if not re.fullmatch(r"tt\d+", kimlik) or difflib.SequenceMatcher(None, sade(m.get("name") or ""), ad).ratio() < 0.92 or (yil and abs(y - yil) > 1):
            continue
        meta = sor(f"meta/series/{kimlik}").get("meta") or {}
        ulke = str(meta.get("country") or "").lower()
        bolum = max((v.get("episode") or v.get("number") or 0 for v in meta.get("videos") or [] if v.get("season")), default=0)
        if any(u in ulke for u in ULKELER) and (yil or son - 2 <= bolum <= son + 12):
            uyan.append({"id": kimlik, "yil": y})
    return uyan[0] if len(uyan) == 1 else {}
