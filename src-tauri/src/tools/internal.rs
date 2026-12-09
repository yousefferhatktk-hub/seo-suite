//! Internal link suggestions: pages of the site that mention a keyword but do
//! not link to the page that should rank for it.

use scraper::{Html, Selector};
use serde::Serialize;
use url::Url;

use super::onpage::{lower, visible_text};

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub url: String,
    pub title: String,
    pub mentions: usize,
    /// Text around the first mention, for choosing the anchor.
    pub snippet: String,
}

fn same_page(a: &Url, b: &Url) -> bool {
    let h = |u: &Url| u.host_str().unwrap_or("").trim_start_matches("www.").to_string();
    let p = |u: &Url| u.path().trim_end_matches('/').to_string();
    h(a) == h(b) && p(a) == p(b)
}

/// None when the page is the target itself, already links to it, or never mentions the keyword.
pub fn check(page_url: &str, html: &str, keyword: &str, target: &str) -> Option<Suggestion> {
    let base = Url::parse(page_url).ok()?;
    let target = Url::parse(target).ok()?;
    if same_page(&base, &target) {
        return None;
    }
    let doc = Html::parse_document(html);
    let a = Selector::parse("a[href]").unwrap();
    if doc.select(&a).any(|l| l.value().attr("href").and_then(|h| base.join(h).ok()).map_or(false, |u| same_page(&u, &target))) {
        return None;
    }
    let mut text = String::new();
    let body = Selector::parse("body").unwrap();
    visible_text(doc.select(&body).next().unwrap_or(doc.root_element()), &mut text);
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let low = lower(&text);
    let kw = lower(keyword.trim());
    if kw.is_empty() {
        return None;
    }
    let mentions = low.matches(&kw).count();
    if mentions == 0 {
        return None;
    }
    // Snippet by char index (lower() keeps char count for Turkish letters).
    let byte = low.find(&kw).unwrap_or(0);
    let ci = low[..byte].chars().count();
    let chars: Vec<char> = text.chars().collect();
    let from = ci.saturating_sub(60);
    let to = (ci + kw.chars().count() + 60).min(chars.len());
    let snippet = format!("{}{}{}", if from > 0 { "…" } else { "" }, chars[from..to].iter().collect::<String>(), if to < chars.len() { "…" } else { "" });
    let title = Selector::parse("title").unwrap();
    Some(Suggestion {
        url: page_url.into(),
        title: doc.select(&title).next().map(|t| t.text().collect::<String>().trim().to_string()).unwrap_or_default(),
        mentions,
        snippet,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_pages() {
        let t = "https://a.com/oto-kiralama";
        let p = r#"<title>Blog</title><body><p>İstanbul'da Oto Kiralama yaparken dikkat edin. oto kiralama fiyatları</p></body>"#;
        let s = check("https://a.com/blog/1", p, "oto kiralama", t).unwrap();
        assert_eq!((s.mentions, s.title.as_str()), (2, "Blog"));
        assert!(s.snippet.contains("Oto Kiralama"));
        let linked = r#"<body>oto kiralama <a href="/oto-kiralama/">x</a></body>"#;
        assert!(check("https://www.a.com/blog/2", linked, "oto kiralama", t).is_none());
        assert!(check(t, p, "oto kiralama", t).is_none());
        assert!(check("https://a.com/x", "<body>başka</body>", "oto kiralama", t).is_none());
    }
}
