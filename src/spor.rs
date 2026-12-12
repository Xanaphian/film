//! Spor sekmesi: Türkiye'de en çok takip edilen futbol ve basketbol takımlarının
//! fikstürü, canlı skorları ve sonuçları.
//!
//! Veri kaynakları (anahtar gerektirmez):
//! - Futbol: ESPN'in herkese açık site API'si (site.web.api.espn.com). Süper Lig,
//!   UEFA kupaları ve hazırlık maçları dahil takımın bütün maçları.
//! - Milli takım: futbol ESPN'den; voleybol ve basketbol TheSportsDB'den.
//! - Formula 1 ve UFC: ESPN'in yarış / dövüş takvimi.
//! - Voleybol: TheSportsDB. Kadın kulüplerinin fikstürü orada olmadığından onlarda
//!   resmi kanallardaki maç arşivi gösterilir (server/spor_yayin.py).
//! - Basketbol: EuroLeague'in resmi API'si (api-live.euroleague.net). EuroLeague ve
//!   EuroCup maçları.
//!
//! Canlı yayın ve eski maçlar: korsan yayın yok. Resmi ve ücretsiz yayınlar (TRT
//! kanalları, resmi YouTube kanalları) uygulamanın içinde oynar; yalnız abonelikle
//! yayınlanan maçlarda resmi yayıncının sayfası açılır.
//!
//! Bu dosya yalnızca veriyi çeker (arayüz yok); sunucu çekirdeğine de derlenir.
//! Arayüz: sports.rs

use crate::http;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

/// Türkiye saati (2016'dan beri yaz/kış saati yok, sabit UTC+3)
pub(crate) const TR_OFFSET: i64 = 3 * 3600;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sport {
    Football,
    Basketball,
    Volleyball,
    Ufc,
    F1,
}

