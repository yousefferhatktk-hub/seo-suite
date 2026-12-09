//! Paid API mode: DataForSEO for Google and Bing, Yandex Search API (Yandex
//! Cloud) for Yandex. Faster and never blocked by CAPTCHAs.

use base64::Engine;
use serde_json::{json, Value};

use super::urls::yandex_region;
use crate::db::{NewResult, Project};
use crate::locations::country;
use crate::settings::Settings;

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .expect("http client")
}

/// DataForSEO "live/advanced" organic SERP, top 100.
pub async fn dataforseo(engine: &str, p: &Project, keyword: &str, s: &Settings) -> Result<Vec<NewResult>, String> {
    if s.dataforseo_login.is_empty() || s.dataforseo_password.is_empty() {
        return Err("DataForSEO kullanıcı adı/şifresi ayarlarda girilmemiş".into());
    }
    let c = country(&p.country);
    let location = if p.google_location.trim().is_empty() { c.name.to_string() } else { p.google_location.trim().to_string() };
    let lang = if p.language.is_empty() { c.default_lang } else { &p.language };
    let body = json!([{
        "keyword": keyword,
        "location_name": location,
        "language_code": lang,
        "depth": s.depth(),
        "device": "desktop"
    }]);
    let url = format!("https://api.dataforseo.com/v3/serp/{engine}/organic/live/advanced");
    let resp = client()
        .post(url)
        .basic_auth(&s.dataforseo_login, Some(&s.dataforseo_password))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("DataForSEO bağlantı hatası: {e}"))?;
    let v: Value = resp.json().await.map_err(|e| format!("DataForSEO yanıtı okunamadı: {e}"))?;
    parse_dataforseo(&v)
}

pub fn parse_dataforseo(v: &Value) -> Result<Vec<NewResult>, String> {
    if v["status_code"].as_i64() != Some(20000) {
        return Err(format!("DataForSEO: {}", v["status_message"].as_str().unwrap_or("bilinmeyen hata")));
    }
    let task = &v["tasks"][0];
    if task["status_code"].as_i64() != Some(20000) {
        return Err(format!("DataForSEO: {}", task["status_message"].as_str().unwrap_or("görev hatası")));
    }
    let items = task["result"][0]["items"].as_array().cloned().unwrap_or_default();
    let mut out = vec![];
    for it in items.iter().filter(|i| i["type"] == "organic") {
        let url = it["url"].as_str().unwrap_or_default().to_string();
        if url.is_empty() {
            continue;
        }
        let position = it["rank_group"].as_i64().unwrap_or(out.len() as i64 + 1);
        out.push(NewResult {
            position,
            page: it["page"].as_i64().unwrap_or((position - 1) / 10 + 1),
            url,
            title: it["title"].as_str().unwrap_or_default().to_string(),
        });
    }
    Ok(out)
}

/// Yandex Search API v2 web search, 100 results in one flat page.
pub async fn yandex(p: &Project, keyword: &str, s: &Settings) -> Result<Vec<NewResult>, String> {
    if s.yandex_api_key.is_empty() || s.yandex_folder_id.is_empty() {
        return Err("Yandex API anahtarı / klasör kimliği ayarlarda girilmemiş".into());
    }
    let c = country(&p.country);
    let l10n = match p.language.as_str() {
        "tr" => "LOCALIZATION_TR",
        "en" => "LOCALIZATION_EN",
        "kk" => "LOCALIZATION_KK",
        "be" => "LOCALIZATION_BE",
        "uk" => "LOCALIZATION_UK",
        _ => "LOCALIZATION_RU",
    };
    let mut body = json!({
        "query": { "searchType": c.yandex_search_type, "queryText": keyword, "page": "0", "familyMode": "FAMILY_MODE_NONE" },
        "groupSpec": { "groupMode": "GROUP_MODE_FLAT", "groupsOnPage": "100", "docsInGroup": "1" },
        "l10n": l10n,
        "folderId": s.yandex_folder_id,
        "responseFormat": "FORMAT_XML"
    });
    if let Some(lr) = yandex_region(p) {
        body["region"] = json!(lr.to_string());
    }
    // The API returns at most 100 documents per page: fetch a second page for depth 200.
    let mut out: Vec<NewResult> = vec![];
    for page in 0..(s.depth() / 100) {
        body["query"]["page"] = json!(page.to_string());
        let resp = client()
            .post("https://searchapi.api.cloud.yandex.net/v2/web/search")
            .header("Authorization", format!("Api-Key {}", s.yandex_api_key))
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Yandex API bağlantı hatası: {e}"))?;
        let status = resp.status();
        let v: Value = resp.json().await.map_err(|e| format!("Yandex API yanıtı okunamadı: {e}"))?;
        if !status.is_success() {
            return Err(format!("Yandex API: {}", v["message"].as_str().unwrap_or(status.as_str())));
        }
        let raw = v["rawData"].as_str().ok_or("Yandex API: boş yanıt")?;
        let xml = base64::engine::general_purpose::STANDARD
            .decode(raw)
            .map_err(|e| format!("Yandex API: {e}"))?;
        let batch = parse_yandex_xml(&String::from_utf8_lossy(&xml))?;
        let n = batch.len();
        let offset = out.len() as i64;
        out.extend(batch.into_iter().map(|mut r| {
            r.position += offset;
            r.page = (r.position - 1) / 10 + 1;
            r
        }));
        if n < 100 {
            break;
        }
    }
    Ok(out)
}

pub fn parse_yandex_xml(xml: &str) -> Result<Vec<NewResult>, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("Yandex XML: {e}"))?;
    if let Some(err) = doc.descendants().find(|n| n.has_tag_name("error")) {
        let code = err.attribute("code").unwrap_or("");
        // 15 = nothing found, which is a valid empty result.
        if code == "15" {
            return Ok(vec![]);
        }
        return Err(format!("Yandex API hata {code}: {}", err.text().unwrap_or("")));
    }
    let mut out = vec![];
    for d in doc.descendants().filter(|n| n.has_tag_name("doc")) {
        let url = d.children().find(|n| n.has_tag_name("url")).and_then(|n| n.text()).unwrap_or("").to_string();
        if url.is_empty() {
            continue;
        }
        let title: String = d
            .children()
            .find(|n| n.has_tag_name("title"))
            .map(|t| t.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect())
            .unwrap_or_default();
        let position = out.len() as i64 + 1;
        out.push(NewResult { position, page: (position - 1) / 10 + 1, url, title });
        if out.len() >= 100 {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dataforseo() {
        let v = json!({"status_code":20000,"tasks":[{"status_code":20000,"result":[{"items":[
            {"type":"paid","url":"https://ad.com"},
            {"type":"organic","rank_group":1,"page":1,"url":"https://a.com/","title":"A"},
            {"type":"organic","rank_group":2,"page":1,"url":"https://b.com/","title":"B"}
        ]}]}]});
        let r = parse_dataforseo(&v).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[1].position, 2);
    }

    #[test]
    fn parses_yandex() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?><yandexsearch version="1.0"><response><results><grouping>
            <group><doc><url>https://a.com/</url><title>Hello <hlword>w</hlword></title></doc></group>
            <group><doc><url>https://b.com/</url><title>B</title></doc></group>
            </grouping></results></response></yandexsearch>"#;
        let r = parse_yandex_xml(xml).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].title, "Hello w");
        let e = r#"<yandexsearch><response><error code="15">Nothing</error></response></yandexsearch>"#;
        assert!(parse_yandex_xml(e).unwrap().is_empty());
    }
}
