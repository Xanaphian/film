"""Watch Naphian hesap / profil / sosyal sunucusu.

Tek dosyalık FastAPI uygulaması, SQLite ile çalışır. Gizli değerler
(Claude API anahtarı, giriş şifresi) yalnızca ortam değişkenlerinden okunur,
repoda ve uygulama exe'sinde bulunmaz.

Ortam değişkenleri:
  ANTHROPIC_API_KEY   Claude API anahtarı (zorunlu, AI özellikleri için)
  ACCESS_PASSWORD     Uygulamaya kayıt olmak için gereken ortak giriş şifresi
  DATA_DIR            Veritabanı ve avatarların klasörü (varsayılan ./data)
  MODEL_SMART         Öneri / İsimsiz Anlatım modeli (varsayılan claude-sonnet-5-5)
  MODEL_FAST          Altyazı çevirisi modeli (varsayılan claude-haiku-5-5)
  MONTHLY_BUDGET_USD  Aylık toplam Claude harcama sınırı (varsayılan 90)
"""

from __future__ import annotations

import hashlib
import hmac
import io
import json
import logging
import os
import re
import secrets
import sqlite3
import threading
import time
from contextlib import contextmanager
from pathlib import Path
from typing import Annotated, Any

import anthropic
from argon2 import PasswordHasher
from argon2.exceptions import VerifyMismatchError
from fastapi import Depends, FastAPI, File, Header, HTTPException, UploadFile
from fastapi.responses import FileResponse
from PIL import Image, ImageOps
from pydantic import BaseModel, Field, StringConstraints

log = logging.getLogger("naphian")
logging.basicConfig(level=logging.INFO)

DATA_DIR = Path(os.environ.get("DATA_DIR", "./data"))
AVATAR_DIR = DATA_DIR / "avatars"
DB_PATH = DATA_DIR / "naphian.db"
ACCESS_PASSWORD = os.environ.get("ACCESS_PASSWORD", "")
MODEL_SMART = os.environ.get("MODEL_SMART", "claude-sonnet-5-5")
MODEL_FAST = os.environ.get("MODEL_FAST", "claude-haiku-5-5")
MONTHLY_BUDGET_USD = float(os.environ.get("MONTHLY_BUDGET_USD", "90"))

# $ / 1M token (giriş, çıkış). Bilinmeyen model için pahalı olan varsayılır.
PRICES = {
    "claude-haiku-5-5": (0.10, 0.50),
    "claude-sonnet-5-5": (2.0, 10.0),
    "claude-opus-5-5": (4.0, 20.0),
}

# Hesap başına günlük sınırlar
LIMITS = {
    "describe": 60,  # İsimsiz Anlatım isteği
    "recs": 6,  # öneri yenileme
    "suggest": 40,  # "Öneri yap" isteği
    "translate": 4000,  # altyazı çevirisi parçası (her biri ~40 satır)
}

MAX_PROFILES = 5
SESSION_DAYS = 180

AVATAR_DIR.mkdir(parents=True, exist_ok=True)
ph = PasswordHasher()
_db_lock = threading.RLock()


# --------------------------------------------------------------------------- DB

SCHEMA = """
CREATE TABLE IF NOT EXISTS accounts (
  id INTEGER PRIMARY KEY,
  username TEXT UNIQUE NOT NULL COLLATE NOCASE,
  pw_hash TEXT NOT NULL,
  created INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions (
  token_hash TEXT PRIMARY KEY,
  account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  created INTEGER NOT NULL,
  expires INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS profiles (
  id INTEGER PRIMARY KEY,
  account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  avatar TEXT,
  color INTEGER NOT NULL DEFAULT 0,
  is_kid INTEGER NOT NULL DEFAULT 0,
  favorites TEXT NOT NULL DEFAULT '{}',
  onboarded INTEGER NOT NULL DEFAULT 0,
  recs TEXT,
  recs_at INTEGER NOT NULL DEFAULT 0,
  created INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS history (
  profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
  key TEXT NOT NULL,
  data TEXT NOT NULL,
  updated INTEGER NOT NULL,
  PRIMARY KEY (profile_id, key)
);
CREATE TABLE IF NOT EXISTS marks (
  profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
  list TEXT NOT NULL,           -- 'like' | 'later'
  title_id TEXT NOT NULL,
  data TEXT NOT NULL,           -- {name, poster, kind, year}
  created INTEGER NOT NULL,
  PRIMARY KEY (profile_id, list, title_id)
);
CREATE TABLE IF NOT EXISTS comments (
  id INTEGER PRIMARY KEY,
  title_id TEXT NOT NULL,
  profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
  text TEXT NOT NULL,
  created INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS comments_title ON comments(title_id, id);
CREATE TABLE IF NOT EXISTS chat (
  id INTEGER PRIMARY KEY,
  room TEXT NOT NULL DEFAULT 'genel',
  profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
  text TEXT NOT NULL,
  created INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS chat_room ON chat(room, id);
CREATE TABLE IF NOT EXISTS usage (
  account_id INTEGER NOT NULL,
  day TEXT NOT NULL,
  kind TEXT NOT NULL,
  count INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (account_id, day, kind)
);
CREATE TABLE IF NOT EXISTS spend (
  month TEXT PRIMARY KEY,
  usd REAL NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS altyazi_kayma (
  video TEXT NOT NULL,
  sub TEXT NOT NULL,
  account INTEGER NOT NULL,
  delay REAL NOT NULL,
  created INTEGER NOT NULL,
  PRIMARY KEY (video, sub, account)
);
CREATE TABLE IF NOT EXISTS web_indirme (
  account_id INTEGER NOT NULL,
  tb_id INTEGER NOT NULL,
  created INTEGER NOT NULL,
  PRIMARY KEY (account_id, tb_id)
);
CREATE TABLE IF NOT EXISTS translations (
  hash TEXT PRIMARY KEY,
  data TEXT NOT NULL,
  created INTEGER NOT NULL
);
"""


def _connect() -> sqlite3.Connection:
    con = sqlite3.connect(DB_PATH, check_same_thread=False, timeout=30)
    con.row_factory = sqlite3.Row
    con.execute("PRAGMA foreign_keys=ON")
    con.execute("PRAGMA journal_mode=WAL")
    return con


_con = _connect()
_con.executescript(SCHEMA)


@contextmanager
def db():
    with _db_lock:
        try:
            yield _con
            _con.commit()
        except Exception:
            _con.rollback()
            raise


def now() -> int:
    return int(time.time())


def today() -> str:
    return time.strftime("%Y-%m-%d", time.gmtime())


def month() -> str:
    return time.strftime("%Y-%m", time.gmtime())


# ------------------------------------------------------------------------- Auth


def _hash_token(tok: str) -> str:
    return hashlib.sha256(tok.encode()).hexdigest()


def new_session(account_id: int) -> str:
    tok = secrets.token_urlsafe(32)
    with db() as c:
        c.execute("DELETE FROM sessions WHERE expires<?", (now(),))
        c.execute(
            "INSERT INTO sessions VALUES (?,?,?,?)",
            (_hash_token(tok), account_id, now(), now() + SESSION_DAYS * 86400),
        )
    return tok


def current_account(authorization: str = Header(default="")) -> int:
    if not authorization.lower().startswith("bearer "):
        raise HTTPException(401, "Giriş yapmalısın")
    tok = authorization[7:].strip()
    with db() as c:
        row = c.execute(
            "SELECT account_id, expires FROM sessions WHERE token_hash=?", (_hash_token(tok),)
        ).fetchone()
    if not row or row["expires"] < now():
        raise HTTPException(401, "Oturum süresi doldu, tekrar giriş yap")
    return row["account_id"]


def own_profile(account_id: int, profile_id: int) -> sqlite3.Row:
    with db() as c:
        row = c.execute(
            "SELECT * FROM profiles WHERE id=? AND account_id=?", (profile_id, account_id)
        ).fetchone()
    if not row:
        raise HTTPException(404, "Profil bulunamadı")
    return row


def check_access(pw: str) -> None:
    if not ACCESS_PASSWORD:
        raise HTTPException(503, "Sunucuda giriş şifresi ayarlanmamış")
    if not hmac.compare_digest(pw.encode(), ACCESS_PASSWORD.encode()):
        raise HTTPException(403, "Giriş şifresi yanlış")


def take_quota(account_id: int, kind: str, n: int = 1) -> None:
    with db() as c:
        row = c.execute(
            "SELECT count FROM usage WHERE account_id=? AND day=? AND kind=?",
            (account_id, today(), kind),
        ).fetchone()
        used = row["count"] if row else 0
        if used + n > LIMITS[kind]:
            raise HTTPException(429, "Bugünlük yapay zekâ sınırına ulaştın, yarın tekrar dene")
        c.execute(
            "INSERT INTO usage VALUES (?,?,?,?) ON CONFLICT(account_id,day,kind) "
            "DO UPDATE SET count=count+?",
            (account_id, today(), kind, n, n),
        )
        sp = c.execute("SELECT usd FROM spend WHERE month=?", (month(),)).fetchone()
        if sp and sp["usd"] >= MONTHLY_BUDGET_USD:
            raise HTTPException(429, "Bu ayın yapay zekâ bütçesi doldu")


