//! Free keyword ideas from search engine autocomplete.
//! Google and Bing endpoints were checked by hand on 2026-12-09; both return
//! OpenSearch JSON: ["query", ["suggestion", ...], ...].

use serde_json::Value;

use crate::locations::country;

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

pub fn suggest_url(engine: &str, q: &str, cc: &str, lang: &str) -> String {
    let c = country(cc);
    match engine {
        "google" => format!(
            "https://suggestqueries.google.com/complete/search?client=firefox&ie=utf-8&oe=utf-8&hl={}&gl={}&q={}",
            enc(lang),
            c.code.to_lowercase(),
            enc(q)
        ),
        "bing" => format!("https://api.bing.com/osjson.aspx?query={}&market={}", enc(q), c.bing_mkt),
        _ => {
            let host = c.yandex_domain.replace("yandex.", "suggest.yandex.");
            let mut u = format!("https://{host}/suggest-ff.cgi?part={}&uil={}", enc(q), enc(lang));
            if let Some(lr) = c.yandex_region {
                u.push_str(&format!("&lr={lr}"));
            }
            u
        }
    }
}

/// Parses OpenSearch suggestion JSON. Tolerates entries that are arrays
/// (some Yandex formats put [type, text, ...] tuples in the list).
pub fn parse(body: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<Value>(body) else { return vec![] };
    let list = v.get(1).and_then(|x| x.as_array()).cloned().unwrap_or_default();
    list.iter()
        .filter_map(|it| match it {
            Value::String(s) => Some(s.clone()),
            Value::Array(a) => a.iter().rev().find_map(|x| x.as_str().map(|s| s.to_string())),
            _ => None,
        })
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

pub async fn fetch(engine: &str, q: &str, cc: &str, lang: &str) -> Result<Vec<String>, String> {
    let body = super::http()
        .get(suggest_url(engine, q, cc, lang))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    Ok(parse(&body))
}

/// Letters appended to the seed ("seed a", "seed b"...) to widen suggestions.
pub fn expansion_letters(lang: &str) -> Vec<String> {
    let base = match lang {
        "tr" => "abcçdefgğhıijklmnoöprsştuüvyz",
        "ru" | "kk" | "be" | "uk" => "абвгдежзиклмнопрстуфхцчшэюя",
        "az" => "abcçdeəfgğhxıijkqlmnoöprsştuüvyz",
        _ => "abcdefghijklmnopqrstuvwxyz",
    };
    base.chars().map(|c| c.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_google_and_bing_format() {
        let g = r#"["araç kiralama",["araç kiralama","araç kiralama istanbul"],[],{"google:suggestsubtypes":[[512]]}]"#;
        assert_eq!(parse(g), vec!["araç kiralama", "araç kiralama istanbul"]);
        let y = r#"["a",[["nav","a.com"],"abc"]]"#;
        assert_eq!(parse(y), vec!["a.com", "abc"]);
        assert!(parse("<html>").is_empty());
    }

    #[test]
    fn urls() {
        assert!(suggest_url("google", "a b", "TR", "tr").contains("gl=tr&q=a+b"));
        assert!(suggest_url("bing", "x", "TR", "tr").ends_with("market=tr-TR"));
        assert!(suggest_url("yandex", "x", "TR", "tr").starts_with("https://suggest.yandex.com.tr/"));
    }
}
