//! Spor sekmesi: Türkiye'de en çok takip edilen futbol ve basketbol takımlarının
//! fikstürü, canlı skorları ve sonuçları.
//!
//! Veri kaynakları (anahtar gerektirmez):
//! - Futbol: ESPN'in herkese açık site API'si (site.web.api.espn.com). Süper Lig,
//!   UEFA kupaları ve hazırlık maçları dahil takımın bütün maçları.
//! - Basketbol: EuroLeague'in resmi API'si (api-live.euroleague.net). EuroLeague ve
//!   EuroCup maçları.
//!
//! Canlı yayın: korsan yayın yok. Her maçın yanında Türkiye'deki resmi yayıncı
//! gösterilir ve varsa resmi (ücretsiz ya da abonelikli) izleme sayfası açılır.//!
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
}

#[derive(Clone, Copy)]
pub(crate) enum Source {
    /// ESPN takım kimliği
    Espn(&'static str),
    /// EuroLeague API: (yarışma kodu E/U, kulüp kodu)
    Euroleague(&'static str, &'static str),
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
];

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
    map.iter().find(|(a, _)| *a == name).map(|(_, b)| b.to_string()).unwrap_or_else(|| name.to_string())
}

pub(crate) fn tr_competition(name: &str) -> String {
    let n = name.to_lowercase();
    let s = if n.contains("champions league") {
        "Şampiyonlar Ligi"
    } else if n.contains("europa league") {
        "Avrupa Ligi"
    } else if n.contains("conference league") {
        "Konferans Ligi"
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
    if n.contains("qualifying") {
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
        });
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
    };
    v.sort_by_key(|m| m.start);
    Ok(v)
}