# ------------------------------------------------------------------------ Claude

_client: anthropic.Anthropic | None = None


def claude() -> anthropic.Anthropic:
    global _client
    if not os.environ.get("ANTHROPIC_API_KEY"):
        raise HTTPException(503, "Sunucuda Claude anahtarı ayarlanmamış")
    if _client is None:
        _client = anthropic.Anthropic(timeout=90, max_retries=2)
    return _client


def _record_spend(model: str, usage: Any) -> None:
    # yanıttaki ad tarihli olabilir (claude-haiku-5-5-20261001)
    pin, pout = next((f for ad, f in PRICES.items() if model.startswith(ad)), (4.0, 20.0))
    inp = (getattr(usage, "input_tokens", 0) or 0) + (getattr(usage, "cache_creation_input_tokens", 0) or 0)
    usd = inp * pin / 1e6 + (getattr(usage, "output_tokens", 0) or 0) * pout / 1e6
    with db() as c:
        c.execute(
            "INSERT INTO spend VALUES (?,?) ON CONFLICT(month) DO UPDATE SET usd=usd+?",
            (month(), usd, usd),
        )


def ask_json(model: str, system: str, user: str, schema: dict, max_tokens: int = 4000) -> dict:
    """Claude'a sorup şemaya uyan JSON döndürür."""
    params: dict[str, Any] = dict(
        model=model,
        max_tokens=max_tokens,
        system=system,
        messages=[{"role": "user", "content": user}],
        output_config={"effort": "low", "format": {"type": "json_schema", "schema": schema}},
    )
    try:
        if model == "claude-haiku-5-5":
            resp = claude().messages.create(**params)
        else:
            # Güvenlik sınıflandırıcısı reddederse sunucu tarafında başka modele düşer.
            resp = claude().beta.messages.create(
                **params, betas=["server-side-fallback-2026-07-01"], fallbacks="default"
            )
    except anthropic.RateLimitError:
        raise HTTPException(429, "Yapay zekâ şu an yoğun, biraz sonra tekrar dene")
    except anthropic.APIStatusError as e:
        log.warning("Claude hatası %s: %s", e.status_code, e.message)
        raise HTTPException(502, "Yapay zekâ isteği başarısız oldu")
    except anthropic.APIConnectionError:
        raise HTTPException(502, "Yapay zekâya bağlanılamadı")
    _record_spend(getattr(resp, "model", model) or model, resp.usage)
    if resp.stop_reason == "refusal":
        raise HTTPException(422, "Yapay zekâ bu isteği yanıtlamadı")
    text = next((b.text for b in resp.content if b.type == "text"), "")
    try:
        return json.loads(text)
    except json.JSONDecodeError:
        log.warning("JSON çözülemedi (stop=%s): %s", resp.stop_reason, text[:200])
        raise HTTPException(502, "Yapay zekâ yanıtı okunamadı")


TITLE_SCHEMA = {
    "type": "object",
    "properties": {
        "name": {"type": "string", "description": "Yapımın orijinal adı (ilk yayınlandığı dildeki ad)"},
        "year": {"type": "integer"},
        "kind": {"type": "string", "enum": ["movie", "series", "anime"]},
        "imdb_id": {"type": "string", "description": "Biliniyorsa IMDb kimliği (tt...), bilinmiyorsa boş"},
        "reason": {"type": "string"},
    },
    "required": ["name", "year", "kind", "imdb_id", "reason"],
    "additionalProperties": False,
}


# -------------------------------------------------------------------------- API

app = FastAPI(title="Watch Naphian", docs_url=None, redoc_url=None)


class Creds(BaseModel):
    username: str = Field(min_length=3, max_length=24)
    password: str = Field(min_length=6, max_length=128)


class Register(Creds):
    access_password: str


class AccessCheck(BaseModel):
    access_password: str


USERNAME_RE = re.compile(r"^[A-Za-z0-9_.çğıöşüÇĞİÖŞÜ-]+$")


def profile_out(r: sqlite3.Row) -> dict:
    return {
        "id": r["id"],
        "name": r["name"],
        "avatar": f"/avatars/{r['avatar']}" if r["avatar"] else None,
        "color": r["color"],
        "is_kid": bool(r["is_kid"]),
        "onboarded": bool(r["onboarded"]),
        "favorites": json.loads(r["favorites"] or "{}"),
    }


def profile_public(r: sqlite3.Row | None) -> dict:
    if not r:
        return {"id": 0, "name": "Silinmiş profil", "avatar": None, "color": 0}
    return {
        "id": r["id"],
        "name": r["name"],
        "avatar": f"/avatars/{r['avatar']}" if r["avatar"] else None,
        "color": r["color"],
    }


@app.get("/api/health")
def health():
    return {"ok": True, "ai": bool(os.environ.get("ANTHROPIC_API_KEY")), "version": 1}


@app.post("/api/access")
def access(body: AccessCheck):
    check_access(body.access_password)
    return {"ok": True}


@app.post("/api/register")
def register(body: Register):
    check_access(body.access_password)
    if not USERNAME_RE.match(body.username):
        raise HTTPException(400, "Kullanıcı adında yalnızca harf, rakam, _ . - olabilir")
    pw_hash = ph.hash(body.password)
    try:
        with db() as c:
            cur = c.execute(
                "INSERT INTO accounts (username, pw_hash, created) VALUES (?,?,?)",
                (body.username, pw_hash, now()),
            )
            acc = cur.lastrowid
            c.execute(
                "INSERT INTO profiles (account_id, name, color, created) VALUES (?,?,?,?)",
                (acc, body.username, secrets.randbelow(8), now()),
            )
    except sqlite3.IntegrityError:
        raise HTTPException(409, "Bu kullanıcı adı alınmış")
    return {"token": new_session(acc), "username": body.username}


_login_fail: dict[str, list[float]] = {}


@app.post("/api/login")
def login(body: Creds):
    key = body.username.lower()
    fails = [t for t in _login_fail.get(key, []) if t > time.time() - 600]
    if len(fails) >= 8:
        raise HTTPException(429, "Çok fazla hatalı deneme, 10 dakika sonra tekrar dene")
    with db() as c:
        row = c.execute("SELECT * FROM accounts WHERE username=?", (body.username,)).fetchone()
    ok = False
    if row:
        try:
            ok = ph.verify(row["pw_hash"], body.password)
        except VerifyMismatchError:
            ok = False
    if not ok:
        fails.append(time.time())
        _login_fail[key] = fails
        if len(_login_fail) > 5000:
            for k in [k for k, t in list(_login_fail.items()) if t[-1] < time.time() - 600]:
                _login_fail.pop(k, None)
        raise HTTPException(401, "Kullanıcı adı ya da şifre yanlış")
    _login_fail.pop(key, None)
    if ph.check_needs_rehash(row["pw_hash"]):
        with db() as c:
            c.execute("UPDATE accounts SET pw_hash=? WHERE id=?", (ph.hash(body.password), row["id"]))
    return {"token": new_session(row["id"]), "username": row["username"]}


@app.post("/api/logout")
def logout(authorization: str = Header(default="")):
    if authorization.lower().startswith("bearer "):
        with db() as c:
            c.execute("DELETE FROM sessions WHERE token_hash=?", (_hash_token(authorization[7:].strip()),))
    return {"ok": True}


class ChangePw(BaseModel):
    old_password: str
    new_password: str = Field(min_length=6, max_length=128)


@app.post("/api/password")
def change_password(body: ChangePw, acc: int = Depends(current_account), authorization: str = Header(default="")):
    with db() as c:
        row = c.execute("SELECT pw_hash FROM accounts WHERE id=?", (acc,)).fetchone()
    try:
        ph.verify(row["pw_hash"], body.old_password)
    except VerifyMismatchError:
        raise HTTPException(403, "Eski şifre yanlış")
    with db() as c:
        c.execute("UPDATE accounts SET pw_hash=? WHERE id=?", (ph.hash(body.new_password), acc))
        # şifreyi bilen başka biri varsa onun oturumu da kapansın; bu cihazınki sürer
        c.execute("DELETE FROM sessions WHERE account_id=? AND token_hash<>?", (acc, _hash_token(authorization[7:].strip())))
    return {"ok": True}


@app.get("/api/me")
def me(acc: int = Depends(current_account)):
    with db() as c:
        a = c.execute("SELECT username FROM accounts WHERE id=?", (acc,)).fetchone()
        ps = c.execute("SELECT * FROM profiles WHERE account_id=? ORDER BY id", (acc,)).fetchall()
    return {"username": a["username"], "profiles": [profile_out(p) for p in ps], "max_profiles": MAX_PROFILES}


