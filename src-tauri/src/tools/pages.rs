//! Per-page ranking view: every internal page of the site (from the crawl)
//! with the keywords and positions it ranks for, plus a suggested target
//! keyword for pages that are not tracked yet.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;
use url::Url;

use super::audit::PageInfo;
use super::onpage::{fold, lower_lang};
use crate::db::KeywordRow;

/// Comparable page id: host without www + path without trailing slash (no query/fragment).
pub fn page_key(u: &str) -> String {
    match Url::parse(u.trim()) {
        Ok(x) => {
            let host = x.host_str().unwrap_or("").trim_start_matches("www.").to_lowercase();
            let path = x.path().trim_end_matches('/');
            let path = path.trim_end_matches("/index.html").trim_end_matches("/index.php");
            format!("{host}{path}")
        }
        Err(_) => u.trim().to_lowercase(),
    }
}

/// Suggested keyword from H1 or title: drops the brand part ("… | Brand", "Brand - …").
pub fn suggest_keyword(title: &str, h1: Option<&str>, brand: &str, lang: &str) -> String {
    let brand_l = fold(brand);
    let clean = |s: &str| -> String {
        let parts: Vec<String> = s
            .split(['|', '–', '—', '-', '»', ':', '·'])
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        let best = parts
            .iter()
            .filter(|p| {
                let l = fold(p);
                brand_l.is_empty() || !l.contains(&brand_l)
            })
            .max_by_key(|p| p.chars().count())
            .cloned()
            .unwrap_or_default();
        lower_lang(best.trim_matches(|c: char| c.is_ascii_punctuation() || c.is_whitespace()), lang)
    };
    let from_h1 = h1.map(clean).unwrap_or_default();
    let w = from_h1.split_whitespace().count();
    // Generic H1s ("Hoş geldiniz") share no word with the title; prefer the title then.
    let title_l = fold(title);
    let related = title.trim().is_empty() || from_h1.split_whitespace().any(|x| x.chars().count() >= 3 && title_l.contains(&fold(x)));
    if related && (1..=7).contains(&w) && from_h1.chars().count() >= 3 {
        return from_h1;
    }
    let t = clean(title);
    if t.split_whitespace().count() > 8 {
        return t.split_whitespace().take(6).collect::<Vec<_>>().join(" ");
    }
    t
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PageRank {
    pub keyword: String,
    pub engine: String,
    pub position: i64,
    pub previous: Option<i64>,
}

#[derive(Serialize, Clone, Debug)]
pub struct PageRow {
    pub url: String,
    pub title: String,
    pub depth: usize,
    pub in_crawl: bool,
    pub suggested: String,
    /// The suggested keyword is already tracked.
    pub suggested_tracked: bool,
    pub ranks: Vec<PageRank>,
    pub best: Option<i64>,
    pub keywords: usize,
}

/// Joins crawled pages with the latest rankings. Pages that rank but were not
/// crawled (e.g. not linked internally) are included too, with `in_crawl = false`.
pub fn build(pages: &[PageInfo], rows: &[KeywordRow], brand: &str, lang: &str) -> Vec<PageRow> {
    let tracked: std::collections::HashSet<String> = rows.iter().map(|r| fold(r.keyword.trim())).collect();
    let mut by: BTreeMap<String, PageRow> = BTreeMap::new();
    for p in pages.iter().filter(|p| p.status == 200 && !p.noindex && p.redirect_to.is_none()) {
        let suggested = suggest_keyword(&p.title, p.h1.first().map(|s| s.as_str()), brand, lang);
        by.entry(page_key(&p.url)).or_insert(PageRow {
            url: p.url.clone(),
            title: p.title.clone(),
            depth: p.depth,
            in_crawl: true,
            suggested_tracked: tracked.contains(&fold(&suggested)),
            suggested,
            ranks: vec![],
            best: None,
            keywords: 0,
        });
    }
    for r in rows {
        for (engine, cell) in &r.engines {
            // Best position per page for this keyword/engine.
            let mut best: HashMap<String, (i64, String, String)> = HashMap::new();
            for m in &cell.matches {
                let k = page_key(&m.url);
                let e = best.entry(k).or_insert((m.position, m.url.clone(), m.title.clone()));
                if m.position < e.0 {
                    *e = (m.position, m.url.clone(), m.title.clone());
                }
            }
            for (k, (pos, url, title)) in best {
                let row = by.entry(k).or_insert(PageRow {
                    url,
                    title,
                    depth: 0,
                    in_crawl: false,
                    suggested: String::new(),
                    suggested_tracked: true,
                    ranks: vec![],
                    best: None,
                    keywords: 0,
                });
                row.ranks.push(PageRank { keyword: r.keyword.clone(), engine: engine.clone(), position: pos, previous: cell.previous_best });
            }
        }
    }
    let mut out: Vec<PageRow> = by
        .into_values()
        .map(|mut p| {
            p.ranks.sort_by_key(|r| r.position);
            p.best = p.ranks.first().map(|r| r.position);
            let mut kws: Vec<&str> = p.ranks.iter().map(|r| r.keyword.as_str()).collect();
            kws.sort_unstable();
            kws.dedup();
            p.keywords = kws.len();
            p
        })
        .collect();
    out.sort_by(|a, b| match (a.best, b.best) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.depth.cmp(&b.depth).then(a.url.cmp(&b.url)),
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{EngineCell, ResultRow};

    #[test]
    fn keys() {
        assert_eq!(page_key("https://www.a.com/x/?utm=1#h"), "a.com/x");
        assert_eq!(page_key("https://a.com/"), "a.com");
        assert_eq!(page_key("https://a.com/index.html"), "a.com");
    }

    #[test]
    fn suggestions() {
        assert_eq!(suggest_keyword("İstanbul Oto Kiralama | Asdsad", None, "Asdsad", "tr"), "istanbul oto kiralama");
        assert_eq!(suggest_keyword("Havalimanı Araç Kiralama - Asdsad", Some("Havalimanı Araç Kiralama"), "Asdsad", "tr"), "havalimanı araç kiralama");
        assert_eq!(suggest_keyword("Ana Sayfa - Test Sitesi Araç Kiralama", Some("Hoş geldin"), "Asdsad", "tr"), "test sitesi araç kiralama");
        assert_eq!(suggest_keyword("Ucuz Rent a Car Fiyatları - Asdsad", Some("Merhaba! Bugün size anlatacağımız çok uzun bir başlık var burada"), "asdsad", "tr"), "ucuz rent a car fiyatları");
        assert_eq!(suggest_keyword("Insurance Quotes | X", Some("Insurance Quotes"), "X", "en"), "insurance quotes");
    }

    #[test]
    fn builds_rows() {
        let page = |u: &str, t: &str| PageInfo { url: u.into(), status: 200, title: t.into(), ..Default::default() };
        let pages = vec![page("https://a.com/", "A | Brand"), page("https://a.com/oto/", "Oto Kiralama | Brand")];
        let m = |pos, u: &str| ResultRow { position: pos, page: 1, url: u.into(), domain: "a.com".into(), title: String::new() };
        let cell = EngineCell { matches: vec![m(4, "https://www.a.com/oto"), m(9, "https://a.com/oto/"), m(15, "https://a.com/gizli")], ..Default::default() };
        let rows = vec![KeywordRow { id: 1, keyword: "oto kiralama".into(), engines: vec![("google".into(), cell)] }];
        let out = build(&pages, &rows, "Brand", "tr");
        assert_eq!(out.len(), 3);
        assert_eq!((out[0].url.as_str(), out[0].best, out[0].suggested_tracked), ("https://a.com/oto/", Some(4), true));
        assert!(!out[1].in_crawl && out[1].best == Some(15));
        assert_eq!((out[2].best, out[2].suggested.as_str()), (None, "a"));
    }
}
