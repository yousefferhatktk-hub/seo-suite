//! On-page SEO analysis of one page for one keyword, compared with the pages
//! that rank in the top 10 for that keyword.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use scraper::{ElementRef, Html, Node, Selector};
use serde::Serialize;
use url::Url;

#[derive(Serialize, Clone, Debug, Default)]
pub struct PageStats {
    pub url: String,
    pub status: u16,
    pub ms: u64,
    pub title: String,
    pub description: String,
    pub h1: Vec<String>,
    pub h2: Vec<String>,
    pub h3_count: usize,
    pub words: usize,
    pub keyword_count: usize,
    /// Keyword occurrences per 100 words.
    pub density: f64,
    pub kw_in_title: bool,
    pub kw_title_start: bool,
    pub kw_in_description: bool,
    pub kw_in_h1: bool,
    pub kw_in_h2: bool,
    pub kw_in_url: bool,
    pub kw_in_first_100: bool,
    pub kw_in_img_alt: bool,
    pub images: usize,
    pub images_without_alt: usize,
    pub internal_links: usize,
    pub external_links: usize,
    pub schema_types: Vec<String>,
    pub has_canonical: bool,
    pub has_og: bool,
    pub has_viewport: bool,
    pub lang: String,
    pub bytes: usize,
    #[serde(skip)]
    pub terms: HashMap<String, usize>,
    pub error: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Check {
    /// pass | warn | fail
    pub status: String,
    /// Stable code, translated in the UI.
    pub code: String,
    /// Values for the message, e.g. "620 / 1450".
    pub value: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Benchmark {
    pub pages: usize,
    pub words_median: usize,
    pub h2_median: usize,
    pub keyword_count_median: usize,
    pub title_len_median: usize,
    pub with_schema: usize,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Analysis {
    pub keyword: String,
    pub page: PageStats,
    pub competitors: Vec<PageStats>,
    pub benchmark: Benchmark,
    pub checks: Vec<Check>,
    /// Terms most top pages use that the page does not: (term, how many top pages use it).
    pub missing_terms: Vec<(String, usize)>,
    pub score: u32,
    pub note: Option<String>,
}

/// Turkish-aware lowercase (İ → i, I → ı).
pub fn lower(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            'İ' => vec!['i'],
            'I' => vec!['ı'],
            c => c.to_lowercase().collect(),
        })
        .collect()
}

/// Lowercase for display: Turkish rules only for Turkish and Azerbaijani.
pub fn lower_lang(s: &str, lang: &str) -> String {
    let l = lang.trim().to_lowercase();
    if l.is_empty() || l.starts_with("tr") || l.starts_with("az") { lower(s) } else { s.to_lowercase() }
}

/// For comparisons: like `lower`, but dotted and dotless i are the same letter,
/// so "Insurance" and "ISTANBUL" match what people type.
pub fn fold(s: &str) -> String {
    lower(s).replace('ı', "i")
}

fn ascii_fold(s: &str) -> String {
    lower(s)
        .chars()
        .map(|c| match c {
            'ç' => 'c', 'ğ' => 'g', 'ı' => 'i', 'ö' => 'o', 'ş' => 's', 'ü' => 'u', 'â' => 'a', 'î' => 'i', 'û' => 'u',
            c => c,
        })
        .collect()
}

const STOP: &[&str] = &[
    // tr
    "ve", "ile", "bir", "bu", "da", "de", "için", "ama", "gibi", "daha", "çok", "en", "mi", "mı", "mu", "mü", "ne", "o", "şu", "olan",
    "olarak", "her", "ya", "veya", "ki", "kadar", "sonra", "önce", "göre", "biz", "siz", "ben", "sen", "onlar", "bizim", "sizin",
    "var", "yok", "değil", "olan", "ise", "hem", "tüm", "nasıl", "neden", "nedir", "hangi", "ayrıca", "üzere", "the", "ile",
    // en
    "and", "or", "the", "a", "an", "of", "to", "in", "for", "on", "with", "is", "are", "was", "be", "by", "at", "as", "it", "this",
    "that", "from", "your", "you", "we", "our", "can", "will", "not", "all", "more", "how", "what",
    // ru
    "и", "в", "на", "с", "по", "для", "не", "что", "как", "это", "из", "от", "к", "о", "у", "за", "или", "мы", "вы", "все",
];

fn tokens(lowered: &str) -> Vec<String> {
    lowered
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 1 && !w.chars().all(|c| c.is_numeric()))
        .map(|w| w.to_string())
        .collect()
}

