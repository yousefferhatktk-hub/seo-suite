//! Minimal DataForSEO client: POST one task, return `tasks[0].result`.

use serde_json::Value;

use crate::settings::Settings;

pub async fn post(s: &Settings, path: &str, task: Value) -> Result<Value, String> {
    if s.dataforseo_login.is_empty() || s.dataforseo_password.is_empty() {
        return Err("Bu özellik için Ayarlar'a DataForSEO kullanıcı adı ve API şifresi girilmeli".into());
    }
    let resp = super::http()
        .post(format!("https://api.dataforseo.com{path}"))
        .basic_auth(&s.dataforseo_login, Some(&s.dataforseo_password))
        .json(&serde_json::json!([task]))
        .send()
        .await
        .map_err(|e| format!("DataForSEO bağlantı hatası: {e}"))?;
    let v: Value = resp.json().await.map_err(|e| format!("DataForSEO yanıtı okunamadı: {e}"))?;
    result_of(&v)
}

pub fn result_of(v: &Value) -> Result<Value, String> {
    if v["status_code"].as_i64() != Some(20000) {
        return Err(format!("DataForSEO: {}", v["status_message"].as_str().unwrap_or("bilinmeyen hata")));
    }
    let t = &v["tasks"][0];
    if t["status_code"].as_i64() != Some(20000) {
        return Err(format!("DataForSEO: {}", t["status_message"].as_str().unwrap_or("görev hatası")));
    }
    Ok(t["result"].clone())
}
