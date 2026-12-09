//! Search result page URLs for the embedded-browser scanner.

use crate::db::Project;
use crate::locations::{country, google_uule};

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// Effective Yandex region id for a project (city override, else country default).
pub fn yandex_region(p: &Project) -> Option<u32> {
    p.yandex_region.or(country(&p.country).yandex_region)
}

/// URL of result page `page` (0-based) for `keyword` on `engine`.
pub fn serp_url(engine: &str, p: &Project, keyword: &str, page: u32) -> String {
    let c = country(&p.country);
    let lang = if p.language.is_empty() { c.default_lang } else { &p.language };
    match engine {
        "google" => {
            let mut u = format!(
                "https://www.google.com/search?q={}&hl={}&gl={}&pws=0&filter=0&start={}",
                enc(keyword),
                enc(lang),
                c.code.to_lowercase(),
                page * 10
            );
            if !p.google_location.trim().is_empty() {
                let uule = google_uule(p.google_location.trim());
                // Google expects the literal "w+CAIQICI" prefix; the base64 part is percent-encoded.
                let (prefix, rest) = uule.split_at(10);
                u.push_str(&format!("&uule={}{}", prefix, enc(rest)));
            }
            u
        }
        "bing" => format!(
            "https://www.bing.com/search?q={}&first={}&cc={}&setlang={}&mkt={}",
            enc(keyword),
            page * 10 + 1,
            c.code,
            enc(lang),
            c.bing_mkt
        ),
        _ => {
            let mut u = format!("https://{}/search/?text={}&p={}", c.yandex_domain, enc(keyword), page);
            if let Some(lr) = yandex_region(p) {
                u.push_str(&format!("&lr={lr}"));
            }
            u
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proj() -> Project {
        Project {
            id: 1,
            name: "x".into(),
            domain: "a.com".into(),
            competitors: vec![],
            country: "TR".into(),
            language: "tr".into(),
            city: "İstanbul".into(),
            google_location: "Istanbul,Istanbul,Turkey".into(),
            yandex_region: Some(11508),
            engines: vec![],
            gsc_site: String::new(),
            extra_cities: vec![],
            scan_city: String::new(),
        }
    }

    #[test]
    fn builds_urls() {
        let p = proj();
        let g = serp_url("google", &p, "oto kiralama", 2);
        assert!(g.contains("q=oto+kiralama") && g.contains("start=20") && g.contains("gl=tr"));
        assert!(g.contains("&uule=w+CAIQICIY"));
        assert!(serp_url("bing", &p, "x", 1).contains("first=11"));
        let y = serp_url("yandex", &p, "x", 3);
        assert!(y.starts_with("https://yandex.com.tr/search/") && y.contains("p=3") && y.contains("lr=11508"));
    }

    #[test]
    fn city_changes_location() {
        let mut p = proj();
        p.extra_cities = vec![crate::db::CityLoc { label: "Ankara".into(), google_location: "Ankara,Ankara,Turkey".into(), yandex_region: Some(11503) }];
        let main = serp_url("google", &p, "x", 0);
        let ank = serp_url("google", &p.for_city("Ankara"), "x", 0);
        assert_ne!(main, ank);
        assert!(serp_url("yandex", &p.for_city("Ankara"), "x", 0).contains("lr=11503"));
    }
}