# ---------------------------------------------------------------------- Profiles


class ProfileIn(BaseModel):
    name: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=20)]
    color: int = 0
    is_kid: bool = False


class ProfilePatch(BaseModel):
    name: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=20)] | None = None
    color: int | None = None
    is_kid: bool | None = None


@app.post("/api/profiles")
def create_profile(body: ProfileIn, acc: int = Depends(current_account)):
    with db() as c:
        n = c.execute("SELECT COUNT(*) FROM profiles WHERE account_id=?", (acc,)).fetchone()[0]
        if n >= MAX_PROFILES:
            raise HTTPException(400, f"Bir hesapta en fazla {MAX_PROFILES} profil olabilir")
        cur = c.execute(
            "INSERT INTO profiles (account_id, name, color, is_kid, created) VALUES (?,?,?,?,?)",
            (acc, body.name, body.color % 8, int(body.is_kid), now()),
        )
        row = c.execute("SELECT * FROM profiles WHERE id=?", (cur.lastrowid,)).fetchone()
    return profile_out(row)


@app.patch("/api/profiles/{pid}")
def patch_profile(pid: int, body: ProfilePatch, acc: int = Depends(current_account)):
    own_profile(acc, pid)
    with db() as c:
        if body.name is not None:
            c.execute("UPDATE profiles SET name=? WHERE id=?", (body.name, pid))
        if body.color is not None:
            c.execute("UPDATE profiles SET color=? WHERE id=?", (body.color % 8, pid))
        if body.is_kid is not None:
            c.execute("UPDATE profiles SET is_kid=? WHERE id=?", (int(body.is_kid), pid))
        row = c.execute("SELECT * FROM profiles WHERE id=?", (pid,)).fetchone()
    return profile_out(row)


@app.delete("/api/profiles/{pid}")
def delete_profile(pid: int, acc: int = Depends(current_account)):
    p = own_profile(acc, pid)
    with db() as c:
        n = c.execute("SELECT COUNT(*) FROM profiles WHERE account_id=?", (acc,)).fetchone()[0]
        if n <= 1:
            raise HTTPException(400, "Son profil silinemez")
        c.execute("DELETE FROM profiles WHERE id=?", (pid,))
    if p["avatar"]:
        (AVATAR_DIR / p["avatar"]).unlink(missing_ok=True)
    return {"ok": True}


@app.post("/api/profiles/{pid}/avatar")
def upload_avatar(pid: int, file: UploadFile = File(...), acc: int = Depends(current_account)):
    p = own_profile(acc, pid)
    raw = file.file.read(8 * 1024 * 1024 + 1)
    if len(raw) > 8 * 1024 * 1024:
        raise HTTPException(413, "Resim 8 MB'tan büyük olamaz")
    try:
        # telefon fotoğrafı yan kaydedilir, dik duruşu EXIF'te yazar
        img = ImageOps.exif_transpose(Image.open(io.BytesIO(raw)))
        if img.has_transparency_data:   # saydam yer siyah çıkmasın
            img = img.convert("RGBA")
            img = Image.alpha_composite(Image.new("RGBA", img.size, "white"), img)
        img = img.convert("RGB")
    except Exception:
        raise HTTPException(400, "Resim okunamadı (PNG, JPG ya da WEBP olmalı)")
    w, h = img.size
    s = min(w, h)
    img = img.crop(((w - s) // 2, (h - s) // 2, (w - s) // 2 + s, (h - s) // 2 + s)).resize((256, 256))
    name = f"{pid}_{secrets.token_hex(6)}.jpg"
    img.save(AVATAR_DIR / name, "JPEG", quality=88)
    with db() as c:
        c.execute("UPDATE profiles SET avatar=? WHERE id=?", (name, pid))
        row = c.execute("SELECT * FROM profiles WHERE id=?", (pid,)).fetchone()
    if p["avatar"]:
        (AVATAR_DIR / p["avatar"]).unlink(missing_ok=True)
    return profile_out(row)


@app.get("/avatars/{name}")
def avatar(name: str):
    if not re.fullmatch(r"[0-9]+_[0-9a-f]+\.jpg", name):
        raise HTTPException(404)
    path = AVATAR_DIR / name
    if not path.exists():
        raise HTTPException(404)
    return FileResponse(path, media_type="image/jpeg", headers={"Cache-Control": "public, max-age=604800"})


class FavItem(BaseModel):
    id: str = Field(max_length=64)
    name: str = Field(max_length=200)
    year: str | None = Field(default=None, max_length=16)
    poster: str | None = Field(default=None, max_length=500)


class Favorites(BaseModel):
    movie: list[FavItem] = Field(default_factory=list, max_length=10)
    series: list[FavItem] = Field(default_factory=list, max_length=10)
    anime: list[FavItem] = Field(default_factory=list, max_length=10)
    skipped: list[str] = Field(default_factory=list, max_length=3)


@app.put("/api/profiles/{pid}/favorites")
def set_favorites(pid: int, body: Favorites, acc: int = Depends(current_account)):
    own_profile(acc, pid)
    with db() as c:
        c.execute(
            "UPDATE profiles SET favorites=?, onboarded=1, recs=NULL, recs_at=0 WHERE id=?",
            (body.model_dump_json(), pid),
        )
        row = c.execute("SELECT * FROM profiles WHERE id=?", (pid,)).fetchone()
    return profile_out(row)


# ----------------------------------------------------------------------- History


# Tüm izleme geçmişi bu anda sıfırlandı (hesaplar arasında karışan kayıtlar yüzünden).
# Daha eski tarihli kayıt yazılmaz: eski masaüstü sürümleri (0.9.6 ve öncesi) bilgisayardaki
# eski geçmişi sunucuya geri yüklemeye çalışır; bunlar sessizce yok sayılır.
GECMIS_SIFIRLAMA = 1797013756


# Cihazın (oturumun) bir yapım için en son yazdığı dakika ve o kaydı en son kimin yazdığı. Açık unutulan
# cihaz kendisi ilerlemeden aynı dakikayı yeniden yazarsa (sekme kapanırken, duraklatılmışken) araya giren
# öteki cihazın daha yeni yeri silinmesin. Bellekte durur; sunucu yeniden başlarsa yalnız o ilk yazma kaçar.
_yazan: dict[tuple, str] = {}
_yazdigi: dict[tuple, float] = {}


def _bayat_kayit(pid: int, key: str, oturum: str, konum) -> bool:
    try:
        konum = float(konum or 0)
    except (TypeError, ValueError):
        return False
    k, o = (pid, key), hashlib.sha256(oturum.encode()).hexdigest()[:16]
    onceki = _yazdigi.get((*k, o))
    if onceki is not None and abs(onceki - konum) < 1 and _yazan.get(k) != o:
        return True
    if len(_yazdigi) > 20000:
        _yazdigi.clear()
        _yazan.clear()
    _yazdigi[(*k, o)], _yazan[k] = konum, o
    return False


class HistoryIn(BaseModel):
    key: str = Field(max_length=200)
    data: dict


@app.get("/api/profiles/{pid}/history")
def get_history(pid: int, acc: int = Depends(current_account)):
    own_profile(acc, pid)
    with db() as c:
        rows = c.execute(
            "SELECT data FROM history WHERE profile_id=? ORDER BY updated DESC LIMIT 200", (pid,)
        ).fetchall()
    return [json.loads(r["data"]) for r in rows]


@app.put("/api/profiles/{pid}/history")
def put_history(pid: int, body: HistoryIn, acc: int = Depends(current_account), authorization: str = Header(default="")):
    own_profile(acc, pid)
    try:
        eski = 0 < int(body.data.get("updated") or 0) < GECMIS_SIFIRLAMA
    except (TypeError, ValueError):
        eski = False
    if eski:
        return {"ok": True}
    data = json.dumps(body.data)
    if len(data) > 8000:
        raise HTTPException(413, "Kayıt çok büyük")
    if _bayat_kayit(pid, body.key, authorization, body.data.get("position")):
        return {"ok": True}
    with db() as c:
        c.execute(
            "INSERT INTO history VALUES (?,?,?,?) ON CONFLICT(profile_id,key) DO UPDATE SET data=?, updated=?",
            (pid, body.key, data, now(), data, now()),
        )
    return {"ok": True}


@app.delete("/api/profiles/{pid}/history/{key:path}")
def del_history(pid: int, key: str, acc: int = Depends(current_account)):
    own_profile(acc, pid)
    with db() as c:
        c.execute("DELETE FROM history WHERE profile_id=? AND key=?", (pid, key))
    return {"ok": True}


# -------------------------------------------------------- Beğeni / sonra izle


class MarkIn(BaseModel):
    name: str = Field(max_length=200)
    kind: str = Field(max_length=16)
    poster: str | None = Field(default=None, max_length=500)
    year: str | None = Field(default=None, max_length=16)


def _list_ok(lst: str) -> str:
    if lst not in ("like", "later"):
        raise HTTPException(404)
    return lst


@app.get("/api/profiles/{pid}/marks/{lst}")
def get_marks(pid: int, lst: str, acc: int = Depends(current_account)):
    own_profile(acc, pid)
    with db() as c:
        rows = c.execute(
            "SELECT title_id, data FROM marks WHERE profile_id=? AND list=? ORDER BY created DESC",
            (pid, _list_ok(lst)),
        ).fetchall()
    return [{"id": r["title_id"], **json.loads(r["data"])} for r in rows]


@app.put("/api/profiles/{pid}/marks/{lst}/{title_id}")
def put_mark(pid: int, lst: str, title_id: str, body: MarkIn, acc: int = Depends(current_account)):
    own_profile(acc, pid)
    with db() as c:
        c.execute(
            "INSERT OR REPLACE INTO marks VALUES (?,?,?,?,?)",
            (pid, _list_ok(lst), title_id[:64], body.model_dump_json(), now()),
        )
    return {"ok": True}


@app.delete("/api/profiles/{pid}/marks/{lst}/{title_id}")
def del_mark(pid: int, lst: str, title_id: str, acc: int = Depends(current_account)):
    own_profile(acc, pid)
    with db() as c:
        c.execute(
            "DELETE FROM marks WHERE profile_id=? AND list=? AND title_id=?", (pid, _list_ok(lst), title_id)
        )
    return {"ok": True}


@app.get("/api/titles/{title_id}/social")
def title_social(title_id: str, profile: int = 0, acc: int = Depends(current_account)):
    """Detay sayfası için: beğeni sayısı, bu profilin işaretleri, yorumlar."""
    with db() as c:
        likes = c.execute(
            "SELECT COUNT(*) FROM marks WHERE list='like' AND title_id=?", (title_id,)
        ).fetchone()[0]
        mine = set()
        if profile:
            own_profile(acc, profile)
            mine = {
                r["list"]
                for r in c.execute(
                    "SELECT list FROM marks WHERE profile_id=? AND title_id=?", (profile, title_id)
                ).fetchall()
            }
    return {"likes": likes, "liked": "like" in mine, "later": "later" in mine, "comments": _comments(title_id)}


# ---------------------------------------------------------------------- Yorumlar


class CommentIn(BaseModel):
    profile_id: int
    text: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=1000)]