#[derive(Clone, Copy)]
pub(crate) enum Source {
    /// ESPN takım kimliği
    Espn(&'static str),
    /// EuroLeague API: (yarışma kodu E/U, kulüp kodu)
    Euroleague(&'static str, &'static str),
    /// TheSportsDB takım kimliği ve (varsa) fikstürü taranacak lig
    SportsDb(&'static str, Option<&'static str>),
    /// ESPN UFC takvimi: yalnız gecelerin ana maçları mı
    Ufc { ana: bool },
    /// ESPN Formula 1 takvimi: yarışlar (ve sprint) mı, sıralama turları mı
    F1 { yaris: bool },
    /// Fikstür kaynağı yok: yalnız resmi kanallardaki maç arşivi
    Arsiv,
}

pub(crate) struct Team {
    pub(crate) name: &'static str,
    pub(crate) sport: Sport,
    pub(crate) source: Source,
    pub(crate) crest: &'static str,
}

pub(crate) const TEAMS: &[Team] = &[
    Team { name: "Fenerbahçe", sport: Sport::Football, source: Source::Espn("436"), crest: "https://a.espncdn.com/i/teamlogos/soccer/500/436.png" },
    Team { name: "Galatasaray", sport: Sport::Football, source: Source::Espn("432"), crest: "https://a.espncdn.com/i/teamlogos/soccer/500/432.png" },
    Team { name: "Beşiktaş", sport: Sport::Football, source: Source::Espn("1895"), crest: "https://a.espncdn.com/i/teamlogos/soccer/500/1895.png" },
    Team { name: "Trabzonspor", sport: Sport::Football, source: Source::Espn("997"), crest: "https://a.espncdn.com/i/teamlogos/soccer/500/997.png" },
    Team { name: "Başakşehir", sport: Sport::Football, source: Source::Espn("7914"), crest: "https://a.espncdn.com/i/teamlogos/soccer/500/7914.png" },
    Team { name: "Göztepe", sport: Sport::Football, source: Source::Espn("789"), crest: "https://a.espncdn.com/i/teamlogos/soccer/500/789.png" },
    Team { name: "Samsunspor", sport: Sport::Football, source: Source::Espn("11429"), crest: "https://a.espncdn.com/i/teamlogos/soccer/500/11429.png" },
    Team {
        name: "Fenerbahçe Beko",
        sport: Sport::Basketball,
        source: Source::Euroleague("E", "ULK"),
        crest: "https://media-cdn.cortextech.io/1dU3kpCqReRp93/1BSdBWIjCiezrk/aa39750a-6203-49ee-a87d-edd0c6f0397d.png",
    },
    Team {
        name: "Anadolu Efes",
        sport: Sport::Basketball,
        source: Source::Euroleague("E", "IST"),
        crest: "https://media-cdn.cortextech.io/1dU3kpCqReRp93/1BSdBWIjCgOCxM/a844756c-a58d-4666-93b8-48f7337bc79d.png",
    },
    Team {
        name: "Beşiktaş Basketbol",
        sport: Sport::Basketball,
        source: Source::Euroleague("E", "BES"),
        crest: "https://media-cdn.cortextech.io/1dU3kpCqReRp93/1BSdBWIjHHNTU0/07707827-9461-400d-8acc-355150011194.png",
    },
    Team { name: "Türk Telekom", sport: Sport::Basketball, source: Source::Euroleague("U", "TTK"), crest: "https://media-cdn.incrowdsports.com/4ba35608-54ca-4800-a59c-f2571e6f8e13.png" },
    Team { name: "Bahçeşehir Koleji", sport: Sport::Basketball, source: Source::Euroleague("U", "BAH"), crest: "https://media-cdn.incrowdsports.com/1d3274d8-da86-4d21-9e97-6810ab88babe.png" },
    Team { name: "Tofaş", sport: Sport::Basketball, source: Source::Euroleague("U", "BUR"), crest: "https://media-cdn.cortextech.io/1dU3kpCqReRp93/1BSdBWIjChWbHH/72e5c4e0-abe1-43ce-bfb7-dcb025bb4adc.png" },
    // Yeni takımlar SONA eklenir: eski sürümler ve telefon bu listeyi sırasıyla sorar.
    Team { name: "Türkiye", sport: Sport::Football, source: Source::Espn("465"), crest: TR_BAYRAK },
    Team { name: "Türkiye Erkek", sport: Sport::Basketball, source: Source::SportsDb("136735", None), crest: TR_BAYRAK },
    Team { name: "Türkiye Kadın", sport: Sport::Basketball, source: Source::SportsDb("141535", None), crest: TR_BAYRAK },
    Team { name: "Türkiye Kadın", sport: Sport::Volleyball, source: Source::SportsDb("142111", None), crest: TR_BAYRAK },
    Team { name: "Türkiye Erkek", sport: Sport::Volleyball, source: Source::SportsDb("141993", None), crest: TR_BAYRAK },
    Team { name: "Fenerbahçe Medicana", sport: Sport::Volleyball, source: Source::Arsiv, crest: "https://a.espncdn.com/i/teamlogos/soccer/500/436.png" },
    Team { name: "VakıfBank", sport: Sport::Volleyball, source: Source::Arsiv, crest: "" },
    Team { name: "Eczacıbaşı", sport: Sport::Volleyball, source: Source::Arsiv, crest: "" },
    Team { name: "Galatasaray Daikin", sport: Sport::Volleyball, source: Source::Arsiv, crest: "https://a.espncdn.com/i/teamlogos/soccer/500/432.png" },
    Team { name: "Fenerbahçe Erkek", sport: Sport::Volleyball, source: Source::SportsDb("136619", Some("4543")), crest: "https://a.espncdn.com/i/teamlogos/soccer/500/436.png" },
    Team { name: "Galatasaray Erkek", sport: Sport::Volleyball, source: Source::SportsDb("136620", Some("4543")), crest: "https://a.espncdn.com/i/teamlogos/soccer/500/432.png" },
    Team { name: "Halkbank", sport: Sport::Volleyball, source: Source::SportsDb("136621", Some("4543")), crest: "https://r2.thesportsdb.com/images/media/team/badge/iycd3t1785529388.png" },
    Team { name: "Ana maçlar", sport: Sport::Ufc, source: Source::Ufc { ana: true }, crest: "https://a.espncdn.com/i/teamlogos/leagues/500/ufc.png" },
    Team { name: "Tüm dövüşler", sport: Sport::Ufc, source: Source::Ufc { ana: false }, crest: "https://a.espncdn.com/i/teamlogos/leagues/500/ufc.png" },
    Team { name: "Yarışlar", sport: Sport::F1, source: Source::F1 { yaris: true }, crest: "https://a.espncdn.com/i/teamlogos/leagues/500/f1.png" },
    Team { name: "Sıralama turları", sport: Sport::F1, source: Source::F1 { yaris: false }, crest: "https://a.espncdn.com/i/teamlogos/leagues/500/f1.png" },
];

const TR_BAYRAK: &str = "https://a.espncdn.com/i/teamlogos/countries/500/tur.png";

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum State {
    Pre,
    Live,
    Post,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Side {
    pub(crate) name: String,
    pub(crate) crest: Option<String>,
    pub(crate) score: Option<String>,
    pub(crate) winner: bool,
    /// Kaynaktaki (çoğunlukla İngilizce) ad: video aramada ikinci ad olarak kullanılır
    #[serde(default)]
    pub(crate) alt: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Match {
    pub(crate) id: String,
    /// Başlama zamanı (unix saniye, UTC)
    pub(crate) start: i64,
    pub(crate) competition: String,
    pub(crate) home: Side,
    pub(crate) away: Side,
    pub(crate) state: State,
    /// Canlıysa dakika / periyot, bittiyse "MS" gibi kısa durum
    pub(crate) detail: String,
    pub(crate) venue: Option<String>,
    /// İki taraflı olmayan etkinlik (Formula 1): satırın ortasında bu yazar
    #[serde(default)]
    pub(crate) title: Option<String>,
    /// Başlığın altındaki kısa not (ör. ilk üç)
    #[serde(default)]
    pub(crate) note: Option<String>,
}


// ----- zaman

pub(crate) fn now_unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Gün sayısından (1970-01-01'den beri) takvim tarihine
pub(crate) fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub(crate) fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// "2026-12-13T16:00Z", "2026-09-25T17:45:00Z" ve "2026-09-25T17:45:00" (UTC kabul edilir)
pub(crate) fn parse_utc(s: &str) -> Option<i64> {
    let s = s.trim().trim_end_matches('Z');
    let (date, time) = s.split_once('T')?;
    let mut dp = date.split('-');
    let y: i64 = dp.next()?.parse().ok()?;
    let mo: u32 = dp.next()?.parse().ok()?;
    let d: u32 = dp.next()?.parse().ok()?;
    let mut tp = time.split(':');
    let h: i64 = tp.next()?.parse().ok()?;
    let mi: i64 = tp.next().unwrap_or("0").parse().ok()?;
    let sec: i64 = tp.next().unwrap_or("0").split('.').next()?.parse().unwrap_or(0);
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + sec)
}

pub(crate) const DAYS: [&str; 7] = ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"];
pub(crate) const MONTHS: [&str; 12] = ["Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara"];

/// Türkiye saatine göre ("13 Ara Cmt", "19:00")
pub(crate) fn tr_date_time(ts: i64) -> (String, String) {
    let local = ts + TR_OFFSET;
    let days = local.div_euclid(86_400);
    let secs = local.rem_euclid(86_400);
    let (_, m, d) = civil_from_days(days);
    // 1970-01-01 Perşembe → Pazartesi=0 için +3
    let wd = (days + 3).rem_euclid(7) as usize;
    let today = (now_unix() + TR_OFFSET).div_euclid(86_400);
    let day = match days - today {
        0 => "Bugün".to_string(),
        1 => "Yarın".to_string(),
        -1 => "Dün".to_string(),
        _ => format!("{d} {} {}", MONTHS[(m - 1) as usize], DAYS[wd]),
    };
    (day, format!("{:02}:{:02}", secs / 3600, (secs % 3600) / 60))
}

/// EuroLeague sezon kodu: Temmuz'dan itibaren yeni sezon
pub(crate) fn euroleague_season(comp: &str) -> String {
    let (y, m, _) = civil_from_days((now_unix() + TR_OFFSET).div_euclid(86_400));
    let year = if m >= 7 { y } else { y - 1 };
    format!("{comp}{year}")
}

// ----- adlar

pub(crate) fn tr_team_name(name: &str) -> String {
    let map: &[(&str, &str)] = &[
        ("Fenerbahce", "Fenerbahçe"),
        ("Besiktas", "Beşiktaş"),
        ("Istanbul Basaksehir", "Başakşehir"),
        ("Goztepe", "Göztepe"),
        ("Genclerbirligi", "Gençlerbirliği"),
        ("Kasimpasa", "Kasımpaşa"),
        ("Eyupspor", "Eyüpspor"),
        ("Caykur Rizespor", "Çaykur Rizespor"),
        ("Erzurum BB", "Erzurumspor"),
        ("Gaziantep FK", "Gaziantep FK"),
        ("Fenerbahce Tarfin Istanbul", "Fenerbahçe Beko"),
        ("Anadolu Efes Istanbul", "Anadolu Efes"),
        ("Besiktas Fuzul Istanbul", "Beşiktaş"),
        ("Turk Telekom Ankara", "Türk Telekom"),
        ("Bahcesehir College Istanbul", "Bahçeşehir Koleji"),
        ("Tofas Bursa", "Tofaş"),
    ];
    map.iter().chain(ULKELER).find(|(a, _)| *a == name).map(|(_, b)| b.to_string()).unwrap_or_else(|| name.to_string())
}

/// Milli takımlar: kaynaktaki İngilizce ad → Türkçe ad
const ULKELER: &[(&str, &str)] = &[
    ("Turkey", "Türkiye"), ("Germany", "Almanya"), ("France", "Fransa"), ("Italy", "İtalya"), ("Spain", "İspanya"),
    ("England", "İngiltere"), ("Scotland", "İskoçya"), ("Wales", "Galler"), ("Ireland", "İrlanda"),
    ("Republic of Ireland", "İrlanda"), ("Northern Ireland", "Kuzey İrlanda"), ("Netherlands", "Hollanda"),
    ("Belgium", "Belçika"), ("Portugal", "Portekiz"), ("Switzerland", "İsviçre"), ("Austria", "Avusturya"),
    ("Poland", "Polonya"), ("Czechia", "Çekya"), ("Czech Republic", "Çekya"), ("Slovakia", "Slovakya"),
    ("Slovenia", "Slovenya"), ("Croatia", "Hırvatistan"), ("Serbia", "Sırbistan"), ("Montenegro", "Karadağ"),
    ("Bosnia-Herzegovina", "Bosna Hersek"), ("Bosnia and Herzegovina", "Bosna Hersek"), ("North Macedonia", "Kuzey Makedonya"),
    ("Albania", "Arnavutluk"), ("Kosovo", "Kosova"), ("Greece", "Yunanistan"), ("Bulgaria", "Bulgaristan"),
    ("Romania", "Romanya"), ("Hungary", "Macaristan"), ("Ukraine", "Ukrayna"), ("Georgia", "Gürcistan"),
    ("Armenia", "Ermenistan"), ("Azerbaijan", "Azerbaycan"), ("Kazakhstan", "Kazakistan"), ("Latvia", "Letonya"),
    ("Lithuania", "Litvanya"), ("Estonia", "Estonya"), ("Finland", "Finlandiya"), ("Sweden", "İsveç"),
    ("Norway", "Norveç"), ("Denmark", "Danimarka"), ("Iceland", "İzlanda"), ("Luxembourg", "Lüksemburg"),
    ("Faroe Islands", "Faroe Adaları"), ("Cyprus", "Güney Kıbrıs"), ("Israel", "İsrail"), ("Russia", "Rusya"),
    ("United States", "ABD"), ("USA", "ABD"), ("Canada", "Kanada"), ("Mexico", "Meksika"), ("Brazil", "Brezilya"),
    ("Argentina", "Arjantin"), ("Colombia", "Kolombiya"), ("Chile", "Şili"), ("Japan", "Japonya"), ("China", "Çin"),
    ("South Korea", "Güney Kore"), ("Korea Republic", "Güney Kore"), ("Thailand", "Tayland"), ("Australia", "Avustralya"),
    ("New Zealand", "Yeni Zelanda"), ("Dominican Republic", "Dominik Cumhuriyeti"), ("Cuba", "Küba"), ("Iran", "İran"),
    ("Egypt", "Mısır"), ("Morocco", "Fas"), ("Tunisia", "Tunus"), ("Algeria", "Cezayir"), ("Cameroon", "Kamerun"),
    ("Ivory Coast", "Fildişi Sahili"), ("Saudi Arabia", "Suudi Arabistan"), ("Qatar", "Katar"),
];

pub(crate) fn tr_competition(name: &str) -> String {
    let n = name.to_lowercase();
    let s = if n.contains("champions league") {
        "Şampiyonlar Ligi"
    } else if n.contains("europa league") {
        "Avrupa Ligi"
    } else if n.contains("conference league") {
        "Konferans Ligi"
    } else if n.contains("nations league") {
        "Uluslar Ligi"
    } else if n.contains("world cup") {
        "Dünya Kupası"
    } else if n.contains("european championship") {
        "Avrupa Şampiyonası"
    } else if n.contains("super cup") {
        "Süper Kupa"
    } else if n.contains("turkish cup") || n.contains("türkiye kupası") {
        "Türkiye Kupası"
    } else if n.contains("super lig") {
        "Süper Lig"
    } else if n.contains("friendly") {
        "Hazırlık maçı"
    } else {
        return name.to_string();
    };
    let mut out = s.to_string();
    if n.contains("qualifying") || n.contains("qualifier") {
        out.push_str(" · Eleme");
    }
    out
}

/// Türkiye'deki resmi yayıncı (2026-27 sezonu) ve varsa resmi izleme sayfası
pub(crate) fn broadcaster(competition: &str) -> Option<(&'static str, Option<&'static str>)> {
    let c = competition;
    if c.starts_with("Süper Lig") {
        Some(("beIN SPORTS · abonelikli", Some("https://www.beinconnect.com.tr")))
    } else if c.starts_with("Şampiyonlar Ligi") || c.starts_with("Avrupa Ligi") || c.starts_with("Konferans Ligi") {
        Some(("TRT 1 / TRT Spor · şifresiz, tabii'de ücretsiz", Some("https://www.tabii.com")))
    } else if c.starts_with("Türkiye Kupası") || c.starts_with("Süper Kupa") {
        Some(("A Spor / ATV · şifresiz", Some("https://www.aspor.com.tr/canli-yayin")))
    } else if c.starts_with("EuroLeague") || c.starts_with("EuroCup") {
        Some(("S Sport / S Sport Plus · abonelikli", Some("https://www.ssportplus.com")))
    } else if c.starts_with("UFC") {
        Some(("S Sport / S Sport Plus · abonelikli", Some("https://www.ssportplus.com")))
    } else if c.starts_with("Formula 1") {
        Some(("beIN SPORTS · abonelikli", Some("https://www.beinconnect.com.tr")))
    } else if c.starts_with("Uluslar Ligi") {
        Some(("ATV / A Spor · şifresiz", Some("https://www.atv.com.tr/canli-yayin")))
    } else if c.starts_with("Voleybol") {
        Some(("TRT Spor Yıldız / TVF Voleybol TV · şifresiz", Some("https://www.youtube.com/@trtsporyildiz/live")))
    } else {
        None
    }
}

// ----- veri

pub(crate) fn str_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Object(_) => v.get("displayValue").and_then(str_of),
        _ => None,
    }
}

pub(crate) fn espn_events(url: &str) -> http::Result<Vec<Match>> {
    Ok(espn_parse(&http::get_json(url)?))
}

pub(crate) fn espn_parse(j: &Value) -> Vec<Match> {
    let mut out = Vec::new();
    for e in j["events"].as_array().into_iter().flatten() {
        let Some(c) = e["competitions"].get(0) else { continue };
        let Some(start) = e["date"].as_str().and_then(parse_utc) else { continue };
        let st = &c["status"]["type"];
        let state = match st["state"].as_str() {
            Some("in") => State::Live,
            Some("post") => State::Post,
            _ => State::Pre,
        };
        let detail = match state {
            State::Live => {
                let d = st["shortDetail"].as_str().unwrap_or("");
                if d.eq_ignore_ascii_case("HT") { "Devre arası".to_string() } else { d.to_string() }
            }
            State::Post => match st["shortDetail"].as_str().unwrap_or("") {
                "FT" => "MS".to_string(),
                "AET" => "Uzatmalar".to_string(),
                d if d.contains("Pen") => "Penaltılar".to_string(),
                "Postponed" => "Ertelendi".to_string(),
                "Canceled" => "İptal".to_string(),
                d => d.to_string(),
            },
            State::Pre => {
                if st["name"].as_str() == Some("STATUS_POSTPONED") { "Ertelendi".to_string() } else { String::new() }
            }
        };
        let side = |ha: &str| -> Option<Side> {
            let comp = c["competitors"].as_array()?.iter().find(|x| x["homeAway"].as_str() == Some(ha))?;
            let team = &comp["team"];
            Some(Side {
                name: tr_team_name(team["displayName"].as_str().unwrap_or("?")),
                crest: team["logos"].get(0).and_then(|l| l["href"].as_str()).or(team["logo"].as_str()).map(String::from),
                score: if state == State::Pre { None } else { str_of(&comp["score"]) },
                winner: comp["winner"].as_bool().unwrap_or(false),
                alt: team["displayName"].as_str().map(String::from),
            })
        };
        let (Some(home), Some(away)) = (side("home"), side("away")) else { continue };
        out.push(Match {
            id: e["id"].as_str().unwrap_or_default().to_string(),
            start,
            competition: tr_competition(e["league"]["name"].as_str().unwrap_or("")),
            home,
            away,
            state,
            detail,
            venue: c["venue"]["fullName"].as_str().map(String::from),
            title: None,
            note: None,
        });
    }
    out
}

pub(crate) fn fetch_espn(id: &str) -> http::Result<Vec<Match>> {
    let base = format!("https://site.web.api.espn.com/apis/site/v2/sports/soccer/all/teams/{id}/schedule");
    let past = espn_events(&base);
    let next = espn_events(&format!("{base}?fixture=true"));
    if let (Err(a), Err(_)) = (&past, &next) {
        return Err(a.clone());
    }
    let mut seen = HashSet::new();
    let mut all = Vec::new();
    // Önce fikstür: canlı maç orada daha güncel
    for m in next.unwrap_or_default().into_iter().chain(past.unwrap_or_default()) {
        if seen.insert(m.id.clone()) {
            all.push(m);
        }
    }
    Ok(all)
}

pub(crate) fn fetch_euroleague(comp: &str, code: &str) -> http::Result<Vec<Match>> {
    let season = euroleague_season(comp);
    let url = format!("https://api-live.euroleague.net/v2/competitions/{comp}/seasons/{season}/games?teamCode={code}&format=json");
    let resp = http::CLIENT.get(&url).header("Accept", "application/json").send().map_err(|e| format!("EuroLeague: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("EuroLeague: HTTP {}", resp.status()));
    }
    let j: Value = resp.json().map_err(|e| format!("EuroLeague: JSON hatası: {e}"))?;
    Ok(euroleague_parse(&j, comp, now_unix()))
}

pub(crate) fn euroleague_parse(j: &Value, comp: &str, now: i64) -> Vec<Match> {
    let comp_name = if comp == "E" { "EuroLeague" } else { "EuroCup" };
    let mut out = Vec::new();
    for g in j["data"].as_array().into_iter().flatten() {
        let Some(start) = g["utcDate"].as_str().and_then(parse_utc) else { continue };
        let played = g["played"].as_bool().unwrap_or(false);
        let hs = g["local"]["score"].as_i64().unwrap_or(0);
        let as_ = g["road"]["score"].as_i64().unwrap_or(0);
        // API canlı durumu ayrıca vermiyor: başlamış ama bitmemiş maç canlı sayılır
        let state = if played {
            State::Post
        } else if now >= start && now < start + 3 * 3600 {
            State::Live
        } else {
            State::Pre
        };
        let side = |k: &str, score: i64, other: i64| -> Side {
            let club = &g[k]["club"];
            Side {
                name: tr_team_name(club["name"].as_str().unwrap_or("?")),
                crest: club["images"]["crest"].as_str().map(String::from),
                score: if state == State::Pre { None } else { Some(score.to_string()) },
                winner: state == State::Post && score > other,
                alt: club["name"].as_str().map(String::from),
            }
        };
        let round = g["roundAlias"].as_str().unwrap_or("").replace("Round", "Hafta");
        out.push(Match {
            id: g["identifier"].as_str().unwrap_or_default().to_string(),
            start,
            competition: if round.is_empty() { comp_name.to_string() } else { format!("{comp_name} · {round}") },
            home: side("local", hs, as_),
            away: side("road", as_, hs),
            state,
            detail: match state {
                State::Post => "MS".into(),
                State::Live => "Canlı".into(),
                State::Pre => String::new(),
            },
            venue: g["venue"]["name"].as_str().map(title_case),
            title: None,
            note: None,
        });
    }
    out
}

// ----- TheSportsDB (voleybol ve milli basketbol)

/// Ücretsiz anahtarın dakikalık istek sınırı düşük: yanıtlar 10 dk saklanır,
/// sınıra takılınca eldeki eski yanıt kullanılır.
fn sportsdb(yol: &str) -> http::Result<Value> {
    use once_cell::sync::Lazy;
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static BELLEK: Lazy<Mutex<HashMap<String, (Instant, Value)>>> = Lazy::new(|| Mutex::new(HashMap::new()));
    let eski = BELLEK.lock().ok().and_then(|m| m.get(yol).cloned());
    if let Some((t, v)) = &eski {
        if t.elapsed() < Duration::from_secs(600) {
            return Ok(v.clone());
        }
    }
    match http::get_json(&format!("https://www.thesportsdb.com/api/v1/json/123/{yol}")) {
        Ok(v) => {
            if let Ok(mut m) = BELLEK.lock() {
                m.insert(yol.to_string(), (Instant::now(), v.clone()));
            }
            Ok(v)
        }
        Err(e) => eski.map(|(_, v)| v).ok_or(e),
    }
}

fn fetch_sportsdb(id: &str, lig: Option<&str>) -> http::Result<Vec<Match>> {
    let sonraki = sportsdb(&format!("eventsnext.php?id={id}"));
    let onceki = sportsdb(&format!("eventslast.php?id={id}"));
    if let (Err(a), Err(_)) = (&sonraki, &onceki) {
        return Err(a.clone());
    }
    let mut hepsi: Vec<Value> = Vec::new();
    for (v, k) in [(sonraki, "events"), (onceki, "results")] {
        hepsi.extend(v.ok().and_then(|v| v[k].as_array().cloned()).unwrap_or_default());
    }
    if let Some(lig) = lig {
        let (y, m, _) = civil_from_days((now_unix() + TR_OFFSET).div_euclid(86_400));
        let y = if m >= 7 { y } else { y - 1 };
        if let Ok(v) = sportsdb(&format!("eventsseason.php?id={lig}&s={y}-{}", y + 1)) {
            hepsi.extend(v["events"].as_array().cloned().unwrap_or_default());
        }
    }
    Ok(sportsdb_parse(&hepsi, id, now_unix()))
}

pub(crate) fn sportsdb_parse(olaylar: &[Value], id: &str, now: i64) -> Vec<Match> {
    let mut gorulen = HashSet::new();
    let mut out = Vec::new();
    for e in olaylar {
        if e["idHomeTeam"].as_str() != Some(id) && e["idAwayTeam"].as_str() != Some(id) {
            continue;
        }
        let Some(start) = e["strTimestamp"].as_str().and_then(parse_utc) else { continue };
        let kimlik = e["idEvent"].as_str().unwrap_or_default().to_string();
        if !gorulen.insert(kimlik.clone()) {
            continue;
        }
        let (hs, as_) = (str_of(&e["intHomeScore"]), str_of(&e["intAwayScore"]));
        let gecen = now - start;
        let durum = e["strStatus"].as_str().unwrap_or("");
        let bitti = matches!(durum, "FT" | "AOT" | "AET" | "Match Finished") || (hs.is_some() && gecen > 3 * 3600);
        let state = if bitti || gecen >= 3 * 3600 {
            State::Post
        } else if gecen >= 0 {
            State::Live
        } else {
            State::Pre
        };
        let sayi = |s: &Option<String>| s.as_deref().and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
        let (h, a) = (sayi(&hs), sayi(&as_));
        let side = |k: &str, skor: &Option<String>, kazandi: bool| {
            let ham = e[format!("str{k}Team")].as_str().unwrap_or("?");
            let ad = ham.trim_end_matches(" Women").trim_end_matches(" Volleyball").trim_end_matches(" Basketball");
            Side {
                name: tr_team_name(ad),
                crest: e[format!("str{k}TeamBadge")].as_str().filter(|s| !s.is_empty()).map(String::from),
                score: if state == State::Pre { None } else { skor.clone() },
                winner: state == State::Post && kazandi,
                alt: Some(ad.to_string()),
            }
        };
        out.push(Match {
            id: kimlik,
            start,
            competition: sportsdb_lig(e["strSport"].as_str().unwrap_or(""), e["strLeague"].as_str().unwrap_or("")),
            home: side("Home", &hs, h > a),
            away: side("Away", &as_, a > h),
            state,
            detail: match state {
                State::Post => "MS".into(),
                State::Live => "Canlı".into(),
                State::Pre => String::new(),
            },
            venue: e["strVenue"].as_str().filter(|s| !s.is_empty()).map(String::from),
            title: None,
            note: None,
        });
    }
    out
}

fn sportsdb_lig(spor: &str, lig: &str) -> String {
    let l = lig.to_lowercase();
    let kadin = l.contains("women");
    let ad = if l.contains("nations league") {
        "Milletler Ligi"
    } else if l.contains("turkish volleyball") {
        "Efeler Ligi"
    } else if l.contains("european volleyball") || l.contains("eurobasket") {
        "Avrupa Şampiyonası"
    } else if l.contains("world") {
        "Dünya Şampiyonası"
    } else {
        lig
    };
    let spor = if spor == "Basketball" { "Basketbol" } else { "Voleybol" };
    format!("{spor} · {ad}{}", if kadin { " · Kadınlar" } else { "" })
}

// ----- UFC ve Formula 1 (ESPN)

fn espn_tarih(ts: i64) -> String {
    let (y, m, d) = civil_from_days(ts.div_euclid(86_400));
    format!("{y}{m:02}{d:02}")
}

fn espn_durum(c: &Value) -> State {
    match c["status"]["type"]["state"].as_str() {
        Some("in") => State::Live,
        Some("post") => State::Post,
        _ => State::Pre,
    }
}

fn siklet(ad: &str) -> &str {
    let l = ad.to_lowercase();
    for (en, tr) in [
        ("light heavyweight", "Yarı ağır sıklet"), ("heavyweight", "Ağır sıklet"), ("middleweight", "Orta sıklet"),
        ("welterweight", "Yarı orta sıklet"), ("lightweight", "Hafif sıklet"), ("featherweight", "Tüy sıklet"),
        ("bantamweight", "Horoz sıklet"), ("flyweight", "Sinek sıklet"), ("strawweight", "Saman sıklet"),
    ] {
        if l.contains(en) {
            return tr;
        }
    }
    ad
}

fn fetch_ufc(ana: bool) -> http::Result<Vec<Match>> {
    const GUN: i64 = 86_400;
    let now = now_unix();
    // ESPN bir yıldan uzun aralığı reddeder; bütün dövüşler uzun liste: yalnız yakın geceler
    let (geri, ileri) = if ana { (240, 120) } else { (60, 30) };
    let url = format!(
        "https://site.web.api.espn.com/apis/site/v2/sports/mma/ufc/scoreboard?limit=200&dates={}-{}",
        espn_tarih(now - geri * GUN),
        espn_tarih(now + ileri * GUN)
    );
    Ok(ufc_parse(&http::get_json(&url)?, ana))
}

pub(crate) fn ufc_parse(j: &Value, ana: bool) -> Vec<Match> {
    let mut out = Vec::new();
    for e in j["events"].as_array().into_iter().flatten() {
        let gece = e["name"].as_str().unwrap_or("UFC").split(':').next().unwrap_or("UFC").trim();
        let dovusler = e["competitions"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        // ESPN ana maçı en sona koyar
        let secilen: Vec<&Value> = if ana { dovusler.last().into_iter().collect() } else { dovusler.iter().rev().collect() };
        for c in secilen {
            let Some(start) = c["date"].as_str().and_then(parse_utc) else { continue };
            let state = espn_durum(c);
            let side = |sira: i64| -> Option<Side> {
                let l = c["competitors"].as_array()?;
                let k = l.iter().find(|x| x["order"].as_i64() == Some(sira))?;
                let ad = k["athlete"]["displayName"].as_str()?;
                Some(Side {
                    name: ad.to_string(),
                    crest: k["athlete"]["flag"]["href"].as_str().map(String::from),
                    score: None,
                    winner: k["winner"].as_bool().unwrap_or(false),
                    alt: None,
                })
            };
            let (Some(home), Some(away)) = (side(1), side(2)) else { continue };
            out.push(Match {
                id: c["id"].as_str().unwrap_or_default().to_string(),
                start,
                competition: format!("{gece} · {}", siklet(c["type"]["abbreviation"].as_str().unwrap_or(""))),
                home,
                away,
                state,
                detail: match state {
                    State::Live => format!("{}. raunt", c["status"]["period"].as_i64().unwrap_or(1).max(1)),
                    State::Post => match c["status"]["type"]["name"].as_str() {
                        Some("STATUS_CANCELED") => "İptal".into(),
                        _ => "Bitti".into(),
                    },
                    State::Pre => String::new(),
                },
                venue: c["venue"]["fullName"].as_str().map(String::from),
                title: None,
                note: None,
            });
        }
    }
    out
}

/// ESPN yarış adlarının başına sponsor ekler ("Qatar Airways Qatar Grand Prix")
const GPLER: &[(&str, &str)] = &[
    ("Abu Dhabi", "Abu Dabi"), ("Qatar", "Katar"), ("Las Vegas", "Las Vegas"), ("São Paulo", "São Paulo"),
    ("Sao Paulo", "São Paulo"), ("Mexico City", "Meksika"), ("United States", "ABD"), ("Singapore", "Singapur"),
    ("Azerbaijan", "Azerbaycan"), ("Spanish", "İspanya"), ("Spain", "İspanya"), ("Madrid", "Madrid"), ("Italian", "İtalya"),
    ("Dutch", "Hollanda"), ("Hungarian", "Macaristan"), ("Belgian", "Belçika"), ("British", "Britanya"),
    ("Austrian", "Avusturya"), ("Barcelona-Catalunya", "Barselona"), ("Barcelona", "Barselona"), ("Monaco", "Monako"),
    ("Canadian", "Kanada"), ("Miami", "Miami"), ("Emilia Romagna", "Emilia Romagna"), ("Saudi Arabian", "Suudi Arabistan"),
    ("Bahrain", "Bahreyn"), ("Japanese", "Japonya"), ("Chinese", "Çin"), ("Australian", "Avustralya"), ("Turkish", "Türkiye"),
    ("Portuguese", "Portekiz"),
];

fn fetch_f1(yaris: bool) -> http::Result<Vec<Match>> {
    let (y, m, _) = civil_from_days((now_unix() + TR_OFFSET).div_euclid(86_400));
    // sezon arasında hem biten hem de yaklaşan sezon
    let yillar: &[i64] = match m {
        11 | 12 => &[0, 1],
        1..=3 => &[-1, 0],
        _ => &[0],
    };
    let mut out = Vec::new();
    let mut hata = None;
    for k in yillar {
        match http::get_json(&format!("https://site.web.api.espn.com/apis/site/v2/sports/racing/f1/scoreboard?limit=100&dates={}", y + k)) {
            Ok(j) => out.extend(f1_parse(&j, yaris)),
            Err(e) => hata = Some(e),
        }
    }
    match hata {
        Some(e) if out.is_empty() => Err(e),
        _ => Ok(out),
    }
}

pub(crate) fn f1_parse(j: &Value, yaris: bool) -> Vec<Match> {
    let mut out = Vec::new();
    for e in j["events"].as_array().into_iter().flatten() {
        let ham = e["name"].as_str().unwrap_or("Grand Prix");
        let gp = GPLER.iter().filter_map(|(en, tr)| ham.rfind(en).map(|i| (i, *en, *tr))).max_by_key(|x| (x.0, x.1.len()));
        let (en, tr) = gp.map(|(_, en, tr)| (en.to_string(), tr.to_string())).unwrap_or_else(|| {
            let a = ham.trim_end_matches(" Grand Prix").to_string();
            (a.clone(), a)
        });
        for c in e["competitions"].as_array().into_iter().flatten() {
            let (tur, tur_en) = match (yaris, c["type"]["abbreviation"].as_str().unwrap_or("")) {
                (true, "Race") => ("Yarış", "Race"),
                (true, "SR" | "Sprint") => ("Sprint", "Sprint"),
                (false, "Qual") => ("Sıralama turları", "Qualifying"),
                (false, "SS" | "SQ") => ("Sprint sıralaması", "Sprint Qualifying"),
                _ => continue,
            };
            let Some(start) = c["date"].as_str().and_then(parse_utc) else { continue };
            let state = espn_durum(c);
            let mut pilotlar: Vec<(i64, &str, Option<&str>)> = c["competitors"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| Some((x["order"].as_i64()?, x["athlete"]["displayName"].as_str()?, x["athlete"]["flag"]["href"].as_str())))
                .collect();
            pilotlar.sort_by_key(|p| p.0);
            let ilk_uc = pilotlar.iter().take(3).map(|(s, a, _)| format!("{s}. {a}")).collect::<Vec<_>>().join("   ");
            out.push(Match {
                id: c["id"].as_str().unwrap_or_default().to_string(),
                start,
                competition: "Formula 1".into(),
                home: Side { name: format!("{tr} GP"), crest: None, score: None, winner: false, alt: Some(format!("{en} Grand Prix")) },
                // video aramada hangi bölümün istendiği
                away: Side { name: tur.into(), crest: None, score: None, winner: false, alt: Some(tur_en.into()) },
                state,
                detail: match state {
                    State::Live => format!("{}. tur", c["status"]["period"].as_i64().unwrap_or(0)),
                    State::Post => "Bitti".into(),
                    State::Pre => String::new(),
                },
                venue: e["circuit"]["fullName"].as_str().map(String::from),
                title: Some(format!("{tr} Grand Prix · {tur}")),
                note: (state != State::Pre && !ilk_uc.is_empty()).then_some(ilk_uc),
            });
        }
    }
    out
}

pub(crate) fn title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Bir takımın maçları (TEAMS dizinindeki sırasıyla). Uygulamada sunucu
/// çekirdeğinden gelir: kaynak siteler değişince yalnızca sunucu güncellenir.
pub(crate) fn fetch_idx(idx: usize) -> http::Result<Vec<Match>> {
    if crate::uzak::etkin() {
        return crate::uzak::cagir("spor/takim", json!({ "idx": idx }));
    }
    let team = TEAMS.get(idx).ok_or("Bilinmeyen takım")?;
    fetch(team)
}

pub(crate) fn fetch(team: &Team) -> http::Result<Vec<Match>> {
    let mut v = match team.source {
        Source::Espn(id) => fetch_espn(id)?,
        Source::Euroleague(c, code) => fetch_euroleague(c, code)?,
        Source::SportsDb(id, lig) => fetch_sportsdb(id, lig)?,
        Source::Ufc { ana } => fetch_ufc(ana)?,
        Source::F1 { yaris } => fetch_f1(yaris)?,
        Source::Arsiv => vec![],
    };
    v.sort_by_key(|m| m.start);
    Ok(v)
}

