//! Monitors the user's own backlinks: fetches each linking page and checks
//! that a link to the site is still there, and whether it is dofollow.
//! Free, no API needed.

use scraper::{Html, Selector};
use serde::Serialize;
use url::Url;

use crate::domain::{host_matches, host_of};

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct LinkCheck {
    pub http_status: Option<u16>,
    pub found: bool,
    pub dofollow: bool,
    pub anchor: String,
    pub rel: String,
    pub href: String,
    pub error: Option<String>,
}

/// Finds the best link to `domain` in `html` (dofollow preferred).
pub fn analyze(html: &str, page_url: &str, domain: &str) -> LinkCheck {
    let doc = Html::parse_document(html);
    let a_sel = Selector::parse("a[href]").unwrap();
    let base = Url::parse(page_url).ok();
    // <meta name="robots" content="nofollow"> makes every link nofollow.
    let meta_sel = Selector::parse("meta[name]").unwrap();
    let page_nofollow = doc.select(&meta_sel).any(|m| {
        m.value().attr("name").is_some_and(|n| n.eq_ignore_ascii_case("robots"))
            && m.value().attr("content").is_some_and(|c| c.to_lowercase().contains("nofollow"))
    });
    let mut best: Option<LinkCheck> = None;
    for a in doc.select(&a_sel) {
        let raw = a.value().attr("href").unwrap_or_default();
        let abs = match &base {
            Some(b) => b.join(raw).map(|u| u.to_string()).unwrap_or_else(|_| raw.to_string()),
            None => raw.to_string(),
        };
        if !host_matches(&host_of(&abs), domain) {
            continue;
        }
        let rel = a.value().attr("rel").unwrap_or_default().to_lowercase();
        let dofollow = !page_nofollow && !["nofollow", "sponsored", "ugc"].iter().any(|r| rel.split_whitespace().any(|x| x == *r));
        let mut anchor: String = a.text().collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
        if anchor.is_empty() {
            let img = Selector::parse("img[alt]").unwrap();
            anchor = a.select(&img).next().and_then(|i| i.value().attr("alt")).map(|s| format!("[img] {s}")).unwrap_or_default();
        }
        let c = LinkCheck { http_status: None, found: true, dofollow, anchor, rel, href: abs, error: None };
        let better = match &best {
            None => true,
            Some(b) => !b.dofollow && c.dofollow,
        };
        if better {
            best = Some(c);
        }
    }
    best.unwrap_or_default()
}

pub async fn check(source_url: &str, domain: &str) -> LinkCheck {
    let resp = match super::http().get(source_url).send().await {
        Ok(r) => r,
        Err(e) => return LinkCheck { error: Some(e.to_string()), ..Default::default() },
    };
    let status = resp.status().as_u16();
    // Header X-Robots-Tag: nofollow also counts.
    let header_nofollow = resp
        .headers()
        .get("x-robots-tag")
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| h.to_lowercase().contains("nofollow"));
    let final_url = resp.url().to_string();
    let body = resp.text().await.unwrap_or_default();
    let mut c = analyze(&body, &final_url, domain);
    if header_nofollow {
        c.dofollow = false;
    }
    c.http_status = Some(status);
    if status >= 400 {
        c.error = Some(format!("HTTP {status}"));
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_links() {
        let html = r#"<html><body>
            <a href="https://other.com">x</a>
            <a rel="nofollow" href="https://www.asdsad.com/a">Nofollow link</a>
            <a href="/rel">relative</a>
            <a href="https://blog.asdsad.com/b">  Best   anchor </a>
        </body></html>"#;
        let c = analyze(html, "https://source.com/page", "asdsad.com");
        assert!(c.found && c.dofollow);
        assert_eq!(c.anchor, "Best anchor");
        let c2 = analyze(r#"<a rel="sponsored" href="https://asdsad.com">s</a>"#, "https://s.com", "asdsad.com");
        assert!(c2.found && !c2.dofollow);
        let c3 = analyze(r#"<meta name="robots" content="noindex, nofollow"><a href="https://asdsad.com">s</a>"#, "https://s.com", "asdsad.com");
        assert!(!c3.dofollow);
        assert!(!analyze("<p>none</p>", "https://s.com", "asdsad.com").found);
    }
}