def _comments(title_id: str) -> list[dict]:
    with db() as c:
        rows = c.execute(
            "SELECT c.id, c.text, c.created, p.id AS pid, p.name, p.avatar, p.color "
            "FROM comments c LEFT JOIN profiles p ON p.id=c.profile_id WHERE c.title_id=? "
            "ORDER BY c.id DESC LIMIT 200",
            (title_id,),
        ).fetchall()
    return [
        {
            "id": r["id"],
            "text": r["text"],
            "created": r["created"],
            "author": {
                "id": r["pid"] or 0,
                "name": r["name"] or "Silinmiş profil",
                "avatar": f"/avatars/{r['avatar']}" if r["avatar"] else None,
                "color": r["color"] or 0,
            },
        }
        for r in rows
    ]


@app.get("/api/titles/{title_id}/comments")
def get_comments(title_id: str, acc: int = Depends(current_account)):
    return _comments(title_id)


@app.post("/api/titles/{title_id}/comments")
def post_comment(title_id: str, body: CommentIn, acc: int = Depends(current_account)):
    own_profile(acc, body.profile_id)
    with db() as c:
        recent = c.execute(
            "SELECT COUNT(*) FROM comments WHERE profile_id=? AND created>?", (body.profile_id, now() - 60)
        ).fetchone()[0]
        if recent >= 5:
            raise HTTPException(429, "Biraz yavaş, bir dakika bekle")
        c.execute(
            "INSERT INTO comments (title_id, profile_id, text, created) VALUES (?,?,?,?)",
            (title_id[:64], body.profile_id, body.text, now()),
        )
    return _comments(title_id)


@app.delete("/api/comments/{cid}")
def delete_comment(cid: int, acc: int = Depends(current_account)):
    with db() as c:
        row = c.execute(
            "SELECT c.id FROM comments c JOIN profiles p ON p.id=c.profile_id WHERE c.id=? AND p.account_id=?",
            (cid, acc),
        ).fetchone()
        if not row:
            raise HTTPException(404, "Yorum bulunamadı")
        c.execute("DELETE FROM comments WHERE id=?", (cid,))
    return {"ok": True}


# -------------------------------------------------------------------------- Chat


class ChatIn(BaseModel):
    profile_id: int
    text: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=1000)]
    room: str = Field(default="genel", max_length=32)


@app.get("/api/chat")
def get_chat(room: str = "genel", after: int = 0, acc: int = Depends(current_account)):
    with db() as c:
        if after:
            rows = c.execute(
                "SELECT c.*, p.name, p.avatar, p.color, p.id AS pid FROM chat c LEFT JOIN profiles p "
                "ON p.id=c.profile_id WHERE c.room=? AND c.id>? ORDER BY c.id LIMIT 200",
                (room, after),
            ).fetchall()
        else:
            rows = c.execute(
                "SELECT * FROM (SELECT c.*, p.name, p.avatar, p.color, p.id AS pid FROM chat c "
                "LEFT JOIN profiles p ON p.id=c.profile_id WHERE c.room=? ORDER BY c.id DESC LIMIT 100) "
                "ORDER BY id",
                (room,),
            ).fetchall()
    return [
        {
            "id": r["id"],
            "text": r["text"],
            "created": r["created"],
            "author": {
                "id": r["pid"] or 0,
                "name": r["name"] or "Silinmiş profil",
                "avatar": f"/avatars/{r['avatar']}" if r["avatar"] else None,
                "color": r["color"] or 0,
            },
        }
        for r in rows
    ]


@app.post("/api/chat")
def post_chat(body: ChatIn, acc: int = Depends(current_account)):
    own_profile(acc, body.profile_id)
    with db() as c:
        recent = c.execute(
            "SELECT COUNT(*) FROM chat WHERE profile_id=? AND created>?", (body.profile_id, now() - 10)
        ).fetchone()[0]
        if recent >= 5:
            raise HTTPException(429, "Çok hızlı yazıyorsun, birkaç saniye bekle")
        cur = c.execute(
            "INSERT INTO chat (room, profile_id, text, created) VALUES (?,?,?,?)",
            (body.room, body.profile_id, body.text, now()),
        )
    return {"id": cur.lastrowid}


# ------------------------------------------------------------------- AI: öneri

RECS_SCHEMA = {
    "type": "object",
    "properties": {
        "rows": {
            "type": "array",
            "items": {
                "type": "object",
                "properties": {
                    "title": {"type": "string", "description": "Türkçe kategori adı, ör. Bilim Kurgu"},
                    "items": {"type": "array", "items": TITLE_SCHEMA},
                },
                "required": ["title", "items"],
                "additionalProperties": False,
            },
        }
    },
    "required": ["rows"],
    "additionalProperties": False,
}

RECS_SYSTEM = (
    "Sen bir film, dizi ve anime öneri uzmanısın. Kullanıcının sevdiği yapımlara ve izleme "
    "geçmişine bakıp ona özel öneriler hazırlarsın. Öneriler türlere göre kategorilere ayrılır "
    "(ör. Bilim Kurgu, Komedi, Gerilim, Türk Dizileri, Anime). Her kategoride 10-12 yapım olsun, "
    "toplam 5-7 kategori. Kullanıcının zaten sevdiği ya da izlediği yapımları önerme. "
    "Kullanıcının atladığı türden (ör. anime) yapım önerme. Yapım adlarını orijinal adıyla yaz "
    "(Türk yapımı ise Türkçe adı, Japon animesi ise yaygın romanize adı). "
    "Gerçekten var olan, yaygın bilinen yapımlar seç. Gerekçeler kısa ve Türkçe olsun."
)


