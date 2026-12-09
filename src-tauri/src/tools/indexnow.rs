//! IndexNow: tells Bing, Yandex, Seznam, Naver etc. right away that pages were
//! added or changed (https://www.indexnow.org/documentation). The site owner
//! proves ownership with a `{key}.txt` file at the site root.

use rand::Rng;
use serde::Serialize;
use serde_json::json;
use url::Url;

/// Shared endpoint; participating engines share submissions with each other.
pub const ENDPOINT: &str = "https://api.indexnow.org/indexnow";

pub fn new_key() -> String {
    let mut r = rand::thread_rng();
    (0..32).map(|_| format!("{:x}", r.gen_range(0..16u8))).collect()
}

pub fn valid_key(k: &str) -> bool {
    (8..=128).contains(&k.len()) && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

pub fn site_root(domain: &str) -> String {
    let d = domain.trim().trim_end_matches('/');
    if d.contains("://") { format!("{d}/") } else { format!("https://{d}/") }
}

/// (loc, lastmod) pairs from a urlset, and child sitemap URLs from a sitemapindex.
pub fn parse_sitemap(xml: &str) -> (Vec<(String, String)>, Vec<String>) {
    let mut urls = vec![];
    let mut children = vec![];
    let Ok(doc) = roxmltree::Document::parse(xml) else { return (urls, children) };
    let root = doc.root_element();
    let text = |n: roxmltree::Node, name: &str| {
        n.children()
            .find(|c| c.tag_name().name() == name)
            .and_then(|c| c.text())
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    for n in root.children().filter(|n| n.is_element()) {
        match n.tag_name().name() {
            "url" => {
                let loc = text(n, "loc");
                if !loc.is_empty() {
                    urls.push((loc, text(n, "lastmod")));
                }
            }
            "sitemap" => {
                let loc = text(n, "loc");
                if !loc.is_empty() {
                    children.push(loc);
                }
            }
            _ => {}
        }
    }
    (urls, children)
}

/// Collects URLs from robots.txt sitemaps or /sitemap.xml (follows sitemap indexes).
pub async fn sitemap_urls(domain: &str, limit: usize) -> Result<Vec<(String, String)>, String> {
    let http = super::http();
    let root = Url::parse(&site_root(domain)).map_err(|e| e.to_string())?;
    let mut queue: Vec<String> = vec![];
    if let Ok(r) = http.get(root.join("/robots.txt").unwrap()).send().await {
        if r.status().is_success() {
            let body = r.text().await.unwrap_or_default();
            for line in body.lines() {
                let l = line.trim();
                if l.to_lowercase().starts_with("sitemap:") {
                    queue.push(l[8..].trim().to_string());
                }
            }
        }
    }
    if queue.is_empty() {
        queue.push(root.join("/sitemap.xml").unwrap().to_string());
    }
    let mut out = vec![];
    let mut seen = std::collections::HashSet::new();
    let mut fetched = 0;
    while let Some(sm) = queue.pop() {
        if !seen.insert(sm.clone()) || fetched >= 50 || out.len() >= limit {
            continue;
        }
        fetched += 1;
        let Ok(r) = http.get(&sm).send().await else { continue };
        if !r.status().is_success() {
            continue;
        }
        let body = r.text().await.unwrap_or_default();
        let (urls, children) = parse_sitemap(&body);
        out.extend(urls);
        queue.extend(children);
    }
    out.truncate(limit);
    if out.is_empty() {
        return Err("Sitemap bulunamadı veya boş (robots.txt / sitemap.xml)".into());
    }
    Ok(out)
}

/// Checks that https://site/{key}.txt is reachable and contains the key.
pub async fn key_file_ok(domain: &str, key: &str) -> bool {
    let url = format!("{}{key}.txt", site_root(domain));
    match super::http().get(&url).send().await {
        Ok(r) if r.status().is_success() => r.text().await.map(|b| b.trim() == key).unwrap_or(false),
        _ => false,
    }
}

#[derive(Serialize, Debug)]
pub struct SubmitResult {
    pub status: u16,
    /// ok | pending | bad_request | bad_key | wrong_host | rate_limited | error
    pub code: String,
    pub sent: usize,
}

pub fn code_for(status: u16) -> &'static str {
    match status {
        200 => "ok",
        202 => "pending",
        400 => "bad_request",
        403 => "bad_key",
        422 => "wrong_host",
        429 => "rate_limited",
        _ => "error",
    }
}

/// Submits URLs (only those on the site's host) in batches of 10,000.
pub async fn submit(domain: &str, key: &str, urls: &[String]) -> Result<SubmitResult, String> {
    let root = Url::parse(&site_root(domain)).map_err(|e| e.to_string())?;
    let host = root.host_str().unwrap_or("").to_string();
    let bare = host.trim_start_matches("www.");
    let list: Vec<&String> = urls
        .iter()
        .filter(|u| Url::parse(u).ok().and_then(|x| x.host_str().map(|h| h.trim_start_matches("www.") == bare)).unwrap_or(false))
        .collect();
    if list.is_empty() {
        return Err("Gönderilecek, siteye ait adres yok".into());
    }
    // Use the host form the URLs actually use (www or not).
    let url_host = Url::parse(list[0]).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or(host);
    let mut last = SubmitResult { status: 0, code: String::new(), sent: 0 };
    for chunk in list.chunks(10_000) {
        let body = json!({ "host": url_host, "key": key, "keyLocation": format!("https://{url_host}/{key}.txt"), "urlList": chunk });
        let r = super::http()
            .post(ENDPOINT)
            .header("Content-Type", "application/json; charset=utf-8")
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("IndexNow bağlantı hatası: {e}"))?;
        let st = r.status().as_u16();
        last = SubmitResult { status: st, code: code_for(st).into(), sent: last.sent + if st < 300 { chunk.len() } else { 0 } };
        if st >= 300 {
            break;
        }
    }
    Ok(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let k = new_key();
        assert!(valid_key(&k) && k.len() == 32);
        assert!(!valid_key("short"));
        assert!(!valid_key("bad key with spaces"));
    }

    #[test]
    fn parses_sitemaps() {
        let set = r#"<?xml version="1.0"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
            <url><loc> https://a.com/ </loc><lastmod>2026-12-01</lastmod></url><url><loc>https://a.com/b</loc></url></urlset>"#;
        let (u, c) = parse_sitemap(set);
        assert_eq!(u, vec![("https://a.com/".to_string(), "2026-12-01".to_string()), ("https://a.com/b".to_string(), String::new())]);
        assert!(c.is_empty());
        let idx = r#"<sitemapindex xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><sitemap><loc>https://a.com/s1.xml</loc></sitemap></sitemapindex>"#;
        assert_eq!(parse_sitemap(idx).1, vec!["https://a.com/s1.xml"]);
    }

    #[test]
    fn roots() {
        assert_eq!(site_root("www.a.com"), "https://www.a.com/");
        assert_eq!(code_for(403), "bad_key");
    }
}
