//! Link prospect finder: searches for pages where a site owner can *ask* for a
//! link by hand (guest post pages, resource lists, directories, forums) and
//! collects their contact details. It never posts or registers anything.

use std::collections::{BTreeSet, HashMap};

use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::domain::{host_matches, host_of};

/// Prospect kinds and their search footprints. `{kw}` is replaced by the topic.
pub fn footprints(kind: &str, lang: &str) -> Vec<&'static str> {
    let tr = lang == "tr";
    let ru = lang == "ru";
    match kind {
        "guest" if tr => vec!["{kw} \"misafir yazar\"", "{kw} \"konuk yazar\"", "{kw} \"yazı gönder\"", "{kw} \"misafir yazı\""],
        "guest" if ru => vec!["{kw} \"гостевой пост\"", "{kw} \"прислать статью\"", "{kw} \"стать автором\""],
        "guest" => vec!["{kw} \"write for us\"", "{kw} \"guest post\"", "{kw} \"submit a guest post\"", "{kw} \"become a contributor\""],
        "resource" if tr => vec!["{kw} intitle:\"faydalı linkler\"", "{kw} intitle:kaynaklar", "{kw} \"faydalı siteler\""],
        "resource" if ru => vec!["{kw} intitle:\"полезные ссылки\"", "{kw} intitle:ресурсы"],
        "resource" => vec!["{kw} intitle:\"useful links\"", "{kw} intitle:resources", "{kw} inurl:links"],
        "directory" if tr => vec!["{kw} \"firma ekle\"", "{kw} \"site ekle\" rehber", "{kw} firma rehberi"],
        "directory" if ru => vec!["{kw} \"добавить компанию\"", "{kw} каталог сайтов"],
        "directory" => vec!["{kw} \"add your business\"", "{kw} \"submit your site\" directory"],
        "forum" if tr => vec!["{kw} forum", "{kw} inurl:forum"],
        "forum" if ru => vec!["{kw} форум"],
        "forum" => vec!["{kw} forum", "{kw} inurl:forum"],
        "review" if tr => vec!["{kw} \"en iyi\" liste", "{kw} karşılaştırma"],
        "review" if ru => vec!["{kw} \"лучшие\" обзор"],
        "review" => vec!["\"best {kw}\"", "{kw} \"top 10\""],
        _ => vec![],
    }
}

pub fn queries(kinds: &[String], topic: &str, lang: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    for k in kinds {
        for f in footprints(k, lang) {
            out.push((k.clone(), f.replace("{kw}", topic.trim())));
        }
    }
    out
}

/// Big platforms where asking for a link makes no sense.
const SKIP: &[&str] = &[
    "google.com", "youtube.com", "facebook.com", "instagram.com", "twitter.com", "x.com", "linkedin.com",
    "pinterest.com", "wikipedia.org", "amazon.com", "tiktok.com", "reddit.com", "quora.com", "apple.com",
    "microsoft.com", "bing.com", "yandex.ru", "yandex.com.tr", "vk.com", "ok.ru", "trendyol.com",
    "hepsiburada.com", "sahibinden.com", "n11.com", "eksisozluk.com", "play.google.com", "github.com",
];

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Prospect {
    pub domain: String,
    pub url: String,
    pub title: String,
    pub kinds: Vec<String>,
    /// Best position among the searches (lower = more visible page).
    pub best_position: i64,
    pub hits: usize,
    #[serde(default)]
    pub contact_url: String,
    #[serde(default)]
    pub emails: Vec<String>,
    /// The page already links to the project's site.
    #[serde(default)]
    pub links_to_us: bool,
    /// Competitors this page links to.
    #[serde(default)]
    pub links_to_competitors: Vec<String>,
    #[serde(default)]
    pub checked: bool,
}

/// Groups search hits by domain, dropping the project's own site, competitors and big platforms.
pub fn aggregate(hits: Vec<(String, i64, String, String)>, own: &str, competitors: &[String]) -> Vec<Prospect> {
    let mut by: HashMap<String, Prospect> = HashMap::new();
    for (kind, pos, url, title) in hits {
        let host = host_of(&url);
        if host.is_empty()
            || host_matches(&host, own)
            || competitors.iter().any(|c| host_matches(&host, c))
            || SKIP.iter().any(|s| host_matches(&host, s))
        {
            continue;
        }
        let e = by.entry(host.clone()).or_insert_with(|| Prospect { domain: host, url: url.clone(), title: title.clone(), best_position: pos, ..Default::default() });
        e.hits += 1;
        if pos < e.best_position {
            e.best_position = pos;
            e.url = url;
            e.title = title;
        }
        if !e.kinds.contains(&kind) {
            e.kinds.push(kind);
        }
    }
    let mut v: Vec<Prospect> = by.into_values().collect();
    v.sort_by(|a, b| b.hits.cmp(&a.hits).then(a.best_position.cmp(&b.best_position)));
    v
}