@app.get("/api/profiles/{pid}/recommendations")
def recommendations(pid: int, refresh: bool = False, acc: int = Depends(current_account)):
    p = own_profile(acc, pid)
    if p["recs"] and not refresh and p["recs_at"] > now() - 86400:
        return json.loads(p["recs"])
    fav = json.loads(p["favorites"] or "{}")
    with db() as c:
        hist = c.execute(
            "SELECT data FROM history WHERE profile_id=? ORDER BY updated DESC LIMIT 30", (pid,)
        ).fetchall()
        liked = c.execute(
            "SELECT data FROM marks WHERE profile_id=? AND list='like' ORDER BY created DESC LIMIT 30", (pid,)
        ).fetchall()
    watched = sorted({json.loads(h["data"]).get("title", "") for h in hist} - {""})
    likes = [json.loads(m["data"]).get("name", "") for m in liked]
    if not any(fav.get(k) for k in ("movie", "series", "anime")) and not watched and not likes:
        return {"rows": [], "generated": now()}
    take_quota(acc, "recs")

    def names(k: str) -> str:
        return ", ".join(f"{i['name']} ({i.get('year') or '?'})" for i in fav.get(k, [])) or "-"

    prompt = (
        f"Sevdiği filmler: {names('movie')}\n"
        f"Sevdiği diziler: {names('series')}\n"
        f"Sevdiği animeler: {names('anime')}\n"
        f"Atladığı türler: {', '.join(fav.get('skipped', [])) or '-'}\n"
        f"Beğendikleri: {', '.join(likes) or '-'}\n"
        f"Son izledikleri: {', '.join(watched) or '-'}\n"
        f"Çocuk profili: {'evet' if p['is_kid'] else 'hayır'}"
    )
    data = ask_json(MODEL_SMART, RECS_SYSTEM, prompt, RECS_SCHEMA, max_tokens=8000)
    data["generated"] = now()
    with db() as c:
        c.execute("UPDATE profiles SET recs=?, recs_at=? WHERE id=?", (json.dumps(data), now(), pid))
    return data


# -------------------------------------------------------- AI: İsimsiz Anlatım

DESCRIBE_SCHEMA = {
    "type": "object",
    "properties": {"results": {"type": "array", "items": TITLE_SCHEMA}},
    "required": ["results"],
    "additionalProperties": False,
}

DESCRIBE_SYSTEM = (
    "Kullanıcı adını hatırlamadığı bir film, dizi ya da animeyi anlatıyor. Anlatıma en çok uyan "
    "yapımları en olası olandan başlayarak sırala (en fazla 8). Anlatım kısa ya da belirsizse yine "
    "de en olası adayları ver. Her yapımın orijinal adını (ilk yayınlandığı dildeki ad; Türk "
    "yapımlarında Türkçe ad), yılını, türünü ve biliyorsan IMDb kimliğini yaz. Gerekçe tek kısa "
    "Türkçe cümle olsun ve anlatımdaki hangi ayrıntının eşleştiğini söylesin. Uydurma yapım yazma."
)


class DescribeIn(BaseModel):
    text: str = Field(min_length=3, max_length=2000)
    kind: str | None = None  # movie / series / anime filtre ipucu


@app.post("/api/ai/describe")
def describe(body: DescribeIn, acc: int = Depends(current_account)):
    take_quota(acc, "describe")
    hint = {"movie": " (film arıyor)", "series": " (dizi arıyor)", "anime": " (anime arıyor)"}.get(
        body.kind or "", ""
    )
    return ask_json(MODEL_SMART, DESCRIBE_SYSTEM, body.text.strip() + hint, DESCRIBE_SCHEMA, max_tokens=3000)


# ------------------------------------------------------------- AI: Öneri yap

SUGGEST_SYSTEM = (
    "Sen Türk izleyiciler için çalışan bir film, dizi ve anime öneri uzmanısın. Kullanıcı ne izlemek "
    "istediğini serbestçe anlatıyor (ruh hali, tür, benzer bir yapım, kiminle izleyeceği, süre). Buna en "
    "iyi uyan 10-12 yapımı en iyisinden başlayarak öner. İstek Türk yapımı istiyorsa ya da Türk yapımları "
    "iyi bir seçenekse onları da kat. Kullanıcının zaten izlediği yapımları önerme. Her yapımın orijinal "
    "adını (Türk yapımında Türkçe ad, animede yaygın romanize ad), yılını, türünü (movie/series/anime) ve "
    "biliyorsan IMDb kimliğini yaz. Gerekçe tek kısa, samimi Türkçe cümle olsun ve isteğe neden uyduğunu "
    "söylesin. Yalnızca gerçekten var olan, yaygın bilinen yapımlar seç."
)


class SuggestIn(BaseModel):
    text: str = Field(min_length=3, max_length=2000)
    profile_id: int = 0


@app.post("/api/ai/suggest")
def suggest(body: SuggestIn, acc: int = Depends(current_account)):
    take_quota(acc, "suggest")
    watched: list[str] = []
    kid = False
    if body.profile_id:
        p = own_profile(acc, body.profile_id)
        kid = bool(p["is_kid"])
        with db() as c:
            hist = c.execute(
                "SELECT data FROM history WHERE profile_id=? ORDER BY updated DESC LIMIT 40", (body.profile_id,)
            ).fetchall()
        watched = sorted({json.loads(h["data"]).get("title", "") for h in hist} - {""})
    prompt = (
        f"İstek: {body.text.strip()}\n"
        f"Daha önce izledikleri: {', '.join(watched) or '-'}\n"
        f"Çocuk profili: {'evet' if kid else 'hayır'}"
    )
    return ask_json(MODEL_SMART, SUGGEST_SYSTEM, prompt, DESCRIBE_SCHEMA, max_tokens=3500)


# ---------------------------------------------------- AI: altyazı çevirisi

TRANSLATE_SCHEMA = {
    "type": "object",
    "properties": {
        "lines": {
            "type": "array",
            "items": {
                "type": "object",
                "properties": {"no": {"type": "integer"}, "tr": {"type": "string"}},
                "required": ["no", "tr"],
                "additionalProperties": False,
            },
        }
    },
    "required": ["lines"],
    "additionalProperties": False,
}

TRANSLATE_SYSTEM = (
    "Sen profesyonel bir altyazı çevirmenisin. Sana numaralı altyazı satırları verilir; her birini "
    "doğal, akıcı, günlük konuşma Türkçesine çevir. Her numara için ayrı bir eleman ver: no, girdideki "
    "numara; tr, yalnız o satırın çevirisi. Cümle birkaç satıra bölünmüşse çevirisini de aynı satırlara "
    "böl; satır birleştirme, atlama. Satır içindeki satır sonlarını \\n olarak koru. Özel isimleri "
    "çevirme. Küfür ve argoyu yumuşatmadan karşılığıyla çevir. Şarkı sözleri ve efekt notları da çevrilir. "
    "Kişilerin birbirine hitabı (sen/siz), takma adlar ve terimler yapım boyunca aynı kalsın. 'Önceki "
    "satırlar' verilirse yalnız sahneyi ve bu seçimleri anlamak içindir: onları çevirme, yanıta koyma."
)


def _baglam_yaz(onceki: list[list[str]] | None) -> str:
    """Çevrilecek parçadan önceki satırlar: 'özgün → çeviri' (çevirisi hazırsa)."""
    l = [" → ".join(x.replace("\n", " ").strip()[:200] for x in p[:2] if x.strip()) for p in (onceki or [])[-8:] if p and p[0].strip()]
    if not l:
        return ""
    return ("Önceki satırlar (özgün → Türkçesi; yalnız bağlam, çevirme):\n" + "\n".join(l) + "\n"
            "Sahne buradan sürüyor. Önce yukarıda kimin kime 'siz', kimin kime 'sen' dediğini çıkar ('Oturun', "
            "'görünüyorsunuz' = siz); aşağıda aynı kişiler konuşurken aynı hitabı kullan.\n\n")


def cevir_satirlar(satirlar: list[str], baslik: str | None, deneme: int = 4,
                   onceki: list[list[str]] | None = None) -> tuple[list[str], bool]:
    """(çeviri, tam mı). Satırlar numarasıyla istenir: model birini atlar ya da
    öncekine katarsa ötekiler kaymaz, yalnız eksik numaralar yeniden sorulur.
    Yine de gelmeyen satır boş kalır: ekranda yabancı dilde satır görünmez."""
    ctx = (f"Yapım: {baslik}\n" if baslik else "") + _baglam_yaz(onceki)
    tr: dict[int, str] = {}
    for d in range(deneme):
        kalan = [i for i, s in enumerate(satirlar) if i not in tr and s.strip()]
        if not kalan:
            break
        # ret ve yarım yanıt çoğunlukla tek satırdandır: sonraki denemelerde parça küçülür
        boy = max(1, len(satirlar) >> (2 * d))
        for k in range(0, len(kalan), boy):
            parca = kalan[k : k + boy]
            metin = "\n".join(str(i + 1) + ". " + satirlar[i].replace("\n", "\\n") for i in parca)
            try:
                out = ask_json(MODEL_FAST, TRANSLATE_SYSTEM, f"{ctx}{len(parca)} satır:\n{metin}", TRANSLATE_SCHEMA, 8000)
            except HTTPException as e:
                # 422: model reddetti, parça küçülünce yalnız o satır kalır. Ötekiler
                # (yoğunluk, kesinti): istemci biraz sonra yeniden dener
                if e.status_code != 422 and not tr:
                    raise
                continue
            for x in out.get("lines", []):
                i, t = x.get("no", 0) - 1, (x.get("tr") or "").replace("\\n", "\n").strip()
                if i in parca and t:
                    tr.setdefault(i, t)
    tam = all(i in tr or not s.strip() for i, s in enumerate(satirlar))
    if not tam:
        log.warning("çevrilemeyen satır: %d/%d", sum(i not in tr and bool(s.strip()) for i, s in enumerate(satirlar)), len(satirlar))
    return [tr.get(i, "") for i in range(len(satirlar))], tam


