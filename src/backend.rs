//! Watch Naphian sunucusu: hesaplar, profiller, geçmiş, beğeniler, yorumlar,
//! sohbet ve yapay zekâ (öneriler, İsimsiz Anlatım, altyazı çevirisi).
//!
//! Claude anahtarı uygulamada yoktur; uygulama yalnızca kendi sunucumuzla
//! konuşur ve oturum jetonunu (token) kullanıcının veri klasöründe saklar.

use crate::config::{Config, DEFAULT_BACKEND};
use crate::http::{Result, CLIENT};
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::RwLock;
use std::time::Duration;

/// Diskte saklanan oturum bilgisi
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    /// Ortak giriş şifresi bir kez doğru girildi mi
    pub access_ok: bool,
    /// Kayıt sırasında sunucuya gönderilen ortak giriş şifresi
    pub access_password: String,
    pub token: String,
    pub username: String,
    /// Son seçilen profil
    pub profile_id: i64,
}

static SESSION: Lazy<RwLock<Session>> = Lazy::new(|| RwLock::new(load_session()));
static BASE: Lazy<RwLock<String>> = Lazy::new(|| RwLock::new(DEFAULT_BACKEND.to_string()));

fn session_path() -> Option<PathBuf> {
    crate::config::klasorler().map(|d| d.data_dir().join("session.json"))
}

fn load_session() -> Session {
    session_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn session() -> Session {
    SESSION.read().map(|s| s.clone()).unwrap_or_default()
}

pub fn update_session(f: impl FnOnce(&mut Session)) {
    if let Ok(mut s) = SESSION.write() {
        f(&mut s);
        if let Some(p) = session_path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(txt) = serde_json::to_string_pretty(&*s) {
                let _ = std::fs::write(p, txt);
            }
        }
    }
}

/// Oturum jetonu (giriş yapılmadıysa boş)
pub fn token() -> String {
    session().token
}

pub fn set_base(cfg: &Config) {
    if let Ok(mut b) = BASE.write() {
        *b = cfg.backend().trim_end_matches('/').to_string();
    }
}

pub fn base_url() -> String {
    BASE.read().map(|b| b.clone()).unwrap_or_else(|_| DEFAULT_BACKEND.to_string())
}

/// Sunucudaki göreli yolu (ör. /avatars/1.jpg) tam adrese çevirir.
pub fn abs_url(path: &str) -> String {
    if path.starts_with("http") {
        path.to_string()
    } else {
        format!("{}{}", base_url(), path)
    }
}

// ------------------------------------------------------------------ HTTP

fn friendly(status: u16, v: &Value) -> String {
    let msg = v
        .get("error")
        .or_else(|| v.get("detail"))
        .and_then(Value::as_str)
        .map(str::to_string);
    match (status, msg) {
        (_, Some(m)) => m,
        (401, None) => "Giriş yapmalısın".into(),
        (429, None) => "Çok fazla istek, biraz sonra tekrar dene".into(),
        (s, None) => format!("Sunucu hatası ({s})"),
    }
}

fn send(req: reqwest::blocking::RequestBuilder) -> Result<Value> {
    let tok = token();
    let req = if tok.is_empty() { req } else { req.bearer_auth(tok) };
    let resp = req.send().map_err(|e| {
        if e.is_timeout() {
            "Sunucu yanıt vermedi (zaman aşımı)".to_string()
        } else {
            "Watch Naphian sunucusuna bağlanılamadı".to_string()
        }
    })?;
    let status = resp.status().as_u16();
    let text = resp.text().unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        if status == 401 && !token().is_empty() {
            // Oturum düştü: tekrar giriş istenir
            update_session(|s| s.token.clear());
        }
        return Err(friendly(status, &v));
    }
    Ok(v)
}

fn url(path: &str) -> String {
    format!("{}{}", base_url(), path)
}

fn get(path: &str) -> Result<Value> {
    send(CLIENT.get(url(path)))
}

fn post(path: &str, body: Value) -> Result<Value> {
    send(CLIENT.post(url(path)).json(&body))
}