const CONTACT_WORDS: &[&str] = &["iletisim", "iletişim", "contact", "kontakt", "контакт", "bize-ulasin", "bize ulaşın", "write-for-us", "yazar-ol", "reklam", "advertise"];

/// Finds a contact link, public mailto addresses, and links to us / competitors.
pub fn inspect(page_url: &str, html: &str, own: &str, competitors: &[String]) -> (String, Vec<String>, bool, Vec<String>) {
    let doc = Html::parse_document(html);
    let a = Selector::parse("a[href]").unwrap();
    let base = Url::parse(page_url).ok();
    let mut contact = String::new();
    let mut emails = BTreeSet::new();
    let mut to_us = false;
    let mut comps = BTreeSet::new();
    for el in doc.select(&a) {
        let href = el.value().attr("href").unwrap_or("").trim();
        if let Some(m) = href.strip_prefix("mailto:") {
            let e = m.split('?').next().unwrap_or("").trim().to_lowercase();
            if e.contains('@') && e.len() < 80 {
                emails.insert(e);
            }
            continue;
        }
        let Some(abs) = base.as_ref().and_then(|b| b.join(href).ok()) else { continue };
        if !abs.scheme().starts_with("http") {
            continue;
        }
        let host = abs.host_str().unwrap_or("").trim_start_matches("www.").to_lowercase();
        if host_matches(&host, own) {
            to_us = true;
        }
        for c in competitors {
            if host_matches(&host, c) {
                comps.insert(c.clone());
            }
        }
        if contact.is_empty() && base.as_ref().map_or(false, |b| b.host_str() == abs.host_str()) {
            let text = el.text().collect::<String>().to_lowercase();
            let path = abs.path().to_lowercase();
            if CONTACT_WORDS.iter().any(|w| path.contains(w) || text.contains(w)) {
                contact = abs.to_string();
            }
        }
    }
    (contact, emails.into_iter().take(5).collect(), to_us, comps.into_iter().collect())
}

pub async fn enrich(p: &mut Prospect, own: &str, competitors: &[String]) {
    p.checked = true;
    let Ok(r) = super::http().get(&p.url).timeout(std::time::Duration::from_secs(20)).send().await else { return };
    let final_url = r.url().to_string();
    let Ok(body) = r.text().await else { return };
    let (contact, emails, to_us, comps) = inspect(&final_url, &body, own, competitors);
    p.contact_url = contact;
    p.emails = emails;
    p.links_to_us = to_us;
    p.links_to_competitors = comps;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_queries() {
        let q = queries(&["guest".into()], "araç kiralama", "tr");
        assert!(q.iter().any(|(k, s)| k == "guest" && s == "araç kiralama \"misafir yazar\""));
    }

    #[test]
    fn aggregates() {
        let hits = vec![
            ("guest".into(), 5, "https://blog.a.com/yazar-ol".into(), "A".into()),
            ("resource".into(), 2, "https://blog.a.com/linkler".into(), "A2".into()),
            ("guest".into(), 1, "https://www.youtube.com/x".into(), "Y".into()),
            ("guest".into(), 3, "https://asdsad.com/x".into(), "me".into()),
            ("guest".into(), 4, "https://rakip.com/x".into(), "c".into()),
        ];
        let v = aggregate(hits, "asdsad.com", &["rakip.com".into()]);
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].hits, v[0].best_position, v[0].kinds.len()), (2, 2, 2));
        assert_eq!(v[0].url, "https://blog.a.com/linkler");
    }

    #[test]
    fn inspects_page() {
        let html = r#"<a href="/iletisim">İletişim</a><a href="mailto:Info@a.com?subject=x">m</a>
            <a href="https://www.asdsad.com/">us</a><a href="https://rakip.com/p">r</a>"#;
        let (c, e, us, comps) = inspect("https://a.com/blog", html, "asdsad.com", &["rakip.com".into()]);
        assert_eq!(c, "https://a.com/iletisim");
        assert_eq!(e, vec!["info@a.com"]);
        assert!(us);
        assert_eq!(comps, vec!["rakip.com"]);
    }
}