class TranslateIn(BaseModel):
    lines: list[str] = Field(min_length=1, max_length=60)
    title: str | None = Field(default=None, max_length=200)
    source_lang: str | None = Field(default=None, max_length=16)
    # parçadan hemen önceki satırlar: [[özgün, çeviri ya da ""], …]
    onceki: list[list[str]] | None = Field(default=None, max_length=12)


@app.post("/api/ai/translate")
def translate(body: TranslateIn, acc: int = Depends(current_account)):
    """Altyazı satırlarını Türkçeye çevirir. Oynatıcı dosyayı ~40 satırlık parçalar halinde gönderir.
    Aynı parça daha önce çevrildiyse önbellekten döner (kota harcanmaz)."""
    key = hashlib.sha256(json.dumps(body.lines, ensure_ascii=False).encode()).hexdigest()
    with db() as c:
        hit = c.execute("SELECT data FROM translations WHERE hash=?", (key,)).fetchone()
    if hit:
        return {"lines": json.loads(hit["data"]), "cached": True}
    take_quota(acc, "translate")
    lines, tam = cevir_satirlar(body.lines, body.title, onceki=body.onceki)
    if tam:
        with db() as c:
            c.execute(
                "INSERT OR REPLACE INTO translations VALUES (?,?,?)",
                (key, json.dumps(lines, ensure_ascii=False), now()),
            )
    return {"lines": lines, "cached": False}


@app.get("/api/ai/usage")
def ai_usage(acc: int = Depends(current_account)):
    with db() as c:
        rows = c.execute("SELECT kind, count FROM usage WHERE account_id=? AND day=?", (acc, today())).fetchall()
    used = {r["kind"]: r["count"] for r in rows}
    return {k: {"used": used.get(k, 0), "limit": v} for k, v in LIMITS.items()}


# ------------------------------------------- Oynatıcı için: tam SRT çevirisi

_SRT_TIME = re.compile(r"^\s*\d{1,2}:\d{2}:\d{2}[,.]\d{1,3}\s*-->\s*\d{1,2}:\d{2}:\d{2}[,.]\d{1,3}")


def parse_srt(srt: str) -> list[tuple[str, str]]:
    """SRT'yi (zaman satırı, metin) çiftlerine ayırır. Numaralar yeniden üretilir."""
    srt = srt.replace("\r\n", "\n").replace("\r", "\n").lstrip("﻿")
    cues: list[tuple[str, str]] = []
    for block in re.split(r"\n\s*\n", srt):
        lines = [ln for ln in block.split("\n")]
        while lines and not lines[0].strip():
            lines.pop(0)
        idx = next((i for i, ln in enumerate(lines[:3]) if _SRT_TIME.match(ln)), None)
        if idx is None:
            continue
        cues.append((lines[idx].strip(), "\n".join(lines[idx + 1 :]).strip()))
    return cues


class SrtIn(BaseModel):
    srt: str = Field(min_length=1, max_length=2_000_000)
    target: str = "tr"
    title: str | None = Field(default=None, max_length=200)


@app.post("/v1/subs/translate")
def translate_srt(body: SrtIn, acc: int = Depends(current_account)):
    """Tam .srt dosyasını Türkçeye çevirir; zaman kodları ve cue sayısı korunur.
    Sunucu 40 satırlık parçalara bölüp paralel çevirir, her parça önbelleğe alınır."""
    from concurrent.futures import ThreadPoolExecutor

    if body.target != "tr":
        raise HTTPException(400, "Şimdilik yalnızca Türkçe destekleniyor")
    cues = parse_srt(body.srt)
    if not cues:
        raise HTTPException(400, "Altyazı dosyası okunamadı")
    if len(cues) > 6000:
        raise HTTPException(413, "Altyazı çok uzun")
    texts = [t for _, t in cues]
    chunks = [texts[i : i + 40] for i in range(0, len(texts), 40)]

    def run(no: int) -> list[str]:
        chunk = chunks[no]
        # Boş satırları göndermeden çevir
        idx = [i for i, t in enumerate(chunk) if t.strip()]
        if not idx:
            return chunk
        res = translate(TranslateIn(lines=[chunk[i] for i in idx], title=body.title,
                                    onceki=[[t, ""] for t in texts[max(0, no * 40 - 8) : no * 40]]), acc)["lines"]
        out = list(chunk)
        for i, t in zip(idx, res):
            out[i] = t
        return out

    with ThreadPoolExecutor(max_workers=6) as pool:
        done = list(pool.map(run, range(len(chunks))))
    translated = [t for ch in done for t in ch]
    parts = [f"{n}\n{tm}\n{tx}\n" for n, ((tm, _), tx) in enumerate(zip(cues, translated), start=1)]
    return {"srt": "\n".join(parts)}


from fastapi.responses import JSONResponse  # noqa: E402
from fastapi.exceptions import RequestValidationError  # noqa: E402

# YouTube araması ve oynatması (yt-dlp sunucuda; uygulama yt-dlp çalıştırmaz)
from youtube import make_router as youtube_router  # noqa: E402
import aktar  # noqa: E402
import goruntu
import hafif  # noqa: E402
import esitle  # noqa: E402
import indir  # noqa: E402
import izleme  # noqa: E402
import takvim  # noqa: E402
import birlikte  # noqa: E402
import dublaj  # noqa: E402
import yerli  # noqa: E402
import spor_yayin  # noqa: E402

app.include_router(youtube_router(current_account))
app.include_router(aktar.make_router(current_account))
app.include_router(hafif.make_router(current_account))


def _dublaj_sor(sistem: str, metin: str, sema: dict) -> dict:
    """Türkçe bölüm adlarını katalogla eşlerken: dizi başına bir kez sorulur, sonucu saklanır."""
    with db() as c:
        sp = c.execute("SELECT usd FROM spend WHERE month=?", (month(),)).fetchone()
    if sp and sp["usd"] >= MONTHLY_BUDGET_USD:
        raise HTTPException(429, "Bu ayın yapay zekâ bütçesi doldu")
    return ask_json(MODEL_SMART, sistem, metin, sema, max_tokens=16000)


app.include_router(dublaj.make_router(current_account, DATA_DIR, _dublaj_sor))
app.include_router(indir.make_router(current_account))
app.include_router(spor_yayin.make_router(current_account))
app.include_router(esitle.make_router(current_account, db, lambda v, s: _duzeltme(v, s), lambda v, s: _kayma_sil(v, s),
                                  lambda y, g: _cekirdek_sor(y, g)))


# ------------------------------------------------------------- sunucu çekirdeği
# TorBox, TMDB, kaynak bulma, altyazı, intro geçme, spor ve katalog işleri
# naphian-cekirdek (Rust, 127.0.0.1:8081) içinde; anahtarlar yalnız orada.
# Burası yalnızca oturumu doğrular ve isteği aktarır.
import httpx  # noqa: E402
from fastapi import Request  # noqa: E402

CEKIRDEK = os.environ.get("CEKIRDEK_URL", "http://127.0.0.1:8081")
CEKIRDEK_GUNLUK = 20000
_cekirdek_http = httpx.Client(timeout=httpx.Timeout(150.0, connect=5.0), trust_env=False)
_cekirdek_sayac: dict[tuple[int, str], int] = {}
_cekirdek_kilit = threading.Lock()
CEKIRDEK_YOL = re.compile(r"^[a-z_]+/[a-z_]+$")


def _cekirdek_sor(yol: str, govde: dict):
    r = _cekirdek_http.post(f"{CEKIRDEK}/cekirdek/{yol}", json=govde, timeout=45)
    v = r.json()
    if r.status_code != 200 or "sonuc" not in v:
        raise RuntimeError(v.get("hata") or v.get("error") or f"çekirdek {r.status_code}")
    return v["sonuc"]


app.include_router(yerli.make_router(current_account, _cekirdek_sor))
app.include_router(goruntu.make_router(current_account, _cekirdek_sor))
app.include_router(izleme.make_router(current_account, own_profile, db, _cekirdek_sor))
app.include_router(takvim.make_router(current_account, own_profile, db, _cekirdek_sor))


def _son_izlenen(acc: int, baslik: str) -> dict | None:
    """Birlikte izleme odasında oynayanın kaydı. Oynatıcının başlığı "Ad" ya da "Ad · S01E02"."""
    with db() as c:
        l = c.execute("SELECT h.data FROM history h JOIN profiles p ON p.id=h.profile_id WHERE p.account_id=? ORDER BY h.updated DESC LIMIT 30", (acc,)).fetchall()
    for x in l:
        e = json.loads(x["data"])
        ad, s, b = str(e.get("title") or ""), e.get("season"), e.get("episode")
        if ad and baslik in ([ad] if s is None or b is None else [f"{ad} · S{s:02}E{b:02}"]):
            return e
    return None


