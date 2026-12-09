//! Google Search Console API with a service account: real clicks, impressions
//! and average positions, sitemap submission and URL inspection.
//! The service account's e-mail must be added as a user of the property in
//! Search Console (Settings > Users and permissions).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const SCOPE: &str = "https://www.googleapis.com/auth/webmasters";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

#[derive(Deserialize)]
struct ServiceAccount {
    client_email: String,
    private_key: String,
    #[serde(default)]
    private_key_id: String,
    #[serde(default)]
    token_uri: String,
}

#[derive(Serialize)]
struct Claims<'a> {
    iss: &'a str,
    scope: &'a str,
    aud: &'a str,
    iat: i64,
    exp: i64,
}

pub fn client_email(sa_json: &str) -> Option<String> {
    serde_json::from_str::<ServiceAccount>(sa_json).ok().map(|s| s.client_email)
}

/// Signed JWT assertion for the OAuth token request.
pub fn assertion(sa_json: &str, now: i64) -> Result<(String, String), String> {
    let sa: ServiceAccount = serde_json::from_str(sa_json).map_err(|_| "Servis hesabı JSON'u geçersiz".to_string())?;
    let aud = if sa.token_uri.is_empty() { TOKEN_URL.to_string() } else { sa.token_uri.clone() };
    let mut header = jsonwebtoken::Header::new(jsonwebtoken::Algorithm::RS256);
    if !sa.private_key_id.is_empty() {
        header.kid = Some(sa.private_key_id.clone());
    }
    let key = jsonwebtoken::EncodingKey::from_rsa_pem(sa.private_key.as_bytes()).map_err(|e| format!("Özel anahtar okunamadı: {e}"))?;
    let claims = Claims { iss: &sa.client_email, scope: SCOPE, aud: &aud, iat: now, exp: now + 3600 };
    let jwt = jsonwebtoken::encode(&header, &claims, &key).map_err(|e| e.to_string())?;
    Ok((jwt, aud))
}

pub async fn token(sa_json: &str) -> Result<String, String> {
    let (jwt, aud) = assertion(sa_json, chrono::Utc::now().timestamp())?;
    let r = super::http()
        .post(aud)
        .form(&[("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"), ("assertion", jwt.as_str())])
        .send()
        .await
        .map_err(|e| format!("Google bağlantı hatası: {e}"))?;
    let v: Value = r.json().await.map_err(|e| e.to_string())?;
    v["access_token"].as_str().map(String::from).ok_or_else(|| format!("Google oturum açılamadı: {}", api_error(&v)))
}

fn api_error(v: &Value) -> String {
    v["error"]["message"]
        .as_str()
        .or_else(|| v["error_description"].as_str())
        .or_else(|| v["error"].as_str())
        .unwrap_or("bilinmeyen hata")
        .to_string()
}

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

async fn send(req: reqwest::RequestBuilder) -> Result<Value, String> {
    let r = req.send().await.map_err(|e| format!("Google bağlantı hatası: {e}"))?;
    let status = r.status();
    let text = r.text().await.unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if !status.is_success() {
        let msg = api_error(&v);
        return Err(if status.as_u16() == 403 {
            format!("Yetki yok: servis hesabını Search Console'da bu mülke kullanıcı olarak ekleyin ({msg})")
        } else {
            format!("Search Console hatası {}: {msg}", status.as_u16())
        });
    }
    Ok(v)
}

/// Properties the service account can see.
pub async fn sites(sa: &str) -> Result<Vec<String>, String> {
    let t = token(sa).await?;
    let v = send(super::http().get("https://www.googleapis.com/webmasters/v3/sites").bearer_auth(t)).await?;
    Ok(v["siteEntry"].as_array().map(|a| a.iter().filter_map(|s| s["siteUrl"].as_str().map(String::from)).collect()).unwrap_or_default())
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub query: String,
    pub page: String,
    pub clicks: f64,
    pub impressions: f64,
    pub ctr: f64,
    pub position: f64,
}

