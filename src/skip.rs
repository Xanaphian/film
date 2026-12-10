//! İntro / özet / jenerik atlama aralıkları.
//! Anime için AniSkip (MAL kimliği Kitsu eşlemesinden). Diğerlerinde
//! oynatıcı, videonun bölüm (chapter) adlarından bulur.

use crate::http::get_json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    #[serde(deserialize_with = "crate::http::sabit::tek")]
    pub kind: crate::http::Sabit,
    pub start: f64,
    pub end: f64,
}

fn mal_id(kitsu: &str) -> Option<String> {
    let id = kitsu.trim_start_matches("kitsu:");
    let url = format!(
        "https://kitsu.io/api/edge/anime/{id}/mappings?filter[externalSite]=myanimelist/anime"
    );
    let v = get_json(&url).ok()?;
    v.get("data")?
        .as_array()?
        .iter()
        .find_map(|m| m.pointer("/attributes/externalId")?.as_str().map(str::to_string))
}

pub fn parse_aniskip(v: &Value) -> Vec<Segment> {
    v.get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let kind = match r.get("skipType")?.as_str()? {
                "op" | "mixed-op" => "op",
                "ed" | "mixed-ed" => "ed",
                "recap" => "recap",
                _ => return None,
            };
            let start = r.pointer("/interval/startTime")?.as_f64()?;
            let end = r.pointer("/interval/endTime")?.as_f64()?;
            (end > start + 3.0).then_some(Segment { kind, start, end })
        })
        .collect()
}

pub fn anime(kitsu: &str, episode: u32) -> Vec<Segment> {
    if crate::uzak::etkin() {
        return crate::uzak::cagir("atla/anime", json!({ "kitsu": kitsu, "episode": episode })).unwrap_or_default();
    }
    let Some(mal) = mal_id(kitsu) else { return vec![] };
    let url = format!(
        "https://api.aniskip.com/v2/skip-times/{mal}/{episode}?types[]=op&types[]=ed&types[]=recap&types[]=mixed-op&types[]=mixed-ed&episodeLength=0"
    );
    get_json(&url).map(|v| parse_aniskip(&v)).unwrap_or_default()
}

/// mpv'ye --script-opts ile verilecek biçim: "op:85.0-174.5,recap:0-60"
pub fn to_opt(segs: &[Segment]) -> Option<String> {
    if segs.is_empty() {
        return None;
    }
    let s: Vec<String> = segs.iter().map(|g| format!("{}:{:.1}-{:.1}", g.kind, g.start, g.end)).collect();
    Some(format!("--script-opts-append=torbank-skip={}", s.join(",")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_aniskip() {
        let v: Value = serde_json::from_str(
            r#"{"found":true,"results":[{"interval":{"startTime":84.5,"endTime":174.2},"skipType":"op"},{"interval":{"startTime":1300,"endTime":1390},"skipType":"ed"}]}"#,
        )
        .unwrap();
        let s = parse_aniskip(&v);
        assert_eq!(s.len(), 2);
        assert_eq!(to_opt(&s).unwrap(), "--script-opts-append=torbank-skip=op:84.5-174.2,ed:1300.0-1390.0");
    }
}
