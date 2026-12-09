//! Page speed and Core Web Vitals via the PageSpeed Insights API v5.

use serde::Serialize;
use serde_json::Value;

#[derive(Serialize, Debug, Default, Clone)]
pub struct Metric {
    pub id: String,
    /// Display value, e.g. "2.1 s".
    pub value: String,
    /// Lighthouse score 0..1 (lab) or FAST/AVERAGE/SLOW (field).
    pub rating: String,
}

#[derive(Serialize, Debug, Default)]
pub struct SpeedReport {
    pub url: String,
    pub strategy: String,
    pub score: Option<u32>,
    pub lab: Vec<Metric>,
    /// Real-user (Chrome UX Report) data, when Google has enough visits.
    pub field: Vec<Metric>,
    pub field_overall: String,
    /// Biggest savings: (title, display value).
    pub opportunities: Vec<(String, String)>,
}

const LAB: &[&str] = &["first-contentful-paint", "largest-contentful-paint", "total-blocking-time", "cumulative-layout-shift", "speed-index", "server-response-time"];
const FIELD: &[&str] = &["LARGEST_CONTENTFUL_PAINT_MS", "INTERACTION_TO_NEXT_PAINT", "CUMULATIVE_LAYOUT_SHIFT_SCORE", "FIRST_CONTENTFUL_PAINT_MS", "EXPERIMENTAL_TIME_TO_FIRST_BYTE"];

pub fn parse(url: &str, strategy: &str, v: &Value) -> Result<SpeedReport, String> {
    if let Some(m) = v["error"]["message"].as_str() {
        return Err(m.to_string());
    }
    let lr = &v["lighthouseResult"];
    let audits = &lr["audits"];
    let lab = LAB
        .iter()
        .filter(|id| audits[**id].is_object())
        .map(|id| Metric {
            id: id.to_string(),
            value: audits[*id]["displayValue"].as_str().unwrap_or("").to_string(),
            rating: audits[*id]["score"].as_f64().map(|s| format!("{s:.2}")).unwrap_or_default(),
        })
        .collect();
    let le = &v["loadingExperience"];
    let field = FIELD
        .iter()
        .filter(|id| le["metrics"][**id].is_object())
        .map(|id| {
            let m = &le["metrics"][*id];
            let p = m["percentile"].as_f64().unwrap_or(0.0);
            let value = if id.contains("LAYOUT_SHIFT") { format!("{:.2}", p / 100.0) } else { format!("{} ms", p as i64) };
            Metric { id: id.to_string(), value, rating: m["category"].as_str().unwrap_or("").to_string() }
        })
        .collect();
    let mut opportunities: Vec<(f64, String, String)> = audits
        .as_object()
        .map(|o| {
            o.values()
                .filter(|a| a["details"]["type"] == "opportunity" && a["score"].as_f64().map_or(false, |s| s < 0.9))
                .map(|a| {
                    (
                        a["details"]["overallSavingsMs"].as_f64().unwrap_or(0.0),
                        a["title"].as_str().unwrap_or("").to_string(),
                        a["displayValue"].as_str().unwrap_or("").to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    opportunities.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    Ok(SpeedReport {
        url: url.into(),
        strategy: strategy.into(),
        score: lr["categories"]["performance"]["score"].as_f64().map(|s| (s * 100.0).round() as u32),
        lab,
        field,
        field_overall: le["overall_category"].as_str().unwrap_or("").to_string(),
        opportunities: opportunities.into_iter().take(8).map(|(_, t, d)| (t, d)).collect(),
    })
}

pub async fn run(url: &str, strategy: &str, api_key: &str, locale: &str) -> Result<SpeedReport, String> {
    let mut q = vec![("url", url), ("strategy", strategy), ("category", "performance"), ("locale", locale)];
    if !api_key.trim().is_empty() {
        q.push(("key", api_key.trim()));
    }
    let r = super::http()
        .get("https://www.googleapis.com/pagespeedonline/v5/runPagespeed")
        .query(&q)
        .timeout(std::time::Duration::from_secs(120))
        .send()
        .await
        .map_err(|e| format!("PageSpeed bağlantı hatası: {e}"))?;
    let v: Value = r.json().await.map_err(|e| e.to_string())?;
    if v["error"]["message"].as_str().map_or(false, |m| m.contains("Quota")) && api_key.trim().is_empty() {
        return Err("Anahtarsız PageSpeed kotası dolu. Ayarlar'a ücretsiz bir Google API anahtarı girin.".into());
    }
    parse(url, strategy, &v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_report() {
        let v: Value = serde_json::from_str(
            r#"{"loadingExperience":{"overall_category":"AVERAGE","metrics":{"LARGEST_CONTENTFUL_PAINT_MS":{"percentile":2900,"category":"AVERAGE"},"CUMULATIVE_LAYOUT_SHIFT_SCORE":{"percentile":5,"category":"FAST"}}},
            "lighthouseResult":{"categories":{"performance":{"score":0.63}},"audits":{
              "largest-contentful-paint":{"score":0.4,"displayValue":"4.1 s"},
              "render-blocking-resources":{"score":0.3,"title":"Eliminate render-blocking resources","displayValue":"Potential savings of 800 ms","details":{"type":"opportunity","overallSavingsMs":800}},
              "uses-webp-images":{"score":0.5,"title":"Serve images in next-gen formats","displayValue":"","details":{"type":"opportunity","overallSavingsMs":1200}}}}}"#,
        )
        .unwrap();
        let r = parse("https://a.com/", "mobile", &v).unwrap();
        assert_eq!(r.score, Some(63));
        assert_eq!(r.lab[0].value, "4.1 s");
        assert_eq!(r.field.len(), 2);
        assert_eq!(r.field[1].value, "0.05");
        assert_eq!(r.opportunities[0].0, "Serve images in next-gen formats");
        let e: Value = serde_json::from_str(r#"{"error":{"message":"boom"}}"#).unwrap();
        assert!(parse("x", "mobile", &e).is_err());
    }
}
