//! Site audit: crawls the site (same host) and reports technical SEO issues.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::domain::normalize_domain;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct PageInfo {
    pub url: String,
    pub status: u16,
    pub redirect_to: Option<String>,
    pub ms: u64,
    pub bytes: usize,
    pub title: String,
    pub description: String,
    pub h1: Vec<String>,
    pub canonical: Option<String>,
    pub noindex: bool,
    pub words: usize,
    pub internal_links: usize,
    pub external_links: usize,
    pub images_without_alt: usize,
    pub depth: usize,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Issue {
    /// error | warning | notice
    pub severity: String,
    /// Stable code, translated in the UI.
    pub code: String,
    pub url: String,
    pub detail: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AuditReport {
    pub start_url: String,
    pub pages: Vec<PageInfo>,
    pub issues: Vec<Issue>,
    pub has_robots: bool,
    pub has_sitemap: bool,
    pub score: u32,
    pub truncated: bool,
}

struct Parsed {
    info: PageInfo,
    links: Vec<String>,
}

fn parse_page(url: &Url, html: &str, mut info: PageInfo) -> Parsed {
    let doc = Html::parse_document(html);
    let sel = |s: &str| Selector::parse(s).unwrap();
    info.title = doc.select(&sel("title")).next().map(|t| t.text().collect::<String>().trim().to_string()).unwrap_or_default();
    for m in doc.select(&sel("meta[name]")) {
        let name = m.value().attr("name").unwrap_or_default().to_lowercase();
        let content = m.value().attr("content").unwrap_or_default();
        if name == "description" {
            info.description = content.trim().to_string();
        } else if name == "robots" && content.to_lowercase().contains("noindex") {
            info.noindex = true;
        }
    }
    info.h1 = doc.select(&sel("h1")).map(|h| h.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    info.canonical = doc.select(&sel("link[rel=canonical]")).next().and_then(|l| l.value().attr("href")).and_then(|h| url.join(h).ok()).map(|u| u.to_string());
    // Visible text only: inline scripts and styles are not content.
    let mut body_text = String::new();
    if let Some(b) = doc.select(&sel("body")).next() {
        super::onpage::visible_text(b, &mut body_text);
    }
    info.words = body_text.split_whitespace().count();
    info.images_without_alt = doc.select(&sel("img")).filter(|i| i.value().attr("alt").map_or(true, |a| a.trim().is_empty())).count();
    let host = url.host_str().unwrap_or_default().trim_start_matches("www.").to_string();
    let mut links = vec![];
    for a in doc.select(&sel("a[href]")) {
        let href = a.value().attr("href").unwrap_or_default();
        if href.starts_with('#') || href.starts_with("mailto:") || href.starts_with("tel:") || href.starts_with("javascript:") {
            continue;
        }
        let Ok(mut u) = url.join(href) else { continue };
        u.set_fragment(None);
        if !u.scheme().starts_with("http") {
            continue;
        }
        if u.host_str().unwrap_or_default().trim_start_matches("www.") == host {
            info.internal_links += 1;
            links.push(u.to_string());
        } else {
            info.external_links += 1;
        }
    }
    Parsed { info, links }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Mozilla/5.0 (compatible; SEO-Suite-Audit/1.0)")
        .build()
        .expect("client")
}

pub async fn run(progress: &(dyn Fn(String) + Send + Sync), site: &str, max_pages: usize) -> Result<AuditReport, String> {
    let mut domain = normalize_domain(site);
    // Keep a non-default port (e.g. a local test server).
    let raw = if site.contains("://") { site.to_string() } else { format!("http://{}", site.trim()) };
    if let Some(port) = Url::parse(&raw).ok().and_then(|u| u.port()) {
        domain = format!("{domain}:{port}");
    }
    if domain.is_empty() {
        return Err("Site adresi boş".into());
    }
    let http = client();
    // Find the real start URL (https/http, www or not) by following redirects.
    let mut start = Url::parse(&format!("https://{domain}/")).map_err(|_| format!("Geçersiz site adresi: {site}"))?;
    for _ in 0..5 {
        match http.get(start.clone()).send().await {
            Ok(r) if r.status().is_redirection() => {
                let loc = r.headers().get("location").and_then(|h| h.to_str().ok()).unwrap_or_default().to_string();
                match start.join(&loc) {
                    Ok(u) => start = u,
                    Err(_) => break,
                }
            }
            Ok(_) => break,
            Err(_) if start.scheme() == "https" => start = Url::parse(&format!("http://{domain}/")).unwrap(),
            Err(e) => return Err(format!("Siteye bağlanılamadı: {e}")),
        }
    }
    let base_host = start.host_str().unwrap_or_default().to_string();
    let robots = http.get(start.join("/robots.txt").unwrap()).send().await.map(|r| r.status().is_success()).unwrap_or(false);
    let sitemap = http.get(start.join("/sitemap.xml").unwrap()).send().await.map(|r| r.status().is_success()).unwrap_or(false);

    let mut queue: VecDeque<(String, usize)> = VecDeque::from([(start.to_string(), 0)]);
    let mut seen: HashSet<String> = HashSet::from([start.to_string()]);
    // target -> pages linking to it (for broken link reports)
    let mut inlinks: HashMap<String, Vec<String>> = HashMap::new();
    let mut pages = vec![];
    let mut truncated = false;

    while let Some((url, depth)) = queue.pop_front() {
        if pages.len() >= max_pages {
            truncated = true;
            break;
        }
        progress(format!("{} / {max_pages}: {url}", pages.len() + 1));
        let Ok(u) = Url::parse(&url) else { continue };
        let t0 = Instant::now();
        let mut info = PageInfo { url: url.clone(), depth, ..Default::default() };
        match http.get(u.clone()).send().await {
            Err(e) => info.error = Some(e.to_string()),
            Ok(r) => {
                info.status = r.status().as_u16();
                if r.status().is_redirection() {
                    let loc = r.headers().get("location").and_then(|h| h.to_str().ok()).unwrap_or_default();
                    if let Ok(t) = u.join(loc) {
                        info.redirect_to = Some(t.to_string());
                        if t.host_str() == Some(&base_host) && seen.insert(t.to_string()) {
                            queue.push_back((t.to_string(), depth));
                        }
                    }
                }
                let is_html = r
                    .headers()
                    .get("content-type")
                    .and_then(|h| h.to_str().ok())
                    .is_some_and(|c| c.contains("text/html"));
                let body = r.text().await.unwrap_or_default();
                info.ms = t0.elapsed().as_millis() as u64;
                info.bytes = body.len();
                if is_html && info.status == 200 {
                    let parsed = parse_page(&u, &body, info);
                    info = parsed.info;
                    for l in parsed.links {
                        inlinks.entry(l.clone()).or_default().push(url.clone());
                        let same_host = Url::parse(&l).ok().and_then(|x| x.host_str().map(|h| h == base_host)).unwrap_or(false);
                        if same_host && !is_asset(&l) && seen.insert(l.clone()) {
                            queue.push_back((l, depth + 1));
                        }
                    }
                }
            }
        }
        if info.ms == 0 {
            info.ms = t0.elapsed().as_millis() as u64;
        }
        pages.push(info);
    }
    progress(String::new());
    let mut report = AuditReport { start_url: start.to_string(), pages, has_robots: robots, has_sitemap: sitemap, truncated, ..Default::default() };
    report.issues = find_issues(&report, &inlinks);
    report.score = score(&report);
    Ok(report)
}

fn is_asset(u: &str) -> bool {
    let p = u.split('?').next().unwrap_or("").to_lowercase();
    [".jpg", ".jpeg", ".png", ".gif", ".webp", ".svg", ".pdf", ".zip", ".mp4", ".mp3", ".css", ".js", ".ico", ".xml", ".doc", ".docx", ".xls", ".xlsx"]
        .iter()
        .any(|e| p.ends_with(e))
}

pub fn find_issues(r: &AuditReport, inlinks: &HashMap<String, Vec<String>>) -> Vec<Issue> {
    let mut out = vec![];
    let mut add = |sev: &str, code: &str, url: &str, detail: String| {
        out.push(Issue { severity: sev.into(), code: code.into(), url: url.into(), detail })
    };
    if !r.has_robots {
        add("notice", "no_robots", &r.start_url, String::new());
    }
    if !r.has_sitemap {
        add("warning", "no_sitemap", &r.start_url, String::new());
    }
    if r.start_url.starts_with("http://") {
        add("error", "no_https", &r.start_url, String::new());
    }
    let mut titles: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut descs: HashMap<&str, Vec<&str>> = HashMap::new();
    for p in &r.pages {
        if let Some(e) = &p.error {
            add("error", "fetch_failed", &p.url, e.clone());
            continue;
        }
        if p.status >= 400 {
            let from = inlinks.get(&p.url).map(|v| v.iter().take(5).cloned().collect::<Vec<_>>().join(", ")).unwrap_or_default();
            add("error", "broken", &p.url, format!("HTTP {} ← {from}", p.status));
            continue;
        }
        if (300..400).contains(&p.status) {
            add("notice", "redirect", &p.url, format!("{} → {}", p.status, p.redirect_to.clone().unwrap_or_default()));
            continue;
        }
        if p.status != 200 || p.bytes == 0 {
            continue;
        }
        if p.ms > 2000 {
            add("warning", "slow", &p.url, format!("{} ms", p.ms));
        }
        if p.noindex {
            add("warning", "noindex", &p.url, String::new());
        }
        if p.title.is_empty() {
            add("error", "no_title", &p.url, String::new());
        } else {
            let n = p.title.chars().count();
            if n > 60 {
                add("warning", "long_title", &p.url, format!("{n}: {}", p.title));
            } else if n < 15 {
                add("notice", "short_title", &p.url, format!("{n}: {}", p.title));
            }
            titles.entry(p.title.as_str()).or_default().push(&p.url);
        }
        if p.description.is_empty() {
            add("warning", "no_description", &p.url, String::new());
        } else {
            let n = p.description.chars().count();
            if n > 160 {
                add("notice", "long_description", &p.url, format!("{n}"));
            }
            descs.entry(p.description.as_str()).or_default().push(&p.url);
        }
        match p.h1.len() {
            0 => add("warning", "no_h1", &p.url, String::new()),
            1 => {}
            n => add("notice", "multiple_h1", &p.url, format!("{n}")),
        }
        if p.words < 250 && !p.noindex {
            add("notice", "thin_content", &p.url, format!("{} words", p.words));
        }
        if p.images_without_alt > 0 {
            add("notice", "img_alt", &p.url, format!("{}", p.images_without_alt));
        }
        if p.depth > 3 {
            add("notice", "deep_page", &p.url, format!("{}", p.depth));
        }
    }
    for (t, urls) in titles.iter().filter(|(_, v)| v.len() > 1) {
        add("warning", "duplicate_title", urls[0], format!("{}× \"{t}\"", urls.len()));
    }
    for (_, urls) in descs.iter().filter(|(_, v)| v.len() > 1) {
        add("warning", "duplicate_description", urls[0], format!("{}× ({})", urls.len(), urls.iter().skip(1).take(3).cloned().collect::<Vec<_>>().join(", ")));
    }
    out.sort_by_key(|i| match i.severity.as_str() { "error" => 0, "warning" => 1, _ => 2 });
    out
}

/// 0-100 health score: errors weigh most, scaled by site size.
pub fn score(r: &AuditReport) -> u32 {
    let n = r.pages.len().max(1) as f64;
    let (mut e, mut w, mut no) = (0.0, 0.0, 0.0);
    for i in &r.issues {
        match i.severity.as_str() {
            "error" => e += 1.0,
            "warning" => w += 1.0,
            _ => no += 1.0,
        }
    }
    let penalty = (e * 10.0 + w * 3.0 + no * 0.5) / n * 4.0;
    (100.0 - penalty.min(100.0)).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_flags() {
        let u = Url::parse("https://a.com/x").unwrap();
        let html = r#"<html><head><title>Hi</title><meta name="robots" content="noindex"></head>
            <body><h1>One</h1><h1>Two</h1><img src="a.png"><a href="/y#top">y</a><a href="https://b.com">b</a><a href="mailto:x@y">m</a></body></html>"#;
        let p = parse_page(&u, html, PageInfo { url: u.to_string(), status: 200, bytes: html.len(), ..Default::default() });
        assert_eq!(p.links, vec!["https://a.com/y"]);
        assert_eq!((p.info.internal_links, p.info.external_links, p.info.images_without_alt), (1, 1, 1));
        assert!(p.info.noindex);
        let r = AuditReport { start_url: "https://a.com/".into(), pages: vec![p.info], has_robots: true, has_sitemap: false, ..Default::default() };
        let codes: Vec<String> = find_issues(&r, &HashMap::new()).into_iter().map(|i| i.code).collect();
        for c in ["no_sitemap", "noindex", "short_title", "no_description", "multiple_h1", "img_alt"] {
            assert!(codes.contains(&c.to_string()), "{c} missing in {codes:?}");
        }
    }
}

#[cfg(test)]
mod manual {
    #[tokio::test]
    #[ignore]
    async fn local_site() {
        let site = std::env::var("AUDIT_SITE").unwrap();
        let r = super::run(&|m| println!("{m}"), &site, 50).await.unwrap();
        std::fs::write("/tmp/audit.json", serde_json::to_string(&r).unwrap()).unwrap();
        println!("start={} pages={} score={} robots={} sitemap={}", r.start_url, r.pages.len(), r.score, r.has_robots, r.has_sitemap);
        for i in &r.issues {
            println!("{} {} {} {}", i.severity, i.code, i.url, i.detail);
        }
    }
}