pub fn parse_rows(v: &Value) -> Vec<Row> {
    v["rows"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|r| Row {
                    query: r["keys"][0].as_str().unwrap_or("").into(),
                    page: r["keys"][1].as_str().unwrap_or("").into(),
                    clicks: r["clicks"].as_f64().unwrap_or(0.0),
                    impressions: r["impressions"].as_f64().unwrap_or(0.0),
                    ctr: r["ctr"].as_f64().unwrap_or(0.0),
                    position: r["position"].as_f64().unwrap_or(0.0),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Query + page performance for the last `days` days (data lags ~2-3 days).
pub async fn performance(sa: &str, site: &str, days: i64, country: &str) -> Result<Vec<Row>, String> {
    let t = token(sa).await?;
    let end = chrono::Utc::now().date_naive() - chrono::Duration::days(2);
    let start = end - chrono::Duration::days(days.clamp(1, 480));
    let mut body = json!({
        "startDate": start.to_string(),
        "endDate": end.to_string(),
        "dimensions": ["query", "page"],
        "rowLimit": 5000,
        "dataState": "all",
    });
    if !country.is_empty() {
        body["dimensionFilterGroups"] = json!([{ "filters": [{ "dimension": "country", "operator": "equals", "expression": country.to_lowercase() }] }]);
    }
    let url = format!("https://www.googleapis.com/webmasters/v3/sites/{}/searchAnalytics/query", enc(site));
    let v = send(super::http().post(url).bearer_auth(t).json(&body)).await?;
    Ok(parse_rows(&v))
}

pub async fn submit_sitemap(sa: &str, site: &str, feed: &str) -> Result<(), String> {
    let t = token(sa).await?;
    let url = format!("https://www.googleapis.com/webmasters/v3/sites/{}/sitemaps/{}", enc(site), enc(feed));
    send(super::http().put(url).bearer_auth(t).header("Content-Length", "0")).await.map(|_| ())
}

#[derive(Serialize, Debug, Default)]
pub struct Inspection {
    pub url: String,
    pub verdict: String,
    pub coverage: String,
    pub last_crawl: String,
    pub google_canonical: String,
    pub mobile: String,
    pub error: Option<String>,
}

pub fn parse_inspection(url: &str, v: &Value) -> Inspection {
    let r = &v["inspectionResult"];
    let s = |x: &Value| x.as_str().unwrap_or("").to_string();
    Inspection {
        url: url.into(),
        verdict: s(&r["indexStatusResult"]["verdict"]),
        coverage: s(&r["indexStatusResult"]["coverageState"]),
        last_crawl: s(&r["indexStatusResult"]["lastCrawlTime"]),
        google_canonical: s(&r["indexStatusResult"]["googleCanonical"]),
        mobile: s(&r["mobileUsabilityResult"]["verdict"]),
        error: None,
    }
}

pub async fn inspect(sa: &str, site: &str, urls: &[String]) -> Result<Vec<Inspection>, String> {
    let t = token(sa).await?;
    let mut out = vec![];
    for u in urls.iter().take(50) {
        let body = json!({ "inspectionUrl": u, "siteUrl": site, "languageCode": "tr-TR" });
        match send(super::http().post("https://searchconsole.googleapis.com/v1/urlInspection/index:inspect").bearer_auth(&t).json(&body)).await {
            Ok(v) => out.push(parse_inspection(u, &v)),
            Err(e) => out.push(Inspection { url: u.clone(), error: Some(e), ..Default::default() }),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rows_and_inspection() {
        let v: Value = serde_json::from_str(
            r#"{"rows":[{"keys":["oto kiralama","https://a.com/"],"clicks":3,"impressions":120,"ctr":0.025,"position":11.4}]}"#,
        )
        .unwrap();
        assert_eq!(parse_rows(&v)[0], Row { query: "oto kiralama".into(), page: "https://a.com/".into(), clicks: 3.0, impressions: 120.0, ctr: 0.025, position: 11.4 });
        let i: Value = serde_json::from_str(
            r#"{"inspectionResult":{"indexStatusResult":{"verdict":"PASS","coverageState":"Submitted and indexed","lastCrawlTime":"2026-12-01T10:00:00Z"}}}"#,
        )
        .unwrap();
        let p = parse_inspection("https://a.com/", &i);
        assert_eq!((p.verdict.as_str(), p.coverage.as_str()), ("PASS", "Submitted and indexed"));
    }

    #[test]
    fn rejects_bad_json() {
        assert!(assertion("{}", 0).is_err());
        assert!(client_email("nope").is_none());
    }
}