fn put(path: &str, body: Value) -> Result<Value> {
    send(CLIENT.put(url(path)).json(&body))
}

fn patch(path: &str, body: Value) -> Result<Value> {
    send(CLIENT.patch(url(path)).json(&body))
}

fn delete(path: &str) -> Result<Value> {
    send(CLIENT.delete(url(path)))
}

fn parse<T: for<'de> Deserialize<'de>>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| format!("Sunucu yanıtı okunamadı: {e}"))
}

// ----------------------------------------------------------------- Tipler

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FavItem {
    pub id: String,
    pub name: String,
    pub year: Option<String>,
    pub poster: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Favorites {
    pub movie: Vec<FavItem>,
    pub series: Vec<FavItem>,
    pub anime: Vec<FavItem>,
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub id: i64,
    pub name: String,
    pub avatar: Option<String>,
    pub color: u8,
    pub is_kid: bool,
    pub onboarded: bool,
    pub favorites: Favorites,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Me {
    pub username: String,
    pub profiles: Vec<Profile>,
    pub max_profiles: usize,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Author {
    pub id: i64,
    pub name: String,
    pub avatar: Option<String>,
    pub color: u8,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Comment {
    pub id: i64,
    pub text: String,
    pub created: i64,
    pub author: Author,
}

/// Sohbet mesajı da aynı şekle sahip
pub type ChatMsg = Comment;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Social {
    pub likes: i64,
    pub liked: bool,
    pub later: bool,
    pub comments: Vec<Comment>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Mark {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub poster: Option<String>,
    pub year: Option<String>,
}

/// Yapay zekânın önerdiği yapım (katalogda adıyla aranıp eşlenir)
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct AiTitle {
    pub name: String,
    pub year: i64,
    pub kind: String,
    pub imdb_id: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RecRow {
    pub title: String,
    pub items: Vec<AiTitle>,
}

// ------------------------------------------------------------ Hesap

pub fn check_access(pw: &str) -> Result<()> {
    post("/api/access", json!({ "access_password": pw })).map(|_| ())
}

fn store_login(v: Value) -> Result<()> {
    let tok = v.get("token").and_then(Value::as_str).unwrap_or_default().to_string();
    let user = v.get("username").and_then(Value::as_str).unwrap_or_default().to_string();
    if tok.is_empty() {
        return Err("Sunucu oturum açmadı".into());
    }
    update_session(|s| {
        s.access_ok = true;
        s.token = tok;
        if s.username != user {
            s.profile_id = 0;
        }
        s.username = user;
    });
    Ok(())
}

pub fn register(access: &str, username: &str, password: &str) -> Result<()> {
    let v = post(
        "/api/register",
        json!({ "access_password": access, "username": username, "password": password }),
    )?;
    store_login(v)
}

pub fn login(username: &str, password: &str) -> Result<()> {
    let v = post("/api/login", json!({ "username": username, "password": password }))?;
    store_login(v)
}

pub fn logout() {
    let _ = post("/api/logout", json!({}));
    update_session(|s| {
        s.token.clear();
        s.profile_id = 0;
    });
}

pub fn me() -> Result<Me> {
    parse(get("/api/me")?)
}

pub fn change_password(old: &str, new: &str) -> Result<()> {
    post("/api/password", json!({ "old_password": old, "new_password": new })).map(|_| ())
}

// ---------------------------------------------------------- Profiller

pub fn create_profile(name: &str, color: u8, is_kid: bool) -> Result<Profile> {
    parse(post("/api/profiles", json!({ "name": name, "color": color, "is_kid": is_kid }))?)
}

pub fn update_profile(id: i64, name: &str, color: u8, is_kid: bool) -> Result<Profile> {
    parse(patch(&format!("/api/profiles/{id}"), json!({ "name": name, "color": color, "is_kid": is_kid }))?)
}

pub fn delete_profile(id: i64) -> Result<()> {
    delete(&format!("/api/profiles/{id}")).map(|_| ())
}

pub fn upload_avatar(id: i64, path: &std::path::Path) -> Result<Profile> {
    let bytes = std::fs::read(path).map_err(|e| format!("Dosya okunamadı: {e}"))?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("Resim 8 MB'tan büyük olamaz".into());
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("avatar.jpg").to_string();
    let part = reqwest::blocking::multipart::Part::bytes(bytes).file_name(name);
    let form = reqwest::blocking::multipart::Form::new().part("file", part);
    parse(send(CLIENT.post(url(&format!("/api/profiles/{id}/avatar"))).multipart(form))?)
}

pub fn set_favorites(id: i64, fav: &Favorites) -> Result<Profile> {
    parse(put(&format!("/api/profiles/{id}/favorites"), serde_json::to_value(fav).unwrap_or_default())?)
}

// ------------------------------------------------------------ Geçmiş

pub fn history(profile: i64) -> Result<Vec<crate::history::Entry>> {
    let v = get(&format!("/api/profiles/{profile}/history"))?;
    Ok(v.as_array()
        .map(|a| a.iter().filter_map(|e| serde_json::from_value(e.clone()).ok()).collect())
        .unwrap_or_default())
}

pub fn push_history(profile: i64, e: &crate::history::Entry) -> Result<()> {
    put(
        &format!("/api/profiles/{profile}/history"),
        json!({ "key": e.key, "data": serde_json::to_value(e).unwrap_or_default() }),
    )
    .map(|_| ())
}

pub fn forget_history(profile: i64, key: &str) -> Result<()> {
    delete(&format!("/api/profiles/{profile}/history/{}", urlencoding::encode(key))).map(|_| ())
}

// --------------------------------------------------- Beğeni / sonra izle

pub fn marks(profile: i64, list: &str) -> Result<Vec<Mark>> {
    parse(get(&format!("/api/profiles/{profile}/marks/{list}"))?)
}

pub fn set_mark(profile: i64, list: &str, m: &Mark, on: bool) -> Result<()> {
    let path = format!("/api/profiles/{profile}/marks/{list}/{}", urlencoding::encode(&m.id));
    if on {
        put(&path, json!({ "name": m.name, "kind": m.kind, "poster": m.poster, "year": m.year })).map(|_| ())
    } else {
        delete(&path).map(|_| ())
    }
}

pub fn social(title_id: &str, profile: i64) -> Result<Social> {
    parse(get(&format!("/api/titles/{}/social?profile={profile}", urlencoding::encode(title_id)))?)
}

pub fn post_comment(title_id: &str, profile: i64, text: &str) -> Result<Vec<Comment>> {
    parse(post(
        &format!("/api/titles/{}/comments", urlencoding::encode(title_id)),
        json!({ "profile_id": profile, "text": text }),
    )?)
}

pub fn delete_comment(id: i64) -> Result<()> {
    delete(&format!("/api/comments/{id}")).map(|_| ())
}

// ---------------------------------------------------------- Yeni bölümler

/// Yapımların takvimi: kimlik → bilgi (sunucunun bilmediği yapım yanıtta yok)
pub fn takvim(kimlikler: &[String]) -> Result<std::collections::HashMap<String, crate::takvim::Bilgi>> {
    let l: Vec<Value> = kimlikler.iter().map(|k| json!({ "id": k })).collect();
    parse(send(CLIENT.post(url("/api/takvim")).timeout(Duration::from_secs(40)).json(&json!({ "items": l })))?)
}

/// Takip edilen dizinin çıkıp hazırlanmış, daha izlenmemiş bölümü
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct YeniBolum {
    pub id: String,
    pub sezon: u32,
    pub bolum: u32,
    pub goruldu: bool,
    pub ad: String,
    pub kind: String,
    pub poster: Option<String>,
}

pub fn yeni_bolumler(profile: i64) -> Result<Vec<YeniBolum>> {
    parse(get(&format!("/api/profiles/{profile}/yeni"))?)
}

pub fn yeni_goruldu(profile: i64) -> Result<()> {
    post(&format!("/api/profiles/{profile}/yeni/goruldu"), json!({})).map(|_| ())
}

// --------------------------------------------------------------- Sohbet

pub fn chat(after: i64) -> Result<Vec<ChatMsg>> {
    parse(get(&format!("/api/chat?room=genel&after={after}"))?)
}

pub fn send_chat(profile: i64, text: &str) -> Result<()> {
    post("/api/chat", json!({ "profile_id": profile, "text": text, "room": "genel" })).map(|_| ())
}

// ------------------------------------------------------------ Yapay zekâ

/// Sunucu çekirdeğine çağrı (bkz. uzak.rs). Yanıt: {"sonuc": ...} ya da {"error": "..."}
pub fn cekirdek(yol: &str, girdi: Value) -> Result<Value> {
    let v = send(CLIENT.post(url(&format!("/api/cekirdek/{yol}"))).timeout(Duration::from_secs(120)).json(&girdi))?;
    Ok(v.get("sonuc").cloned().unwrap_or(Value::Null))
}

/// Oynayan filmin küçük görüntüsünü hazırlatır (bkz. goruntu.rs); hazır olunca yayının yolunu döner.
pub fn goruntu(govde: Value, dur: &std::sync::atomic::AtomicBool) -> Result<String> {
    let v = send(CLIENT.post(url("/api/goruntu")).timeout(Duration::from_secs(30)).json(&govde))?;
    let is = v.get("is").and_then(Value::as_str).ok_or("Sunucu yanıtı okunamadı")?.to_string();
    let bas = std::time::Instant::now();
    while !dur.load(std::sync::atomic::Ordering::Relaxed) && bas.elapsed() < Duration::from_secs(240) {
        let v = send(CLIENT.get(url(&format!("/api/goruntu/{is}"))).timeout(Duration::from_secs(40)))?;
        let al = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        match al("durum").as_str() {
            "bekle" => {}
            "hazir" => return Ok(al("yol")),
            _ => return Err(al("neden")),
        }
    }
    Err("Hazırlanamadı".into())
}

/// Dublaj başka kopyadan: görüntüdeki saniye = sesteki saniye + kayma. Kopyalar uymuyorsa hata.
/// Dönen: (kayma, ses kopyasındaki Türkçe izin sırası).
pub fn ses_birlestir(goruntu: &str, ses: &str) -> Result<(f64, usize)> {
    let v = send(CLIENT.post(url("/api/ses/birlestir")).timeout(Duration::from_secs(60)).json(&json!({ "url": goruntu, "ses_url": ses, "dil": ["tur", "tr", "tr-TR"] })))?;
    let kayma = v.get("kayma").and_then(Value::as_f64).ok_or("Sunucu yanıtı okunamadı")?;
    Ok((kayma, v.get("iz").and_then(Value::as_u64).unwrap_or(0) as usize))
}

pub fn goruntu_kapat(cihaz: &str) -> Result<()> {
    send(CLIENT.post(url("/api/goruntu/kapat")).timeout(Duration::from_secs(15)).json(&json!({ "cihaz": cihaz }))).map(|_| ())
}

/// Kullanıcının oynatıcıda altyazıya elle verdiği ek kaydırmayı bildirir; aynı
/// video ve altyazıyı açan sonraki herkese bu kayma uygulanmış gelir.
pub fn altyazi_kayma(video: &str, sub: &str, delay: f64) -> Result<()> {
    send(
        CLIENT
            .post(url("/api/altyazi/kayma"))
            .timeout(Duration::from_secs(15))
            .json(&json!({ "video": video, "sub": sub, "delay": delay })),
    )
    .map(|_| ())
}

/// Altyazıları videonun sesine göre eşitletir. Sunucu sesi arka planda baştan
/// sona dinler; bu çağrı o ana kadarki en iyi sonucu döner. Yanıt:
/// {"durum": "dinleniyor"|"tamam"|"hata", "sonuclar": [{"sub", "srt"|null, "uymuyor"}]}
/// `konum`: şu an izlenen yer; henüz dinlenmediyse sunucu orayı öne alır.
/// `subs` boşsa yalnız dinleme başlar.
pub fn altyazi_esitle(stream: &str, video: &str, baslangic: f64, konum: Option<f64>, subs: &[(String, String)]) -> Result<Value> {
    let liste: Vec<Value> = subs.iter().take(12).map(|(k, srt)| json!({ "sub": k, "srt": srt })).collect();
    send(
        CLIENT
            .post(url("/api/altyazi/esitle2"))
            .timeout(Duration::from_secs(90))
            .json(&json!({ "url": stream, "video": video, "baslangic": baslangic.max(0.0), "konum": konum.map(|k| k.max(0.0)), "altyazilar": liste })),
    )
}

/// Türk yapımının (dizide o bölümün) resmî YouTube yayını; yoksa `None`.
pub fn yerli(p: &crate::catalog::Preview, bolum: Option<(u32, u32)>) -> Result<Option<crate::youtube::Video>> {
    let mut yol = format!(
        "/api/youtube/yerli?id={}&kind={}&stype={}&ad={}",
        urlencoding::encode(&p.id),
        p.kind.key(),
        urlencoding::encode(&p.stype),
        urlencoding::encode(&p.name)
    );
    if let Some((s, b)) = bolum {
        yol.push_str(&format!("&sezon={s}&bolum={b}"));
    }
    let v: Value = send(CLIENT.get(url(&yol)).timeout(Duration::from_secs(60)))?;
    serde_json::from_value(v.get("video").cloned().unwrap_or_default()).map_err(|e| e.to_string())
}

/// Hak sahibinin Türkçe YouTube kanalındaki tam bölüm ya da film
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ResmiVideo {
    pub id: String,
    pub ad: String,
    pub kanal: String,
    pub sezon: Option<u32>,
    pub bolum: Option<u32>,
    /// birkaç bölüm arka arkaya
    pub uzun: bool,
    /// Katalogdaki karşılığı (sezon, bölüm); bulunamadıysa yok
    pub kart: Option<(u32, u32)>,
}

impl ResmiVideo {
    pub fn etiket(&self) -> String {
        match (self.sezon, self.bolum) {
            (Some(s), Some(b)) if self.ad == format!("{b}. bölüm") => format!("S{s} B{b}"),
            (Some(s), Some(b)) => format!("S{s} B{b} · {}", self.ad),
            _ => self.ad.clone(),
        }
    }
}

/// Yapımın resmî kanallardaki Türkçe bölümleri; false: sunucu katalogdaki karşılıklarını hâlâ arıyor.
pub fn resmi_dublaj(id: &str, ad: &str, ad_tr: &str, dizi: bool, yil: u32) -> Result<(Vec<ResmiVideo>, bool)> {
    let v: Value = send(
        CLIENT
            .get(url(&format!(
                "/api/dublaj/resmi?id={}&dizi={}&yil={yil}&ad={}&ad_tr={}",
                urlencoding::encode(id),
                dizi as u8,
                urlencoding::encode(ad),
                urlencoding::encode(ad_tr)
            )))
            .timeout(Duration::from_secs(20)),
    )?;
    let l = serde_json::from_value(v.get("videolar").cloned().unwrap_or_default()).map_err(|e| e.to_string())?;
    Ok((l, v.get("eslesti").and_then(Value::as_bool).unwrap_or(true)))
}

/// YouTube videosunun oynatma bilgisi: sunucudan akan görüntü ve (varsa) ayrı ses.
pub struct YtAkis {
    pub video: String,
    pub ses: Option<String>,
    pub canli: bool,
}

/// YouTube videosunu oynatmaya hazırlar.
pub fn youtube_prepare(id: &str) -> Result<YtAkis> {
    let v = send(
        CLIENT
            .get(url(&format!("/api/youtube/hazirla/{}", urlencoding::encode(id))))
            .timeout(Duration::from_secs(90)),
    )?;
    let video = v.get("video").and_then(Value::as_str).ok_or("Sunucu akış adresi vermedi")?;
    Ok(YtAkis {
        video: abs_url(video),
        ses: v.get("audio").and_then(Value::as_str).map(abs_url),
        canli: v.get("canli").and_then(Value::as_bool).unwrap_or(false),
    })
}

// ------------------------------------------------------------ spor yayınları

/// Resmi ve ücretsiz bir yayın ya da maç kaydı
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Yayin {
    /// "canli" | "tam" (maçın tamamı) | "ozet" | "sayfa" (resmi sitede açılır)
    pub tur: String,
    pub ad: String,
    pub kanal: String,
    /// YouTube video kimliği
    pub yt: Option<String>,
    pub url: Option<String>,
    pub sure: Option<f64>,
    /// Yayın zamanı (unix, yaklaşık)
    pub an: Option<i64>,
}

fn yayinlar(v: Value, alan: &str) -> Result<Vec<Yayin>> {
    parse(v.get(alan).cloned().unwrap_or(Value::Array(vec![])))
}

/// Maçın canlı yayını ya da kaydı
pub fn spor_yayin(istek: Value) -> Result<Vec<Yayin>> {
    yayinlar(send(CLIENT.post(url("/api/spor/yayin")).timeout(Duration::from_secs(60)).json(&istek))?, "kaynaklar")
}

/// Şu an canlı yayındaki ücretsiz spor kanalları
pub fn spor_kanallar() -> Result<Vec<Yayin>> {
    yayinlar(send(CLIENT.get(url("/api/spor/kanallar")).timeout(Duration::from_secs(60)))?, "kanallar")
}

/// Takımın resmi kanallardaki maç kayıtları
pub fn spor_arsiv(takim: &str, spor: &str) -> Result<Vec<Yayin>> {
    let yol = format!("/api/spor/arsiv?takim={}&spor={}", urlencoding::encode(takim), urlencoding::encode(spor));
    yayinlar(send(CLIENT.get(url(&yol)).timeout(Duration::from_secs(60)))?, "videolar")
}

// ---------------------------------------------------------- birlikte izleme

pub fn birlikte_get(yol: &str) -> Result<Value> {
    get(&format!("/api/birlikte{yol}"))
}

pub fn birlikte_post(yol: &str, govde: Value) -> Result<Value> {
    post(&format!("/api/birlikte{yol}"), govde)
}

pub fn birlikte_put(yol: &str, govde: Value) -> Result<Value> {
    put(&format!("/api/birlikte{yol}"), govde)
}

pub fn describe(text: &str) -> Result<Vec<AiTitle>> {
    let v = send(
        CLIENT
            .post(url("/api/ai/describe"))
            .timeout(Duration::from_secs(90))
            .json(&json!({ "text": text })),
    )?;
    parse(v.get("results").cloned().unwrap_or(Value::Array(vec![])))
}

/// "Öneri yap": serbest metne göre öneriler. Sunucu bu ucu henüz bilmiyorsa
/// İsimsiz Anlatım ucuna öneri isteği olarak sorulur.
pub fn suggest(text: &str, profile: i64) -> Result<Vec<AiTitle>> {
    let r = send(
        CLIENT
            .post(url("/api/ai/suggest"))
            .timeout(Duration::from_secs(120))
            .json(&json!({ "text": text, "profile_id": profile })),
    );
    match r {
        Ok(v) => parse(v.get("results").cloned().unwrap_or(Value::Array(vec![]))),
        Err(e) if e.contains("404") || e.contains("405") || e == "Not Found" || e.contains("Method Not Allowed") => {
            describe(&format!("Bunu anlatmıyorum, öneri istiyorum. Bana şuna uygun, gerçekten var olan 10 yapım öner: {text}"))
        }
        Err(e) => Err(e),
    }
}

pub fn recommendations(profile: i64, refresh: bool) -> Result<Vec<RecRow>> {
    let v = send(
        CLIENT
            .get(url(&format!("/api/profiles/{profile}/recommendations?refresh={refresh}")))
            .timeout(Duration::from_secs(150)),
    )?;
    parse(v.get("rows").cloned().unwrap_or(Value::Array(vec![])))
}
