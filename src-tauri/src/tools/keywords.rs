//! Keyword research: free autocomplete ideas + optional paid metrics
//! (DataForSEO Google Ads volume/CPC, keyword difficulty; Yandex Wordstat).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use super::onpage::lower_lang;
use super::{dfs, suggest};
use crate::locations::country;
use crate::settings::Settings;

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ResearchRequest {
    pub seed: String,
    pub country: String,
    pub language: String,
    /// Autocomplete engines to ask: google, bing, yandex.
    pub suggest_engines: Vec<String>,
    /// Also ask "seed a", "seed b", ... for many more ideas.
    pub expand: bool,
    /// DataForSEO keywords_for_keywords ideas (paid).
    pub dfs_ideas: bool,
    /// DataForSEO volume, CPC, competition and difficulty (paid).
    pub dfs_metrics: bool,
    /// Yandex Wordstat top requests (needs Yandex API key).
    pub wordstat: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Idea {
    pub keyword: String,
    pub sources: Vec<String>,
    pub volume: Option<i64>,
    pub cpc: Option<f64>,
    pub competition: Option<String>,
    pub competition_index: Option<i64>,
    pub difficulty: Option<i64>,
    /// Yandex Wordstat monthly count.
    pub yandex_count: Option<i64>,
    /// Last 12 months of Google volume, oldest first.
    pub trend: Vec<i64>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct ResearchResult {
    pub ideas: Vec<Idea>,
    pub warnings: Vec<String>,
}

struct Collector {
    lang: String,
    map: BTreeMap<String, Idea>,
}

impl Collector {
    fn add(&mut self, kw: &str, source: &str) -> &mut Idea {
        let key = lower_lang(kw.trim(), &self.lang);
        let e = self.map.entry(key.clone()).or_insert_with(|| Idea { keyword: key, ..Default::default() });
        if !e.sources.iter().any(|s| s == source) {
            e.sources.push(source.to_string());
        }
        e
    }
}

fn progress(app: &AppHandle, msg: String) {
    let _ = app.emit("kw-progress", msg);
}

fn fill_from_ads(e: &mut Idea, it: &Value) {
    e.volume = it["search_volume"].as_i64().or(e.volume);
    e.cpc = it["cpc"].as_f64().or(e.cpc);
    if let Some(c) = it["competition"].as_str() {
        e.competition = Some(c.to_string());
    }
    e.competition_index = it["competition_index"].as_i64().or(e.competition_index);
    if let Some(ms) = it["monthly_searches"].as_array() {
        // API returns newest first.
        let mut t: Vec<i64> = ms.iter().take(12).filter_map(|m| m["search_volume"].as_i64()).collect();
        t.reverse();
        e.trend = t;
    }
}

fn apply_google_ads(c: &mut Collector, items: &Value, source: &str) {
    for it in items.as_array().into_iter().flatten() {
        if let Some(kw) = it["keyword"].as_str() {
            fill_from_ads(c.add(kw, source), it);
        }
    }
}

pub async fn research(app: &AppHandle, s: &Settings, req: ResearchRequest) -> Result<ResearchResult, String> {
    let c = country(&req.country);
    let lang = if req.language.is_empty() { c.default_lang.to_string() } else { req.language.clone() };
    let seed = lower_lang(req.seed.trim(), &lang);
    if seed.is_empty() {
        return Err("Anahtar kelime boş".into());
    }
    let mut col = Collector { lang: lang.clone(), map: BTreeMap::new() };
    let mut warnings = vec![];
    col.add(&seed, "seed");

    // 1) Free autocomplete.
    let mut queries = vec![seed.clone()];
    if req.expand {
        queries.extend(suggest::expansion_letters(&lang).into_iter().map(|l| format!("{seed} {l}")));
    }
    for engine in &req.suggest_engines {
        let mut failed = 0;
        for (i, q) in queries.iter().enumerate() {
            progress(app, format!("{engine} öneri {}/{}", i + 1, queries.len()));
            match suggest::fetch(engine, q, c.code, &lang).await {
                Ok(list) => {
                    for kw in list {
                        col.add(&kw, engine);
                    }
                }
                Err(_) => failed += 1,
            }
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        }
        if failed > 0 {
            warnings.push(format!("{engine}: {failed}/{} öneri isteği başarısız", queries.len()));
        }
    }

    // 2) Paid: DataForSEO keyword ideas.
    let location = c.name;
    if req.dfs_ideas {
        progress(app, "DataForSEO fikirleri".into());
        match dfs::post(
            s,
            "/v3/keywords_data/google_ads/keywords_for_keywords/live",
            json!({ "keywords": [seed], "location_name": location, "language_code": lang, "sort_by": "search_volume" }),
        )
        .await
        {
            Ok(items) => apply_google_ads(&mut col, &items, "google-ads"),
            Err(e) => warnings.push(e),
        }
    }

    // 3) Yandex Wordstat.
    if req.wordstat {
        progress(app, "Yandex Wordstat".into());
        match wordstat_top(s, &seed, c.yandex_region).await {
            Ok(rows) => {
                for (kw, n) in rows {
                    col.add(&kw, "wordstat").yandex_count = Some(n);
                }
            }
            Err(e) => warnings.push(e),
        }
    }

    // 4) Paid metrics for everything collected (max 1000 keywords).
    if req.dfs_metrics {
        let need: Vec<String> = col
            .map
            .values()
            .filter(|i| i.volume.is_none())
            .map(|i| i.keyword.clone())
            .filter(|k| k.chars().count() <= 80 && k.split_whitespace().count() <= 10)
            .take(1000)
            .collect();
        if !need.is_empty() {
            progress(app, format!("Arama hacmi ({} kelime)", need.len()));
            match dfs::post(
                s,
                "/v3/keywords_data/google_ads/search_volume/live",
                json!({ "keywords": need, "location_name": location, "language_code": lang }),
            )
            .await
            {
                Ok(items) => {
                    for it in items.as_array().into_iter().flatten() {
                        if let Some(e) = it["keyword"].as_str().and_then(|kw| col.map.get_mut(&lower_lang(kw, &lang))) {
                            fill_from_ads(e, it);
                        }
                    }
                }
                Err(e) => warnings.push(e),
            }
        }
        let all: Vec<String> = col.map.keys().take(1000).cloned().collect();
        progress(app, format!("Zorluk ({} kelime)", all.len()));
        match dfs::post(
            s,
            "/v3/dataforseo_labs/google/bulk_keyword_difficulty/live",
            json!({ "keywords": all, "location_name": location, "language_code": lang }),
        )
        .await
        {
            Ok(result) => {
                for it in result[0]["items"].as_array().into_iter().flatten() {
                    if let (Some(kw), Some(d)) = (it["keyword"].as_str(), it["keyword_difficulty"].as_i64()) {
                        if let Some(e) = col.map.get_mut(&lower_lang(kw, &lang)) {
                            e.difficulty = Some(d);
                        }
                    }
                }
            }
            Err(e) => warnings.push(e),
        }
    }

    let mut ideas: Vec<Idea> = col.map.into_values().collect();
    ideas.sort_by(|a, b| {
        b.volume.unwrap_or(-1).cmp(&a.volume.unwrap_or(-1))
            .then(b.yandex_count.unwrap_or(-1).cmp(&a.yandex_count.unwrap_or(-1)))
            .then(b.sources.len().cmp(&a.sources.len()))
            .then(a.keyword.cmp(&b.keyword))
    });
    progress(app, String::new());
    Ok(ResearchResult { ideas, warnings })
}

/// Yandex Wordstat "top requests" for a phrase: (phrase, monthly count).
pub async fn wordstat_top(s: &Settings, phrase: &str, region: Option<u32>) -> Result<Vec<(String, i64)>, String> {
    if s.yandex_api_key.is_empty() || s.yandex_folder_id.is_empty() {
        return Err("Wordstat için Ayarlar'a Yandex API anahtarı ve klasör kimliği girilmeli".into());
    }
    let mut body = json!({ "phrase": phrase, "numPhrases": "300", "folderId": s.yandex_folder_id });
    if let Some(r) = region {
        body["regions"] = json!([r.to_string()]);
    }
    let resp = super::http()
        .post("https://searchapi.api.cloud.yandex.net/v2/wordstat/topRequests")
        .header("Authorization", format!("Api-Key {}", s.yandex_api_key))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Wordstat bağlantı hatası: {e}"))?;
    let ok = resp.status().is_success();
    let v: Value = resp.json().await.map_err(|e| format!("Wordstat yanıtı okunamadı: {e}"))?;
    if !ok {
        return Err(format!("Wordstat: {}", v["message"].as_str().unwrap_or("hata")));
    }
    Ok(parse_wordstat(&v))
}

pub fn parse_wordstat(v: &Value) -> Vec<(String, i64)> {
    let num = |x: &Value| x.as_i64().or_else(|| x.as_str().and_then(|s| s.parse().ok()));
    v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(v["associations"].as_array().into_iter().flatten())
        .filter_map(|r| Some((r["phrase"].as_str()?.to_string(), num(&r["count"])?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_ads_items() {
        let mut c = Collector { lang: "tr".into(), map: BTreeMap::new() };
        c.add("İSTANBUL IŞIK", "seed");
        assert!(c.map.contains_key("istanbul ışık"));
        apply_google_ads(
            &mut c,
            &json!([{"keyword":"Araç Kiralama","search_volume":5000,"cpc":1.5,"competition":"HIGH","competition_index":90,
                     "monthly_searches":[{"year":2026,"month":11,"search_volume":6000},{"year":2026,"month":10,"search_volume":4000}]}]),
            "google-ads",
        );
        let i = &c.map["araç kiralama"];
        assert_eq!(i.volume, Some(5000));
        assert_eq!(i.trend, vec![4000, 6000]);
    }

    #[test]
    fn wordstat_counts_as_strings() {
        let v = json!({"totalCount":"10","results":[{"phrase":"a","count":"7"}],"associations":[{"phrase":"b","count":3}]});
        assert_eq!(parse_wordstat(&v), vec![("a".into(), 7), ("b".into(), 3)]);
    }
}