app.include_router(birlikte.make_router(current_account, _cekirdek_sor, _son_izlenen))


async def _oturan_altyazilar(govde: bytes) -> list | None:
    """İstekte videonun adresi (url) varsa: videonun içindeki altyazının zamanlarına
    oturtulmuş altyazılar. None: videoda öyle bir altyazı yok, olağan yol (ses) sürer.
    `on`: film açılmadan önce hazırlatılıyor, metinler geri yollanmaz."""
    from starlette.concurrency import run_in_threadpool

    try:
        g = json.loads(govde or b"{}")
    except ValueError:
        return None
    if not isinstance(g, dict) or not isinstance(g.get("url"), str):
        return None
    try:
        l = await run_in_threadpool(_cekirdek_sor, "altyazi/oturan", {k: g.get(k) for k in ("url", "target", "langs", "per_lang", "hint")})
    except (httpx.HTTPError, RuntimeError, ValueError) as e:
        log.warning("oturan altyazı: %s", str(e)[:150])
        l = None
    if g.get("on"):
        return []
    if not l:
        return None
    # kimlik ham dosyanınkinden ayrı: eski (sesten bulunmuş) düzeltmeler bunlara uygulanmaz
    return [[f"{ad.removesuffix('.srt')}.{hashlib.sha1(('o:' + m).encode('utf-8', 'replace')).hexdigest()[:16]}.srt", m] for ad, m in l]


# Bağlantıdan indirme TorBox'taki ortak hesapla yapılır: herkes yalnız kendi indirmesine erişir,
# günde en çok WEB_GUNLUK bağlantı eklenir.
WEB_GUNLUK = 25


def _web_izin(acc: int, yol: str, govde: bytes) -> None:
    with db() as c:
        if yol == "torbox/web_ekle":
            n = c.execute("SELECT COUNT(*) FROM web_indirme WHERE account_id=? AND created>?", (acc, now() - 86400)).fetchone()[0]
            if n >= WEB_GUNLUK:
                raise HTTPException(429, "Bugünlük bağlantı indirme sınırına ulaştın")
            return
        try:
            kimlik = int(json.loads(govde or b"{}")["id"])
        except (ValueError, KeyError, TypeError):
            raise HTTPException(400, "Geçersiz istek")
        if not c.execute("SELECT 1 FROM web_indirme WHERE account_id=? AND tb_id=?", (acc, kimlik)).fetchone():
            raise HTTPException(404, "İndirme bulunamadı")


@app.post("/api/cekirdek/{yol:path}")
async def cekirdek(yol: str, request: Request, acc: int = Depends(current_account)):
    if not CEKIRDEK_YOL.match(yol):
        raise HTTPException(404, "Bilinmeyen uç")
    with _cekirdek_kilit:
        k = (acc, today())
        n = _cekirdek_sayac.get(k, 0)
        if n >= CEKIRDEK_GUNLUK:
            raise HTTPException(429, "Bugünlük istek sınırına ulaştın")
        _cekirdek_sayac[k] = n + 1
        if len(_cekirdek_sayac) > 50000:
            _cekirdek_sayac.clear()
    govde = await request.body()
    if len(govde) > 1_000_000:
        raise HTTPException(413, "İstek çok büyük")
    if yol.startswith("torbox/web_"):
        _web_izin(acc, yol, govde)
    altyazi = yol == "altyazi/indir"
    if altyazi and (hazir := await _oturan_altyazilar(govde)) is not None:
        return {"sonuc": hazir}
    istek = {}
    if yol in ("katalog/feed", "katalog/catalog", "katalog/meta", "kaynak/bul"):
        try:
            istek = json.loads(govde or b"{}")
        except ValueError:
            istek = {}
        istek = istek if isinstance(istek, dict) else {}
        # "Türkçe dublaj" satırı çekirdekten değil resmî kanal listesinden gelir
        if (hazir := dublaj.katalog(yol, istek)) is not None:
            return {"sonuc": hazir}
    from starlette.concurrency import run_in_threadpool

    try:
        r = await run_in_threadpool(
            _cekirdek_http.post, f"{CEKIRDEK}/cekirdek/{yol}", content=govde,
            headers={"content-type": "application/json"},
        )
    except httpx.HTTPError as e:
        log.warning("çekirdek %s: %s", yol, e)
        raise HTTPException(503, "Sunucu çekirdeğine ulaşılamadı")
    try:
        veri = r.json()
    except ValueError:
        raise HTTPException(502, "Sunucu çekirdeği bozuk yanıt verdi")
    if r.status_code != 200 and yol == "katalog/meta" and (detay := dublaj.yedek_detay(istek)):
        return {"sonuc": detay}
    if r.status_code != 200:
        raise HTTPException(r.status_code if r.status_code in (400, 404, 502) else 502, veri.get("error") or "Hata")
    if yol == "torbox/web_ekle":
        with db() as c:
            c.execute("INSERT OR REPLACE INTO web_indirme VALUES (?,?,?)", (acc, int(veri["sonuc"]), now()))
    if istek:
        # "mucize", "kulak jack" gibi yalnız Türkçe adıyla bilinenler de bulunsun
        dublaj.katalog_ekle(yol, istek, veri.get("sonuc"))
    if altyazi and isinstance(veri.get("sonuc"), list):
        try:
            video = _video_anahtari(json.loads(govde or b"{}").get("hint") or {})
        except (ValueError, AttributeError):
            video = ""
        sonuc = await run_in_threadpool(lambda: [_kayma_uygula(video, ad, metin) for ad, metin in veri["sonuc"]])
        # bu videoya uymadığı (başka kesim/bölüm) bilinen altyazılar sona: uygulamalar
        # her dilde listedeki ilk altyazıyı açar
        sonuc.sort(key=lambda x: x[2])
        veri["sonuc"] = [[ad, metin] for ad, metin, _ in sonuc]
    return veri


# ------------------------------------------------- altyazı kaymaları (ortak hafıza)
# Biri oynatıcıda altyazıyı elle kaydırırsa (video, altyazı) için kaydedilir;
# aynı videoyu aynı altyazıyla açan sonraki herkese bu kayma uygulanmış gelir.
# Altyazı kimliği metnin özetidir ve dosya adına eklenir (…​.<16 hane>.srt);
# uygulama bildirirken bu kimliği kullanır.
_SRT_ZAMAN = re.compile(r"(\d{1,2}):(\d{2}):(\d{2})[,.](\d{1,3})")


def _video_anahtari(hint: dict) -> str:
    h = str(hint.get("hash") or "").strip().lower()
    if re.fullmatch(r"[0-9a-f]{16}", h):
        return "h:" + h
    f = str(hint.get("filename") or "").strip().lower()
    return ("f:" + f[:200]) if f else ""


