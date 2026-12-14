"""Resmî kanallardaki Türkçe bölümlerin katalogdaki sezon ve bölümünü bulur.

Kanalların çoğu bölüm numarası yazmaz, yalnız Türkçe adını yazar ("Koca Şişman Uzaylı Düğünü").
Önce TMDB'nin Türkçe ve İngilizce bölüm adlarıyla tutturulur; farklı çevrilmiş adları
("Turist Kapanı" / "Tourist Trap") yapay zekâ eşler. Emin olunmayan boş bırakılır:
yanlış bölümü açmaktansa video "öteki videolar" arasında kalır.
"""

from __future__ import annotations

import difflib
import os
import re
from typing import Callable

import httpx

BENZER = 0.86
AI_EN_COK = 150         # bir soruda gönderilen video
SIRADAN = re.compile(r"^((bolum|episode|bolum no) ?\d+|\d+ ?(bolum|episode)?)$")

SISTEM = """Sana bir dizinin katalogdaki bölümleri ve resmî Türkçe YouTube kanalındaki dublajlı videoların başlıkları verilecek.
Her videonun hangi bölüm olduğunu bul. Türkçe başlık çoğu zaman bölümün özgün adının çevirisidir, bazen serbest çeviridir.
Yalnız başlığın anlamı o bölümün adına ya da özetine açıkça karşılık geliyorsa eşle. Emin değilsen ya da iki bölüme de uyabiliyorsa bolum alanına null yaz.
Sıraya ya da numara yakınlığına bakarak tahmin yürütme. Videonun yanında kanalın yazdığı numara varsa, kanalın sırası katalogdan farklı olabilir: yalnız ipucudur.
Kısa kesit, tanıtım, derleme ve başka bir dizinin videosu da null olur."""

SEMA = {
    "type": "object", "additionalProperties": False, "required": ["eslesmeler"],
    "properties": {"eslesmeler": {"type": "array", "items": {
        "type": "object", "additionalProperties": False, "required": ["video", "bolum"],
        "properties": {"video": {"type": "integer"}, "bolum": {"anyOf": [{"type": "string"}, {"type": "null"}], "description": "Katalogdaki bölüm, örneğin S2E7"}},
    }}},
}


def _tmdb(yol: str, **p) -> dict:
    r = httpx.get(f"https://api.themoviedb.org/3/{yol}", params={"api_key": os.environ["TMDB_API_KEY"], **p}, timeout=15)
    r.raise_for_status()
    return r.json()


def _tmdb_adlari(imdb: str, sezonlar: list[int]) -> dict[tuple[int, int], tuple[str, str]]:
    """(sezon, bölüm) → (Türkçe ad, İngilizce ad)"""
    l = _tmdb(f"find/{imdb}", external_source="imdb_id").get("tv_results") or []
    if not l:
        return {}
    out = {}
    for s in sezonlar:
        try:
            tr, en = (_tmdb(f"tv/{l[0]['id']}/season/{s}", language=d).get("episodes") or [] for d in ("tr-TR", "en-US"))
        except httpx.HTTPStatusError:
            continue        # TMDB'de böyle bir sezon yok
        ing = {e["episode_number"]: e.get("name") or "" for e in en}
        for e in tr:
            out[s, e["episode_number"]] = (e.get("name") or "", ing.get(e["episode_number"], ""))
    return out