/// Visible text: skips script, style, noscript, svg, template.
pub(crate) fn visible_text(el: ElementRef, out: &mut String) {
    for child in el.children() {
        match child.value() {
            Node::Text(t) => {
                out.push_str(t);
                out.push(' ');
            }
            Node::Element(e) => {
                if matches!(e.name(), "script" | "style" | "noscript" | "svg" | "template" | "iframe") {
                    continue;
                }
                if let Some(ce) = ElementRef::wrap(child) {
                    visible_text(ce, out);
                }
            }
            _ => {}
        }
    }
}

fn count_phrase(hay: &[String], needle: &[String]) -> usize {
    if needle.is_empty() || hay.len() < needle.len() {
        return 0;
    }
    hay.windows(needle.len()).filter(|w| w == &needle).count()
}

pub fn analyze_html(url: &str, html: &str, keyword: &str) -> PageStats {
    let doc = Html::parse_document(html);
    let sel = |s: &str| Selector::parse(s).unwrap();
    let base = Url::parse(url).ok();
    let kw_l = fold(keyword.trim());
    let kw_tokens = tokens(&kw_l);
    let has_kw = |s: &str| !kw_l.is_empty() && fold(s).contains(&kw_l);

    let mut p = PageStats { url: url.to_string(), bytes: html.len(), ..Default::default() };
    p.title = doc.select(&sel("title")).next().map(|t| t.text().collect::<String>().trim().to_string()).unwrap_or_default();
    for m in doc.select(&sel("meta")) {
        let v = m.value();
        let name = v.attr("name").or(v.attr("property")).unwrap_or_default().to_lowercase();
        match name.as_str() {
            "description" => p.description = v.attr("content").unwrap_or_default().trim().to_string(),
            "viewport" => p.has_viewport = true,
            n if n.starts_with("og:") => p.has_og = true,
            _ => {}
        }
    }
    p.lang = doc.select(&sel("html")).next().and_then(|h| h.value().attr("lang")).unwrap_or_default().to_string();
    p.has_canonical = doc.select(&sel("link[rel=canonical]")).next().is_some();
    let clean = |e: ElementRef| e.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    p.h1 = doc.select(&sel("h1")).map(clean).filter(|s| !s.is_empty()).collect();
    p.h2 = doc.select(&sel("h2")).map(clean).filter(|s| !s.is_empty()).collect();
    p.h3_count = doc.select(&sel("h3")).count();
    for s in doc.select(&sel("script[type='application/ld+json']")) {
        let txt: String = s.text().collect();
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
            collect_types(&v, &mut p.schema_types);
        }
    }
    p.schema_types.sort();
    p.schema_types.dedup();

    let mut text = String::new();
    if let Some(body) = doc.select(&sel("body")).next() {
        visible_text(body, &mut text);
    }
    let toks = tokens(&lower_lang(&text, &p.lang));
    let folded = tokens(&fold(&text));
    p.words = toks.len();
    p.keyword_count = count_phrase(&folded, &kw_tokens);
    p.density = if p.words > 0 { (p.keyword_count * kw_tokens.len().max(1)) as f64 * 100.0 / p.words as f64 } else { 0.0 };
    p.kw_in_first_100 = count_phrase(&folded[..folded.len().min(100)], &kw_tokens) > 0;
    p.kw_in_title = has_kw(&p.title);
    p.kw_title_start = !kw_l.is_empty() && fold(&p.title).find(&kw_l).is_some_and(|i| i <= 10);
    p.kw_in_description = has_kw(&p.description);
    p.kw_in_h1 = p.h1.iter().any(|h| has_kw(h));
    p.kw_in_h2 = p.h2.iter().any(|h| has_kw(h));
    let kw_slug = ascii_fold(&kw_l).split_whitespace().collect::<Vec<_>>().join("-");
    p.kw_in_url = !kw_slug.is_empty() && ascii_fold(url).contains(&kw_slug);

    let host = base.as_ref().and_then(|b| b.host_str()).unwrap_or_default().trim_start_matches("www.").to_string();
    for img in doc.select(&sel("img")) {
        p.images += 1;
        match img.value().attr("alt") {
            Some(a) if !a.trim().is_empty() => {
                if has_kw(a) {
                    p.kw_in_img_alt = true;
                }
            }
            _ => p.images_without_alt += 1,
        }
    }
    for a in doc.select(&sel("a[href]")) {
        let href = a.value().attr("href").unwrap_or_default();
        let Some(u) = base.as_ref().and_then(|b| b.join(href).ok()) else { continue };
        if !u.scheme().starts_with("http") {
            continue;
        }
        if u.host_str().unwrap_or_default().trim_start_matches("www.") == host {
            p.internal_links += 1;
        } else {
            p.external_links += 1;
        }
    }
    // Term frequencies (single words and two-word phrases) for gap analysis.
    let stop: HashSet<&str> = STOP.iter().copied().collect();
    for w in &toks {
        if !stop.contains(w.as_str()) && w.chars().count() > 2 {
            *p.terms.entry(w.clone()).or_default() += 1;
        }
    }
    for pair in toks.windows(2) {
        if !stop.contains(pair[0].as_str()) && !stop.contains(pair[1].as_str()) {
            *p.terms.entry(format!("{} {}", pair[0], pair[1])).or_default() += 1;
        }
    }
    p
}