def _kayma(video: str, sub: str) -> float | None:
    """O video ve altyazı için kullanıcıların bildirdiği kaymaların ortancası (sn)."""
    if not video:
        return None
    with db() as c:
        rows = [r["delay"] for r in c.execute(
            "SELECT delay FROM altyazi_kayma WHERE video=? AND sub=? ORDER BY delay", (video, sub))]
    if not rows:
        return None
    n = len(rows)
    return rows[n // 2] if n % 2 else (rows[n // 2 - 1] + rows[n // 2]) / 2


def _duzeltme(video: str, sub: str) -> tuple[float, float]:
    """Kalıcı harita yokken altyazıya indirilirken uygulanan (oran, gecikme):
    eski sürümün sesten bulduğu eşitleme; kullanıcılar elle kaydırdıysa gecikme
    onların ortancası. Kalıcı harita varsa haritanın üstüne eklenen elle kayma."""
    if esitle.harita(db, video, sub) is not None:
        return 1.0, _kayma(video, sub) or 0.0
    o = esitle.oto(db, video, sub)
    oran, gecikme = o if o else (1.0, 0.0)
    elle = _kayma(video, sub)
    return oran, (gecikme if elle is None else elle)


def _kayma_sil(video: str, sub: str) -> None:
    with db() as c:
        c.execute("DELETE FROM altyazi_kayma WHERE video=? AND sub=?", (video, sub))


def _kaydir(metin: str, sn: float) -> str:
    fark = int(round(sn * 1000))

    def yeni(m: re.Match) -> str:
        t = ((int(m[1]) * 60 + int(m[2])) * 60 + int(m[3])) * 1000 + int(m[4].ljust(3, "0")[:3]) + fark
        t = max(t, 0)
        return f"{t // 3600000:02}:{t // 60000 % 60:02}:{t // 1000 % 60:02},{t % 1000:03}"

    return "\n".join(_SRT_ZAMAN.sub(yeni, s) if "-->" in s else s for s in metin.split("\n"))


def _kayma_uygula(video: str, ad: str, metin: str) -> list:
    anahtar = hashlib.sha1(metin.encode("utf-8", "replace")).hexdigest()[:16]
    kok = ad[:-4] if ad.lower().endswith(".srt") else ad
    h = esitle.harita(db, video, anahtar)
    if h is not None:
        # ses baştan sona dinlenerek bulunmuş parçalı düzeltme (+ varsa elle kayma)
        metin = esitle.uygula_parcali(metin, h["harita"])
        elle = _kayma(video, anahtar)
        if elle is not None and abs(elle) >= 0.05:
            metin = _kaydir(metin, elle)
        return [f"{kok}.{anahtar}.srt", metin, h["uymuyor"]]
    oran, gecikme = _duzeltme(video, anahtar)
    if oran != 1.0:
        metin = esitle.uygula(metin, gecikme, oran)
    elif abs(gecikme) >= 0.05:
        metin = _kaydir(metin, gecikme)
    if oran != 1.0 or abs(gecikme) >= 0.05:
        # düzeltilmiş dosya yeniden eşitlenmeye gönderilirse hesap yapılmasın
        esitle.onbellege_yaz(db, video, metin, {"gecikme": 0.0, "oran": 1.0, "belirginlik": 0.0})
    return [f"{kok}.{anahtar}.srt", metin, False]


class KaymaIn(BaseModel):
    video: str = Field(max_length=220)
    sub: str = Field(pattern=r"^[0-9a-f]{16}$")
    delay: float = Field(ge=-600, le=600)


@app.post("/api/altyazi/kayma")
def altyazi_kayma(body: KaymaIn, acc: int = Depends(current_account)):
    """Kullanıcının indirdiği dosyaya göre yaptığı ek kaydırma (sn); dosyaya zaten
    uygulanmış ortak kayma üstüne eklenerek saklanır."""
    video = body.video.strip().lower()
    if not video.startswith(("h:", "f:")):
        raise HTTPException(400, "Geçersiz video")
    toplam = _duzeltme(video, body.sub)[1] + body.delay
    with db() as c:
        c.execute(
            "INSERT INTO altyazi_kayma (video, sub, account, delay, created) VALUES (?,?,?,?,?) "
            "ON CONFLICT(video, sub, account) DO UPDATE SET delay=excluded.delay, created=excluded.created",
            (video, body.sub, acc, round(toplam, 3), int(time.time())),
        )
    return {"ok": True, "kayma": round(toplam, 3)}


@app.exception_handler(HTTPException)
async def http_error(_req, exc: HTTPException):
    msg = exc.detail if isinstance(exc.detail, str) else "Hata"
    return JSONResponse({"error": msg, "detail": msg}, status_code=exc.status_code)


@app.exception_handler(RequestValidationError)
async def validation_error(_req, exc: RequestValidationError):
    return JSONResponse({"error": "Geçersiz istek", "detail": "Geçersiz istek"}, status_code=422)


# ------------------------------------------------------------- televizyon sayfası
# film.xanaphian.com/tv: akıllı TV tarayıcıları için (tv.html). Eski TV'ler yeni
# sertifikaları (Let's Encrypt) tanımadığından sayfa düz http ile de açılır
# (nginx'te /tv, /api, /v1 için yönlendirme yok); afişler de buradan aktarılır.
from fastapi.responses import HTMLResponse  # noqa: E402
from fastapi.responses import Response  # noqa: E402
from urllib.parse import urlparse  # noqa: E402

TV_SAYFA = Path(__file__).with_name("tv.html")
TV_RESIM_KOKLER = ("metahub.space", "tmdb.org", "thetvdb.com", "kitsu.io", "kitsu.app", "media-amazon.com",
                   "fanart.tv", "ytimg.com", "strem.io", "imdb.com", "anilist.co", "myanimelist.net")
_tv_http = httpx.Client(timeout=httpx.Timeout(20.0, connect=5.0), follow_redirects=True, trust_env=False,
                        headers={"User-Agent": "Mozilla/5.0 WatchNaphian-TV"})


@app.get("/tv", response_class=HTMLResponse)
@app.get("/tv/", response_class=HTMLResponse)
def tv_sayfasi():
    s = TV_SAYFA.read_text(encoding="utf-8")
    return HTMLResponse(s.replace("__SURUM__", _tv_surumu(s), 1), headers={"Cache-Control": "no-cache"})


def _tv_surumu(s: str) -> str:
    return hashlib.sha256(s.encode()).hexdigest()[:12]


@app.get("/api/tv/surum")
def tv_surum():
    """Açık kalan televizyon sayfası yeni sürümü buradan anlar, boştayken kendini yeniler."""
    return {"surum": _tv_surumu(TV_SAYFA.read_text(encoding="utf-8"))}


# Bilgisayar sayfası (film.xanaphian.com/pc): masaüstü uygulamasının tarayıcıdaki hâli
PC_SAYFA = Path(__file__).with_name("pc.html")
PC_LOGO = Path(__file__).resolve().parent.parent / "assets" / "logo.png"


@app.get("/pc")
@app.get("/pc/")
def pc_sayfasi():
    return HTMLResponse(PC_SAYFA.read_text(encoding="utf-8"), headers={"Cache-Control": "no-cache"})


@app.get("/pc/logo.png")
def pc_logo():
    if not PC_LOGO.is_file():
        return Response(status_code=404)
    return Response(PC_LOGO.read_bytes(), media_type="image/png", headers={"Cache-Control": "public, max-age=604800"})


# Televizyonun belleği ve işlemcisi zayıf: resim, ekranda kapladığı boyda gönderilir
TV_RESIM_GENISLIK = (160, 240, 320, 480, 640, 1280)
TV_RESIM_DIR = DATA_DIR / "resim"
_tv_resim_sayac = 0


def _tv_resim_yaz(yol: Path, veri: bytes) -> None:
    global _tv_resim_sayac
    try:
        TV_RESIM_DIR.mkdir(parents=True, exist_ok=True)
        gecici = yol.with_suffix(f".{threading.get_ident()}")
        gecici.write_bytes(veri)
        gecici.replace(yol)
        _tv_resim_sayac += 1
        if _tv_resim_sayac % 500 == 0:   # en çok ~15.000 resim (yaklaşık 250 MB)
            hepsi = sorted((x.stat().st_mtime, x) for x in TV_RESIM_DIR.iterdir())
            for _, x in hepsi[:-15000]:
                x.unlink(missing_ok=True)
    except OSError:
        pass


@app.get("/tv/resim")
def tv_resim(u: str, g: int = 0):
    try:
        p = urlparse(u)
        host = (p.hostname or "").lower()
    except ValueError:
        raise HTTPException(404)
    if p.scheme not in ("http", "https") or not any(host == k or host.endswith("." + k) for k in TV_RESIM_KOKLER):
        raise HTTPException(404)
    basliklar = {"Cache-Control": "public, max-age=604800"}
    yol = None
    if g in TV_RESIM_GENISLIK:
        yol = TV_RESIM_DIR / (hashlib.sha256(f"{g} {u}".encode()).hexdigest()[:40] + ".jpg")
        try:
            return Response(yol.read_bytes(), media_type="image/jpeg", headers=basliklar)
        except OSError:
            pass
    try:
        r = _tv_http.get(u)
    except (httpx.HTTPError, httpx.InvalidURL):
        raise HTTPException(502)
    tur = r.headers.get("content-type", "")
    if r.status_code != 200 or not tur.startswith("image/") or len(r.content) > 8_000_000:
        raise HTTPException(404)
    if yol is not None:
        try:
            im = Image.open(io.BytesIO(r.content))
            im.draft("RGB", (g, g * 2))
            im = im.convert("RGB")
            im.thumbnail((g, g * 2))
            b = io.BytesIO()
            im.save(b, "JPEG", quality=82, optimize=True)
            _tv_resim_yaz(yol, b.getvalue())
            return Response(b.getvalue(), media_type="image/jpeg", headers=basliklar)
        except Exception:   # tanınmayan biçim: olduğu gibi gider
            pass
    return Response(r.content, media_type=tur, headers=basliklar)


class TvOlcumIn(BaseModel):
    """Televizyonda sayfa ne kadar hızlı, sarma çalışıyor mu (kişi ve yapım bilgisi yok)."""
    tus: int = 0
    ort: int = 0
    en: int = 0
    atilan: int = 0
    oge: int = 0
    sar: str = Field(default="", max_length=160, pattern=r"^[\w .,:;=+-]*$")


@app.post("/api/tv/olcum")
def tv_olcum(b: TvOlcumIn, request: Request, acc=Depends(current_account)):
    m = re.search(r"Model/([\w-]{1,30})", request.headers.get("user-agent", ""))
    log.info("tv olcum %s tus=%d ort=%dms en=%dms atilan=%d oge=%d %s", m[1] if m else "-", b.tus, b.ort, b.en, b.atilan, b.oge, b.sar)
    return {"ok": True}