def katalog(imdb: str, cinemeta: Callable[[str], dict], sade: Callable[[str], str]) -> list[dict]:
    """Uygulamanın gösterdiği (Cinemeta) numaralarla bölümler: {s, b, tr, en, ozet}"""
    l = [{"s": v["season"], "b": v.get("episode") or v.get("number"), "en": v.get("name") or v.get("title") or "", "tr": "", "ozet": v.get("overview") or ""}
         for v in (cinemeta(f"meta/series/{imdb}").get("meta") or {}).get("videos") or [] if isinstance(v.get("season"), int) and v["season"] > 0]
    l = [e for e in l if isinstance(e["b"], int)]
    if not l:
        return []
    ad = _tmdb_adlari(imdb, sorted({e["s"] for e in l}))
    # iki katalogda bölüm sırası farklı olabilir: Türkçe ad, İngilizce adı aynı olan bölümden alınır
    ing: dict[str, list[str]] = {}
    for tr, en in ad.values():
        ing.setdefault(sade(en), []).append(tr)
    for e in l:
        tr, en = ad.get((e["s"], e["b"]), ("", ""))
        if not (tr and (sade(en) == sade(e["en"]) or difflib.SequenceMatcher(None, sade(en), sade(e["en"])).ratio() > 0.7)):
            x = ing.get(sade(e["en"])) or []
            tr = x[0] if len(x) == 1 else ""
        e["tr"] = "" if SIRADAN.match(sade(tr)) or sade(tr) == sade(e["en"]) else tr
    return l


def adla(videolar: list[dict], bolumler: list[dict], sade: Callable[[str], str]) -> dict[str, tuple[int, int]]:
    """Adı aynı ya da çok benzeyenler, iki yönde de en iyisi ve tek olanlar."""
    puan = []
    for v in videolar:
        a = sade(v["ad"])
        if len(a) < 3 or SIRADAN.match(a):
            continue
        for e in bolumler:
            p = max((difflib.SequenceMatcher(None, a, n).ratio() for n in (sade(e["tr"]), sade(e["en"])) if n and not SIRADAN.match(n)), default=0)
            if p >= BENZER:
                # "Uzaylı 1" ile "Uzaylı 2" ayrı bölümlerdir
                if p < 1 and not any(re.findall(r"\d+", a) == re.findall(r"\d+", n) for n in (sade(e["tr"]), sade(e["en"])) if n):
                    continue
                puan.append((p, v["id"], (e["s"], e["b"])))
    out: dict[str, tuple[int, int]] = {}
    for p, vid, k in sorted(puan, reverse=True):
        if vid in out or k in out.values():
            continue
        if sum(1 for q, w, j in puan if q >= p - 0.02 and (w == vid) != (j == k)):
            continue        # aynı derecede benzeyen başkası var
        out[vid] = k
    return out


def ai_ile(dizi: str, videolar: list[dict], bolumler: list[dict], sor: Callable[[str, str, dict], dict]) -> dict[str, tuple[int, int]]:
    out: dict[str, tuple[int, int]] = {}
    for i in range(0, len(videolar), AI_EN_COK):
        parca = videolar[i:i + AI_EN_COK]
        bos = [e for e in bolumler if (e["s"], e["b"]) not in out.values()]
        ozetli = len(bos) <= 250
        metin = [f"Dizi: {dizi}", "", "Katalogdaki bölümler:"]
        metin += [f"S{e['s']}E{e['b']}: {e['en']}" + (f" / {e['tr']}" if e["tr"] else "") + (f" — {e['ozet'][:140]}" if ozetli and e["ozet"] else "") for e in bos]
        metin += ["", "Videolar:"]
        metin += [f"{n}: {v['ad']}" + (f" (kanalın numarası: {'S%d ' % v['sezon'] if v['sezon'] else ''}{v['bolum']})" if v["bolum"] else "") + f", {v['sure'] // 60} dk"
                  for n, v in enumerate(parca)]
        var = {f"S{e['s']}E{e['b']}": (e["s"], e["b"]) for e in bos}
        secim: dict[tuple[int, int], list[str]] = {}
        for x in sor(SISTEM, "\n".join(metin), SEMA).get("eslesmeler") or []:
            k = var.get(x.get("bolum") or "")
            if k and 0 <= x.get("video", -1) < len(parca):
                secim.setdefault(k, []).append(parca[x["video"]]["id"])
        # iki video aynı bölüme verildiyse hangisinin doğru olduğu belli değil
        out.update({v[0]: k for k, v in secim.items() if len(v) == 1})
    return out