fn collect_types(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Object(m) => {
            match m.get("@type") {
                Some(serde_json::Value::String(t)) => out.push(t.clone()),
                Some(serde_json::Value::Array(a)) => out.extend(a.iter().filter_map(|x| x.as_str().map(String::from))),
                _ => {}
            }
            for (k, x) in m {
                if k != "@type" {
                    collect_types(x, out);
                }
            }
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| collect_types(x, out)),
        _ => {}
    }
}

pub async fn fetch(url: &str, keyword: &str) -> PageStats {
    let t0 = Instant::now();
    match super::http().get(url).send().await {
        Err(e) => PageStats { url: url.into(), error: Some(e.to_string()), ..Default::default() },
        Ok(r) => {
            let status = r.status().as_u16();
            let final_url = r.url().to_string();
            let body = r.text().await.unwrap_or_default();
            let mut p = analyze_html(&final_url, &body, keyword);
            p.status = status;
            p.ms = t0.elapsed().as_millis() as u64;
            if status >= 400 {
                p.error = Some(format!("HTTP {status}"));
            }
            p
        }
    }
}

fn median(mut v: Vec<usize>) -> usize {
    if v.is_empty() {
        return 0;
    }
    v.sort_unstable();
    v[v.len() / 2]
}

pub fn build(keyword: &str, page: PageStats, competitors: Vec<PageStats>) -> Analysis {
    let ok: Vec<&PageStats> = competitors.iter().filter(|c| c.error.is_none() && c.words > 50).collect();
    let bench = Benchmark {
        pages: ok.len(),
        words_median: median(ok.iter().map(|c| c.words).collect()),
        h2_median: median(ok.iter().map(|c| c.h2.len()).collect()),
        keyword_count_median: median(ok.iter().map(|c| c.keyword_count).collect()),
        title_len_median: median(ok.iter().map(|c| c.title.chars().count()).collect()),
        with_schema: ok.iter().filter(|c| !c.schema_types.is_empty()).count(),
    };
    let mut checks = vec![];
    let mut add = |ok: Option<bool>, code: &str, value: String| {
        let status = match ok {
            Some(true) => "pass",
            Some(false) => "fail",
            None => "warn",
        };
        checks.push(Check { status: status.into(), code: code.into(), value });
    };
    let tl = page.title.chars().count();
    add(Some(page.kw_in_title), "kw_title", page.title.clone());
    add(if page.kw_title_start { Some(true) } else if page.kw_in_title { None } else { Some(false) }, "kw_title_start", String::new());
    add(Some((30..=60).contains(&tl)).filter(|b| *b).or(if tl == 0 { Some(false) } else { None }), "title_length", format!("{tl}"));
    let dl = page.description.chars().count();
    add(if dl == 0 { Some(false) } else if (70..=160).contains(&dl) { Some(true) } else { None }, "desc_length", format!("{dl}"));
    add(if page.kw_in_description { Some(true) } else { None }, "kw_desc", String::new());
    add(Some(page.h1.len() == 1), "one_h1", format!("{}", page.h1.len()));
    add(Some(page.kw_in_h1), "kw_h1", page.h1.first().cloned().unwrap_or_default());
    add(if page.kw_in_h2 { Some(true) } else { None }, "kw_h2", String::new());
    add(if page.kw_in_url { Some(true) } else { None }, "kw_url", String::new());
    add(Some(page.kw_in_first_100), "kw_first_100", String::new());
    if bench.pages > 0 {
        let target = bench.words_median;
        add(
            if page.words * 10 >= target * 8 { Some(true) } else if page.words * 2 >= target { None } else { Some(false) },
            "word_count",
            format!("{} / {}", page.words, target),
        );
        add(
            if page.h2.len() >= bench.h2_median.saturating_sub(1) { Some(true) } else { None },
            "h2_count",
            format!("{} / {}", page.h2.len(), bench.h2_median),
        );
        add(
            if page.keyword_count >= bench.keyword_count_median.saturating_sub(1).max(1) { Some(true) } else { None },
            "kw_count",
            format!("{} / {}", page.keyword_count, bench.keyword_count_median),
        );
    } else {
        add(if page.words >= 600 { Some(true) } else if page.words >= 300 { None } else { Some(false) }, "word_count", format!("{} / 600", page.words));
    }
    add(if page.density > 3.5 { None } else { Some(true) }, "density", format!("{:.1}%", page.density));
    add(if page.images == 0 { None } else { Some(page.images_without_alt == 0) }, "img_alt", format!("{}/{}", page.images_without_alt, page.images));
    add(if page.kw_in_img_alt { Some(true) } else { None }, "kw_img_alt", String::new());
    add(if page.internal_links >= 3 { Some(true) } else { None }, "internal_links", format!("{}", page.internal_links));
    add(if page.external_links >= 1 { Some(true) } else { None }, "external_links", format!("{}", page.external_links));
    add(if page.schema_types.is_empty() { if bench.with_schema * 2 > bench.pages && bench.pages > 0 { Some(false) } else { None } } else { Some(true) }, "schema", page.schema_types.join(", "));
    add(Some(page.has_canonical), "canonical", String::new());
    add(Some(page.has_viewport), "viewport", String::new());
    add(if page.has_og { Some(true) } else { None }, "open_graph", String::new());
    add(if page.ms > 0 && page.ms <= 1500 { Some(true) } else if page.ms <= 3000 { None } else { Some(false) }, "speed", format!("{} ms", page.ms));
    add(Some(page.url.starts_with("https://")), "https", String::new());

    // Terms used by at least 40% of top pages (min 2) and not on this page.
    let mut df: HashMap<&str, usize> = HashMap::new();
    for c in &ok {
        for t in c.terms.keys() {
            *df.entry(t.as_str()).or_default() += 1;
        }
    }
    let kw_l = fold(keyword);
    let need = ((ok.len() as f64 * 0.4).ceil() as usize).max(2);
    let mut missing: Vec<(String, usize)> = df
        .into_iter()
        .filter(|(t, n)| *n >= need && !page.terms.contains_key(*t) && !kw_l.contains(&fold(t)))
        .map(|(t, n)| (t.to_string(), n))
        .collect();
    missing.sort_by(|a, b| b.1.cmp(&a.1).then(b.0.contains(' ').cmp(&a.0.contains(' '))).then(a.0.cmp(&b.0)));
    missing.truncate(40);

    let (mut pts, mut max) = (0.0_f64, 0.0_f64);
    for c in &checks {
        max += 1.0;
        pts += match c.status.as_str() { "pass" => 1.0, "warn" => 0.5, _ => 0.0 };
    }
    let score = if max > 0.0 { (pts / max * 100.0).round() as u32 } else { 0 };
    Analysis { keyword: keyword.to_string(), page, competitors, benchmark: bench, checks, missing_terms: missing, score, note: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<html lang="tr"><head><title>Araç Kiralama İstanbul | Uygun Fiyat</title>
        <meta name="description" content="İstanbul'da uygun araç kiralama.">
        <meta name="viewport" content="width=device-width"><link rel="canonical" href="https://a.com/arac-kiralama">
        <script type="application/ld+json">{"@context":"https://schema.org","@graph":[{"@type":"LocalBusiness"},{"@type":"FAQPage"}]}</script>
        </head><body><h1>İstanbul Araç Kiralama</h1><p>Araç kiralama hizmetimiz ile ekonomik araç kiralama yapın.</p>
        <h2>Neden biz?</h2><img src="x.png" alt="araç kiralama ofisi"><img src="y.png">
        <a href="/fiyatlar">f</a><a href="https://b.com">b</a><script>var araç = 1;</script></body></html>"#;

    #[test]
    fn analyzes_page() {
        let p = analyze_html("https://a.com/arac-kiralama", PAGE, "araç kiralama");
        assert!(p.kw_in_title && p.kw_title_start && p.kw_in_description && p.kw_in_h1 && p.kw_in_url && p.kw_in_img_alt);
        assert_eq!(p.keyword_count, 3); // h1 + 2 in paragraph, script ignored
        assert_eq!(p.schema_types, vec!["FAQPage", "LocalBusiness"]);
        assert_eq!((p.images, p.images_without_alt, p.internal_links, p.external_links), (2, 1, 1, 1));
        assert!(p.terms.contains_key("ekonomik"));
    }

    #[test]
    fn finds_missing_terms() {
        let me = analyze_html("https://a.com/", "<title>x</title><body>araç kiralama</body>", "araç kiralama");
        let c = |u: &str| analyze_html(u, &format!("<body>{}</body>", "araç kiralama sigorta teslimat havalimanı fiyat ".repeat(20)), "araç kiralama");
        let a = build("araç kiralama", me, vec![c("https://b.com/"), c("https://c.com/"), c("https://d.com/")]);
        let terms: Vec<&str> = a.missing_terms.iter().map(|t| t.0.as_str()).collect();
        assert!(terms.contains(&"sigorta") && terms.contains(&"havalimanı"));
        assert!(!terms.contains(&"araç"));
        assert!(a.score < 60);
    }

    #[test]
    fn turkish_lower() {
        assert_eq!(lower("İSTANBUL"), "istanbul");
        assert_eq!(lower("IĞDIR"), "ığdır");
        assert_eq!(lower_lang("Insurance", "en-US"), "insurance");
    }

    #[test]
    fn capital_i_matches() {
        let p = analyze_html("https://a.com/", "<html lang=en><title>Insurance Quotes</title><body>Insurance quotes here</body></html>", "insurance quotes");
        assert!(p.kw_in_title && p.kw_title_start && p.kw_in_first_100);
        assert!(p.terms.contains_key("insurance"));
        let p = analyze_html("https://a.com/", "<title>Istanbul Oto</title><body>x</body>", "istanbul oto");
        assert!(p.kw_in_title);
    }
}
