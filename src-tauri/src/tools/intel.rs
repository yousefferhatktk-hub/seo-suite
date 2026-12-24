//! Site intelligence: one report per domain that pulls together DNS and e-mail
//! records, registration (RDAP), the TLS certificate, security headers,
//! technology fingerprints, popularity (Tranco), archive age (Wayback),
//! reputation lists (Google Safe Browsing, phishing / malware domain lists),
//! subdomains from certificate transparency (crt.sh) with dangling-CNAME
//! detection, and - for the user's own site only - a check for files that
//! should never be public (.git, .env, phpinfo, backups...).
//!
//! Every finding becomes a `Check` with a status and, where possible, a
//! ready-to-paste fix, so the UI and the action plan can work from one list.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

fn client(timeout: u64) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout))
        .user_agent(UA)
        .build()
        .expect("client")
}

// ---------------------------------------------------------------- types

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Check {
    /// dns | domain | https | headers | speed | reputation | exposure | subdomains | tech
    pub group: String,
    /// i18n key suffix, e.g. "spf" -> UI key "ic_spf".
    pub code: String,
    /// ok | warn | bad | info | skip
    pub status: String,
    /// Short value shown next to the label (record text, days left...).
    pub value: String,
    /// Ready-to-paste fix (DNS record, .htaccess / nginx lines), if any.
    pub fix: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Dns {
    pub a: Vec<String>,
    pub aaaa: Vec<String>,
    pub ns: Vec<String>,
    pub mx: Vec<String>,
    pub txt: Vec<String>,
    pub caa: Vec<String>,
    pub dmarc: Option<String>,
    pub nxdomain: bool,
    /// DNS-over-HTTPS was unreachable; records are unknown.
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Whois {
    pub registrar: String,
    pub created: String,
    pub expires: String,
    pub age_days: Option<i64>,
    pub expires_in_days: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Ssl {
    pub valid: bool,
    pub issuer: String,
    pub subject: String,
    pub not_after: String,
    pub days_left: Option<i64>,
    pub protocol: String,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct HttpInfo {
    pub final_url: String,
    pub status: u16,
    pub ms: u64,
    pub bytes: usize,
    pub server: String,
    pub powered_by: String,
    pub encoding: String,
    pub headers: Vec<(String, String)>,
    pub http_to_https: Option<bool>,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Sub {
    pub name: String,
    pub cname: String,
    pub dangling: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Intel {
    pub domain: String,
    pub own: bool,
    pub at: String,
    pub score: u32,
    pub grade: String,
    pub ip: String,
    pub dns: Dns,
    pub whois: Option<Whois>,
    pub ssl: Option<Ssl>,
    pub http: HttpInfo,
    pub tech: Vec<String>,
    pub tranco: Option<u64>,
    /// Rank change over ~30 days (negative = better).
    pub tranco_change: Option<i64>,
    pub first_archived: Option<String>,
    pub subdomains: Vec<Sub>,
    pub checks: Vec<Check>,
    /// Sources that failed or were skipped, for transparency.
    pub notes: Vec<String>,
}

fn chk(group: &str, code: &str, status: &str, value: impl Into<String>, fix: impl Into<String>) -> Check {
    Check { group: group.into(), code: code.into(), status: status.into(), value: value.into(), fix: fix.into() }
}

// ---------------------------------------------------------------- DNS over HTTPS

#[derive(Deserialize)]
struct DohAnswer {
    #[serde(rename = "type")]
    kind: u16,
    data: String,
}

#[derive(Deserialize)]
struct DohResp {
    #[serde(rename = "Status")]
    status: i32,
    #[serde(rename = "Answer", default)]
    answer: Vec<DohAnswer>,
}

/// Returns (rcode, answers of the requested type). Tries Google, then Cloudflare.
pub async fn doh(http: &reqwest::Client, name: &str, rtype: &str) -> Result<(i32, Vec<String>), String> {
    let want: u16 = match rtype {
        "A" => 1,
        "NS" => 2,
        "CNAME" => 5,
        "MX" => 15,
        "TXT" => 16,
        "AAAA" => 28,
        "CAA" => 257,
        _ => 0,
    };
    let mut last = String::new();
    for base in ["https://dns.google/resolve", "https://cloudflare-dns.com/dns-query"] {
        let r = http
            .get(base)
            .query(&[("name", name), ("type", rtype)])
            .header("accept", "application/dns-json")
            .send()
            .await;
        match r {
            Ok(r) if r.status().is_success() => match r.json::<DohResp>().await {
                Ok(d) => {
                    let v = d
                        .answer
                        .into_iter()
                        .filter(|a| want == 0 || a.kind == want)
                        .map(|a| a.data.trim_end_matches('.').trim_matches('"').replace("\" \"", ""))
                        .collect();
                    return Ok((d.status, v));
                }
                Err(e) => last = e.to_string(),
            },
            Ok(r) => last = format!("HTTP {}", r.status()),
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

async fn dns_all(http: &reqwest::Client, domain: &str) -> Dns {
    let dmarc_name = format!("_dmarc.{domain}");
    let (a, aaaa, ns, mx, txt, caa, dmarc) = tokio::join!(
        doh(http, domain, "A"),
        doh(http, domain, "AAAA"),
        doh(http, domain, "NS"),
        doh(http, domain, "MX"),
        doh(http, domain, "TXT"),
        doh(http, domain, "CAA"),
        doh(http, &dmarc_name, "TXT"),
    );
    let nxdomain = matches!(&a, Ok((3, _)));
    let error = [&a, &ns, &mx, &txt].iter().find_map(|r| r.as_ref().err().cloned());
    let v = |r: Result<(i32, Vec<String>), String>| r.map(|x| x.1).unwrap_or_default();
    let mut mx = v(mx);
    mx.sort_by_key(|m| m.split_whitespace().next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0));
    Dns {
        a: v(a),
        aaaa: v(aaaa),
        ns: v(ns),
        mx,
        txt: v(txt),
        caa: v(caa),
        dmarc: v(dmarc).into_iter().find(|t| t.to_ascii_lowercase().starts_with("v=dmarc1")),
        nxdomain,
        error,
    }
}

// ---------------------------------------------------------------- RDAP

pub fn parse_rdap(v: &Value, today: chrono::NaiveDate) -> Whois {
    let mut w = Whois::default();
    for e in v["events"].as_array().cloned().unwrap_or_default() {
        let date = e["eventDate"].as_str().unwrap_or("").to_string();
        match e["eventAction"].as_str().unwrap_or("") {
            "registration" => w.created = date,
            "expiration" => w.expires = date,
            _ => {}
        }
    }
    for ent in v["entities"].as_array().cloned().unwrap_or_default() {
        let is_reg = ent["roles"].as_array().map(|r| r.iter().any(|x| x == "registrar")).unwrap_or(false);
        if !is_reg {
            continue;
        }
        if let Some(items) = ent["vcardArray"][1].as_array() {
            if let Some(f) = items.iter().find(|x| x[0] == "fn") {
                w.registrar = f[3].as_str().unwrap_or("").to_string();
            }
        }
    }
    let day = |s: &str| chrono::NaiveDate::parse_from_str(s.get(..10).unwrap_or(""), "%Y-%m-%d").ok();
    w.age_days = day(&w.created).map(|d| (today - d).num_days());
    w.expires_in_days = day(&w.expires).map(|d| (d - today).num_days());
    w
}

async fn rdap(http: &reqwest::Client, domain: &str) -> Result<Whois, String> {
    let r = http.get(format!("https://rdap.org/domain/{domain}")).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("RDAP HTTP {}", r.status()));
    }
    let v: Value = r.json().await.map_err(|e| e.to_string())?;
    Ok(parse_rdap(&v, chrono::Utc::now().date_naive()))
}

// ---------------------------------------------------------------- TLS certificate

async fn ssl_info(domain: &str) -> Ssl {
    match ssl_inner(domain).await {
        Ok(s) => s,
        Err(e) => Ssl { valid: false, error: Some(e), ..Default::default() },
    }
}

#[allow(deprecated)]
async fn ssl_inner(domain: &str) -> Result<Ssl, String> {
    use rustls::pki_types::ServerName;
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    // Windows store too, so antivirus / company HTTPS inspection is not
    // reported as a broken certificate.
    #[cfg(not(target_os = "android"))]
    for c in rustls_native_certs::load_native_certs().certs {
        let _ = roots.add(c);
    }
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(cfg));
    let tcp = tokio::time::timeout(Duration::from_secs(10), tokio::net::TcpStream::connect((domain, 443)))
        .await
        .map_err(|_| "timeout".to_string())?
        .map_err(|e| e.to_string())?;
    let name = ServerName::try_from(domain.to_string()).map_err(|e| e.to_string())?;
    let tls = tokio::time::timeout(Duration::from_secs(10), connector.connect(name, tcp))
        .await
        .map_err(|_| "timeout".to_string())?
        .map_err(|e| e.to_string())?;
    let (_, conn) = tls.get_ref();
    let protocol = conn.protocol_version().map(|p| format!("{p:?}").replace('_', ".")).unwrap_or_default();
    let der = conn.peer_certificates().and_then(|c| c.first()).ok_or("no certificate")?.as_ref().to_vec();
    drop(tls);
    let (_, cert) = x509_parser::parse_x509_certificate(&der).map_err(|e| e.to_string())?;
    let not_after = cert.validity().not_after.timestamp();
    let now = chrono::Utc::now().timestamp();
    let issuer: String = {
        let n = cert.issuer();
        let v = n.iter_organization().next().or_else(|| n.iter_common_name().next()).and_then(|a| a.as_str().ok()).unwrap_or("").to_string();
        v
    };
    let subject: String = {
        let v = cert.subject().iter_common_name().next().and_then(|a| a.as_str().ok()).unwrap_or("").to_string();
        v
    };
    let out = Ssl {
        valid: true,
        issuer,
        subject,
        not_after: chrono::DateTime::from_timestamp(not_after, 0).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default(),
        days_left: Some((not_after - now) / 86_400),
        protocol,
        error: None,
    };
    Ok(out)
}

// ---------------------------------------------------------------- HTTP + page

async fn fetch_home(http: &reqwest::Client, domain: &str) -> (HttpInfo, String) {
    let mut info = HttpInfo::default();
    let t = Instant::now();
    let r = http.get(format!("https://{domain}/")).send().await;
    let r = match r {
        Ok(r) => r,
        Err(_) => match http.get(format!("http://{domain}/")).send().await {
            Ok(r) => r,
            Err(e) => {
                info.error = Some(e.to_string());
                return (info, String::new());
            }
        },
    };
    info.ms = t.elapsed().as_millis() as u64;
    info.status = r.status().as_u16();
    info.final_url = r.url().to_string();
    let h = r.headers();
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    info.server = get("server");
    info.powered_by = get("x-powered-by");
    for k in [
        "strict-transport-security",
        "content-security-policy",
        "x-frame-options",
        "x-content-type-options",
        "referrer-policy",
        "permissions-policy",
        "cache-control",
        "x-robots-tag",
        "set-cookie",
        "cf-ray",
        "x-vercel-id",
        "x-served-by",
    ] {
        let v = get(k);
        if !v.is_empty() {
            info.headers.push((k.into(), v));
        }
    }
    let body = r.text().await.unwrap_or_default();
    info.bytes = body.len();
    // Separate header-only probe: the client cannot decode a compressed body.
    if let Ok(r) = http.get(&info.final_url).header("accept-encoding", "gzip, br").send().await {
        info.encoding = r.headers().get("content-encoding").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    }
    // http -> https redirect check (no redirect following)
    let noredir = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .user_agent(UA)
        .build()
        .expect("client");
    if let Ok(r) = noredir.get(format!("http://{domain}/")).send().await {
        let loc = r.headers().get("location").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        info.http_to_https = Some(r.status().is_redirection() && loc.starts_with("https://"));
    }
    (info, body)
}

/// Technology fingerprints from headers and HTML.
pub fn detect_tech(info: &HttpInfo, html: &str) -> Vec<String> {
    let low = html.to_ascii_lowercase();
    let hdr = |k: &str| info.headers.iter().any(|(n, _)| n == k);
    let cookies = info.headers.iter().filter(|(n, _)| n == "set-cookie").map(|(_, v)| v.to_ascii_lowercase()).collect::<String>();
    let mut out = BTreeSet::new();
    let gen = regex::Regex::new(r#"(?i)<meta[^>]+name=["']generator["'][^>]+content=["']([^"']+)"#).unwrap();
    if let Some(c) = gen.captures(html) {
        out.insert(c[1].trim().to_string());
    }
    let sigs: &[(&str, &str)] = &[
        ("wp-content/", "WordPress"),
        ("cdn.shopify.com", "Shopify"),
        ("static.wixstatic.com", "Wix"),
        ("squarespace.com", "Squarespace"),
        ("/media/jui/", "Joomla"),
        ("drupal-settings-json", "Drupal"),
        ("ideasoft", "IdeaSoft"),
        ("ticimax", "Ticimax"),
        ("tsoft", "T-Soft"),
        ("opencart", "OpenCart"),
        ("prestashop", "PrestaShop"),
        ("woocommerce", "WooCommerce"),
        ("elementor", "Elementor"),
        ("__next_data__", "Next.js"),
        ("/_nuxt/", "Nuxt"),
        ("data-reactroot", "React"),
        ("ng-version", "Angular"),
        ("googletagmanager.com/gtm.js", "Google Tag Manager"),
        ("gtag/js", "Google Analytics"),
        ("mc.yandex.ru/metrika", "Yandex Metrica"),
        ("connect.facebook.net", "Meta Pixel"),
        ("hotjar", "Hotjar"),
        ("fonts.googleapis.com", "Google Fonts"),
        ("recaptcha", "reCAPTCHA"),
        ("cdn.jsdelivr.net", "jsDelivr"),
        ("bootstrap", "Bootstrap"),
        ("tailwind", "Tailwind CSS"),
        ("yoast", "Yoast SEO"),
        ("rank-math", "Rank Math"),
        ("schema.org", "Schema.org"),
    ];
    for (needle, name) in sigs {
        if low.contains(needle) {
            out.insert((*name).to_string());
        }
    }
    let ver = regex::Regex::new(r"(?i)jquery[.-]?(\d+\.\d+(?:\.\d+)?)(?:\.min)?\.js|jquery\.(?:min\.)?js\?ver=(\d+\.\d+(?:\.\d+)?)").unwrap();
    if let Some(c) = ver.captures(html) {
        let v = c.get(1).or(c.get(2)).map(|m| m.as_str()).unwrap_or("");
        out.insert(format!("jQuery {v}"));
    } else if low.contains("jquery") {
        out.insert("jQuery".into());
    }
    if hdr("cf-ray") || info.server.eq_ignore_ascii_case("cloudflare") {
        out.insert("Cloudflare".into());
    }
    if hdr("x-vercel-id") {
        out.insert("Vercel".into());
    }
    if cookies.contains("phpsessid") || info.powered_by.to_ascii_lowercase().contains("php") {
        out.insert("PHP".into());
    }
    if cookies.contains("asp.net") || info.powered_by.contains("ASP.NET") {
        out.insert("ASP.NET".into());
    }
    let s = info.server.to_ascii_lowercase();
    for (k, n) in [("nginx", "nginx"), ("apache", "Apache"), ("litespeed", "LiteSpeed"), ("iis", "IIS"), ("openresty", "OpenResty")] {
        if s.contains(k) {
            out.insert(n.into());
        }
    }
    out.into_iter().collect()
}

/// `http://` resources loaded by an https page (mixed content).
pub fn mixed_content(html: &str) -> usize {
    let re = regex::Regex::new(r#"(?i)<(?:img|script|link|iframe|source|video|audio)\b[^>]+(?:src|href)=["']http://"#).unwrap();
    re.find_iter(html).count()
}

fn old_jquery(tech: &[String]) -> Option<String> {
    for t in tech {
        if let Some(v) = t.strip_prefix("jQuery ") {
            let mut it = v.split('.').map(|x| x.parse::<u32>().unwrap_or(0));
            let (a, b) = (it.next().unwrap_or(0), it.next().unwrap_or(0));
            if a < 3 || (a == 3 && b < 5) {
                return Some(v.to_string());
            }
        }
    }
    None
}

// ---------------------------------------------------------------- popularity & age

async fn tranco(http: &reqwest::Client, domain: &str) -> Result<(Option<u64>, Option<i64>), String> {
    let v: Value = http
        .get(format!("https://tranco-list.eu/api/ranks/domain/{domain}"))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let ranks: Vec<i64> = v["ranks"].as_array().cloned().unwrap_or_default().iter().filter_map(|r| r["rank"].as_i64()).collect();
    let now = ranks.first().copied();
    let then = ranks.get(29).or(ranks.last()).copied();
    Ok((now.map(|x| x as u64), now.zip(then).map(|(a, b)| a - b)))
}

async fn wayback_first(http: &reqwest::Client, domain: &str) -> Result<Option<String>, String> {
    let v: Value = http
        .get("https://web.archive.org/cdx/search/cdx")
        .query(&[("url", domain), ("limit", "1"), ("output", "json"), ("fl", "timestamp")])
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    Ok(v[1][0].as_str().filter(|s| s.len() >= 8).map(|s| format!("{}-{}-{}", &s[0..4], &s[4..6], &s[6..8])))
}

// ---------------------------------------------------------------- reputation

type ListCache = Mutex<HashMap<&'static str, (Instant, Arc<HashSet<String>>)>>;
static LISTS: std::sync::OnceLock<ListCache> = std::sync::OnceLock::new();

/// Public domain blocklists, cached in memory for 12 hours.
async fn blocklist(http: &reqwest::Client, name: &'static str, urls: &[&str]) -> Result<Arc<HashSet<String>>, String> {
    let cache = LISTS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some((t, set)) = cache.lock().get(name) {
        if t.elapsed() < Duration::from_secs(12 * 3600) {
            return Ok(set.clone());
        }
    }
    let mut last = String::new();
    for u in urls {
        match http.get(*u).send().await {
            Ok(r) if r.status().is_success() => {
                let text = r.text().await.map_err(|e| e.to_string())?;
                let set: HashSet<String> = text
                    .lines()
                    .map(|l| l.trim())
                    .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('!'))
                    .map(|l| l.trim_start_matches("0.0.0.0 ").to_ascii_lowercase())
                    .collect();
                let set = Arc::new(set);
                cache.lock().insert(name, (Instant::now(), set.clone()));
                return Ok(set);
            }
            Ok(r) => last = format!("HTTP {}", r.status()),
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

async fn safe_browsing(http: &reqwest::Client, key: &str, domain: &str) -> Result<Vec<String>, String> {
    let body = serde_json::json!({
        "client": {"clientId": "seo-suite", "clientVersion": env!("CARGO_PKG_VERSION")},
        "threatInfo": {
            "threatTypes": ["MALWARE", "SOCIAL_ENGINEERING", "UNWANTED_SOFTWARE", "POTENTIALLY_HARMFUL_APPLICATION"],
            "platformTypes": ["ANY_PLATFORM"],
            "threatEntryTypes": ["URL"],
            "threatEntries": [{"url": format!("http://{domain}/")}, {"url": format!("https://{domain}/")}]
        }
    });
    let r = http
        .post(format!("https://safebrowsing.googleapis.com/v4/threatMatches:find?key={key}"))
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = r.status();
    let v: Value = r.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(v["error"]["message"].as_str().unwrap_or("Safe Browsing error").to_string());
    }
    let mut kinds: Vec<String> = v["matches"].as_array().cloned().unwrap_or_default().iter().filter_map(|m| m["threatType"].as_str().map(String::from)).collect();
    kinds.dedup();
    Ok(kinds)
}

// ---------------------------------------------------------------- subdomains

pub fn parse_crtsh(v: &Value, domain: &str) -> Vec<String> {
    let mut set = BTreeSet::new();
    for e in v.as_array().cloned().unwrap_or_default() {
        for n in e["name_value"].as_str().unwrap_or("").lines() {
            let n = n.trim().trim_start_matches("*.").to_ascii_lowercase();
            if n != domain && n.ends_with(&format!(".{domain}")) && !n.contains('@') {
                set.insert(n);
            }
        }
    }
    set.into_iter().collect()
}

async fn subdomains(http: &reqwest::Client, domain: &str) -> Result<Vec<Sub>, String> {
    let v: Value = client(60)
        .get("https://crt.sh/")
        .query(&[("q", format!("%.{domain}")), ("output", "json".into()), ("exclude", "expired".into())])
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let names: Vec<String> = parse_crtsh(&v, domain).into_iter().take(150).collect();
    // CNAME + dangling check for up to 60 names, 8 at a time.
    let sem = Arc::new(tokio::sync::Semaphore::new(8));
    let mut set = tokio::task::JoinSet::new();
    for (i, n) in names.iter().enumerate() {
        let (http, n, sem) = (http.clone(), n.clone(), sem.clone());
        set.spawn(async move {
            if i >= 60 {
                return (i, Sub { name: n, ..Default::default() });
            }
            let _p = sem.acquire().await;
            let cname = doh(&http, &n, "CNAME").await.ok().and_then(|(_, v)| v.into_iter().next()).unwrap_or_default();
            let dangling = if cname.is_empty() {
                false
            } else {
                matches!(doh(&http, &cname, "A").await, Ok((3, _)))
            };
            (i, Sub { name: n, cname, dangling })
        });
    }
    let mut out = vec![Sub::default(); names.len()];
    while let Some(Ok((i, s))) = set.join_next().await {
        out[i] = s;
    }
    Ok(out)
}

// ---------------------------------------------------------------- exposed files (own site only)

/// (path, code, how to recognise a real hit in the body)
const EXPOSURE: &[(&str, &str, &str)] = &[
    ("/.git/HEAD", "git", "ref:"),
    ("/.env", "env", "="),
    ("/phpinfo.php", "phpinfo", "PHP Version"),
    ("/info.php", "phpinfo", "PHP Version"),
    ("/server-status", "server_status", "Apache Server Status"),
    ("/wp-config.php.bak", "backup", "DB_PASSWORD"),
    ("/wp-config.php~", "backup", "DB_PASSWORD"),
    ("/.DS_Store", "ds_store", "Bud1"),
    ("/wp-content/uploads/", "dirlist", "Index of /"),
    ("/backup.sql", "backup", "CREATE TABLE"),
    ("/db.sql", "backup", "CREATE TABLE"),
];

async fn exposure(domain: &str) -> Vec<(String, String)> {
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .user_agent(UA)
        .build()
        .expect("client");
    let mut set = tokio::task::JoinSet::new();
    for (path, code, needle) in EXPOSURE {
        let (http, url) = (http.clone(), format!("https://{domain}{path}"));
        set.spawn(async move {
            let r = http.get(&url).send().await.ok()?;
            if r.status().as_u16() != 200 {
                return None;
            }
            let body = r.text().await.ok()?;
            let head: String = body.chars().take(20_000).collect();
            let low = head.to_ascii_lowercase();
            // Soft-404 pages are HTML; real hits are not (except listings/phpinfo).
            let html = low.contains("<html") || low.contains("<!doctype");
            let hit = head.contains(needle) && (!html || matches!(*code, "phpinfo" | "server_status" | "dirlist"));
            hit.then(|| (code.to_string(), url))
        });
    }
    let mut out = vec![];
    while let Some(r) = set.join_next().await {
        if let Ok(Some(x)) = r {
            out.push(x);
        }
    }
    out.sort();
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

// ---------------------------------------------------------------- run

pub struct Options {
    pub own: bool,
    pub google_key: String,
}

pub async fn run(domain: &str, opt: Options) -> Intel {
    let domain = domain.trim().trim_start_matches("www.").to_ascii_lowercase();
    let http = client(25);
    let mut it = Intel { domain: domain.clone(), own: opt.own, at: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(), ..Default::default() };

    let phish = ["https://malware-filter.gitlab.io/malware-filter/phishing-filter-domains.txt", "https://curbengh.github.io/malware-filter/phishing-filter-domains.txt"];
    let urlhaus = ["https://malware-filter.gitlab.io/malware-filter/urlhaus-filter-domains.txt", "https://curbengh.github.io/malware-filter/urlhaus-filter-domains.txt"];
    let (dns, whois, ssl, (http_info, html), tr, wb, subs, ph, uh, sb, exp) = tokio::join!(
        dns_all(&http, &domain),
        rdap(&http, &domain),
        ssl_info(&domain),
        fetch_home(&http, &domain),
        tranco(&http, &domain),
        wayback_first(&http, &domain),
        subdomains(&http, &domain),
        blocklist(&http, "phishing", &phish),
        blocklist(&http, "urlhaus", &urlhaus),
        async {
            if opt.google_key.trim().is_empty() {
                None
            } else {
                Some(safe_browsing(&http, opt.google_key.trim(), &domain).await)
            }
        },
        async {
            if opt.own {
                exposure(&domain).await
            } else {
                vec![]
            }
        },
    );
    it.ip = dns.a.first().cloned().unwrap_or_default();
    it.tech = detect_tech(&http_info, &html);
    let mixed = if http_info.final_url.starts_with("https://") { mixed_content(&html) } else { 0 };

    let mut c: Vec<Check> = vec![];

    // --- DNS / e-mail
    if let Some(e) = &dns.error {
        it.notes.push(format!("DNS: {e}"));
    } else {
        dns_checks(&mut c, &dns, &domain);
    }

    // --- domain registration
    match &whois {
        Ok(w) => {
            if let Some(d) = w.expires_in_days {
                let st = if d < 30 { "bad" } else if d < 60 { "warn" } else { "ok" };
                c.push(chk("domain", "expiry", st, format!("{} ({d})", w.expires.get(..10).unwrap_or("")), ""));
            }
            if let Some(a) = w.age_days {
                c.push(chk("domain", "age", "info", format!("{:.1}", a as f64 / 365.25), ""));
            }
            it.whois = Some(w.clone());
        }
        Err(e) => it.notes.push(format!("RDAP: {e}")),
    }
    match tr {
        Ok((rank, change)) => {
            it.tranco = rank;
            it.tranco_change = change;
            c.push(chk("domain", "tranco", "info", rank.map(|r| r.to_string()).unwrap_or_default(), ""));
        }
        Err(e) => it.notes.push(format!("Tranco: {e}")),
    }
    match wb {
        Ok(f) => {
            it.first_archived = f.clone();
            c.push(chk("domain", "archive", "info", f.unwrap_or_default(), ""));
        }
        Err(e) => it.notes.push(format!("Wayback: {e}")),
    }

    // --- HTTPS
    c.push(if ssl.valid {
        let d = ssl.days_left.unwrap_or(0);
        let st = if d < 7 { "bad" } else if d < 21 { "warn" } else { "ok" };
        chk("https", "ssl", st, format!("{} · {} ({d}) · {}", ssl.issuer, ssl.not_after, ssl.protocol), "")
    } else {
        chk("https", "ssl_invalid", "bad", ssl.error.clone().unwrap_or_default(), "")
    });
    it.ssl = Some(ssl);
    match http_info.http_to_https {
        Some(true) => c.push(chk("https", "http_redirect", "ok", "301 → https", "")),
        Some(false) => c.push(chk(
            "https",
            "http_redirect",
            "bad",
            "",
            format!("# .htaccess (Apache)\nRewriteEngine On\nRewriteCond %{{HTTPS}} off\nRewriteRule ^ https://%{{HTTP_HOST}}%{{REQUEST_URI}} [L,R=301]\n\n# nginx\nserver {{ listen 80; server_name {domain} www.{domain}; return 301 https://$host$request_uri; }}"),
        )),
        None => {}
    }
    if mixed > 0 {
        c.push(chk("https", "mixed", "warn", mixed.to_string(), "<meta http-equiv=\"Content-Security-Policy\" content=\"upgrade-insecure-requests\">"));
    } else if http_info.final_url.starts_with("https://") {
        c.push(chk("https", "mixed", "ok", "0", ""));
    }

    // --- security headers
    let hv = |k: &str| http_info.headers.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
    if http_info.error.is_none() {
        let hdr = |code: &str, key: &str, missing: &str, apache: &str, nginx: &str| -> Check {
            match hv(key) {
                Some(v) => chk("headers", code, "ok", v, ""),
                None => chk("headers", code, missing, "", format!("# .htaccess (Apache)\nHeader always set {apache}\n\n# nginx\nadd_header {nginx} always;")),
            }
        };
        c.push(hdr("hsts", "strict-transport-security", "warn", "Strict-Transport-Security \"max-age=31536000; includeSubDomains\"", "Strict-Transport-Security \"max-age=31536000; includeSubDomains\""));
        c.push(hdr("xcto", "x-content-type-options", "warn", "X-Content-Type-Options \"nosniff\"", "X-Content-Type-Options \"nosniff\""));
        let csp = hv("content-security-policy").unwrap_or_default();
        if csp.contains("frame-ancestors") {
            c.push(chk("headers", "xfo", "ok", "CSP frame-ancestors", ""));
        } else {
            c.push(hdr("xfo", "x-frame-options", "warn", "X-Frame-Options \"SAMEORIGIN\"", "X-Frame-Options \"SAMEORIGIN\""));
        }
        c.push(hdr("referrer", "referrer-policy", "info", "Referrer-Policy \"strict-origin-when-cross-origin\"", "Referrer-Policy \"strict-origin-when-cross-origin\""));
        c.push(hdr("csp", "content-security-policy", "info", "Content-Security-Policy \"upgrade-insecure-requests\"", "Content-Security-Policy \"upgrade-insecure-requests\""));
        c.push(hdr("permissions", "permissions-policy", "info", "Permissions-Policy \"camera=(), microphone=(), geolocation=()\"", "Permissions-Policy \"camera=(), microphone=(), geolocation=()\""));
        let leak = regex::Regex::new(r"\d+\.\d+").unwrap();
        if leak.is_match(&http_info.server) || !http_info.powered_by.is_empty() {
            c.push(chk(
                "headers",
                "version_leak",
                "warn",
                format!("{} {}", http_info.server, http_info.powered_by).trim().to_string(),
                "# Apache (httpd.conf)\nServerTokens Prod\nServerSignature Off\nHeader unset X-Powered-By\n\n# nginx\nserver_tokens off;\n\n# php.ini\nexpose_php = Off",
            ));
        }
        if let Some(x) = hv("x-robots-tag").filter(|x| x.to_ascii_lowercase().contains("noindex")) {
            c.push(chk("headers", "xrobots_noindex", "bad", x, ""));
        }
    }

    // --- speed
    if http_info.error.is_none() {
        let st = if http_info.ms > 1800 { "bad" } else if http_info.ms > 800 { "warn" } else { "ok" };
        c.push(chk("speed", "ttfb", st, format!("{} ms", http_info.ms), ""));
        let enc = http_info.encoding.to_ascii_lowercase();
        c.push(if enc.contains("br") || enc.contains("gzip") || enc.contains("zstd") {
            chk("speed", "compression", "ok", http_info.encoding.clone(), "")
        } else {
            chk(
                "speed",
                "compression",
                "warn",
                "",
                "# .htaccess (Apache)\n<IfModule mod_deflate.c>\n  AddOutputFilterByType DEFLATE text/html text/css application/javascript application/json image/svg+xml\n</IfModule>\n\n# nginx\ngzip on;\ngzip_types text/css application/javascript application/json image/svg+xml;",
            )
        });
        c.push(chk("speed", "html_size", if http_info.bytes > 500_000 { "warn" } else { "ok" }, format!("{} KB", http_info.bytes / 1024), ""));
    } else {
        c.push(chk("speed", "down", "bad", http_info.error.clone().unwrap_or_default(), ""));
    }

    // --- reputation
    match sb {
        None => c.push(chk("reputation", "safebrowsing", "skip", "", "")),
        Some(Ok(k)) if k.is_empty() => c.push(chk("reputation", "safebrowsing", "ok", "", "")),
        Some(Ok(k)) => c.push(chk("reputation", "safebrowsing", "bad", k.join(", "), "")),
        Some(Err(e)) => {
            it.notes.push(format!("Safe Browsing: {e}"));
            c.push(chk("reputation", "safebrowsing", "skip", "", ""));
        }
    }
    for (code, res) in [("phishing", ph), ("malware", uh)] {
        match res {
            Ok(set) => {
                let hit = set.contains(&domain) || set.contains(&format!("www.{domain}"));
                c.push(chk("reputation", code, if hit { "bad" } else { "ok" }, "", ""));
            }
            Err(e) => it.notes.push(format!("{code} list: {e}")),
        }
    }

    // --- subdomains
    match subs {
        Ok(s) => {
            let dead: Vec<String> = s.iter().filter(|x| x.dangling).map(|x| format!("{} → {}", x.name, x.cname)).collect();
            c.push(chk("subdomains", "subdomains", "info", s.len().to_string(), ""));
            c.push(if dead.is_empty() { chk("subdomains", "dangling", "ok", "", "") } else { chk("subdomains", "dangling", "bad", dead.join("\n"), "") });
            it.subdomains = s;
        }
        Err(e) => it.notes.push(format!("crt.sh: {e}")),
    }

    // --- exposure (own site only)
    if opt.own {
        if exp.is_empty() {
            c.push(chk("exposure", "exposed_none", "ok", "", ""));
        }
        for (code, url) in exp {
            let fix = match code.as_str() {
                "git" => "# .htaccess\nRedirectMatch 404 /\\.git\n\n# nginx\nlocation ~ /\\.git { deny all; }",
                "env" => "# .htaccess\n<Files .env>\n  Require all denied\n</Files>\n\n# nginx\nlocation ~ /\\.env { deny all; }",
                "dirlist" => "# .htaccess\nOptions -Indexes\n\n# nginx\nautoindex off;",
                "server_status" => "# Apache: remove <Location /server-status> or limit it\n<Location /server-status>\n  Require local\n</Location>",
                _ => "",
            };
            c.push(chk("exposure", &format!("exposed_{code}"), "bad", url, fix));
        }
    }

    // --- tech
    if let Some(v) = old_jquery(&it.tech) {
        c.push(chk("tech", "old_jquery", "warn", format!("jQuery {v}"), ""));
    }
    if let Some(wp) = it.tech.iter().find(|t| t.starts_with("WordPress ")) {
        c.push(chk("tech", "wp_version", "info", wp.clone(), "// functions.php\nremove_action('wp_head', 'wp_generator');"));
    }

    it.checks = c;
    let (score, grade) = score(&it.checks);
    it.score = score;
    it.grade = grade;
    it.http = http_info;
    it.dns = dns;
    it
}

fn dns_checks(c: &mut Vec<Check>, dns: &Dns, domain: &str) {
    if dns.nxdomain {
        c.push(chk("dns", "nxdomain", "bad", "NXDOMAIN", ""));
    }
    c.push(if dns.ns.len() >= 2 { chk("dns", "ns", "ok", dns.ns.join(", "), "") } else { chk("dns", "ns", "warn", dns.ns.join(", "), "") });
    c.push(if dns.aaaa.is_empty() { chk("dns", "ipv6", "info", "", "") } else { chk("dns", "ipv6", "ok", dns.aaaa.join(", "), "") });
    let spf = dns.txt.iter().find(|t| t.to_ascii_lowercase().starts_with("v=spf1")).cloned();
    let has_mx = !dns.mx.is_empty();
    c.push(if has_mx { chk("dns", "mx", "ok", dns.mx.join(", "), "") } else { chk("dns", "mx", "info", "", "") });
    c.push(match &spf {
        Some(s) if s.contains("+all") => chk("dns", "spf_open", "bad", s.clone(), format!("{domain}.  TXT  \"v=spf1 include:_spf.example.com ~all\"")),
        Some(s) => chk("dns", "spf", "ok", s.clone(), ""),
        None if has_mx => chk("dns", "spf", "warn", "", format!("{domain}.  TXT  \"v=spf1 mx ~all\"")),
        None => chk("dns", "spf", "warn", "", format!("{domain}.  TXT  \"v=spf1 -all\"")),
    });
    c.push(match &dns.dmarc {
        Some(d) if d.replace(' ', "").contains("p=none") => chk("dns", "dmarc_none", "warn", d.clone(), format!("_dmarc.{domain}.  TXT  \"v=DMARC1; p=quarantine; rua=mailto:dmarc@{domain}\"")),
        Some(d) => chk("dns", "dmarc", "ok", d.clone(), ""),
        None => chk("dns", "dmarc", "warn", "", format!("_dmarc.{domain}.  TXT  \"v=DMARC1; p=quarantine; rua=mailto:dmarc@{domain}\"")),
    });
    c.push(if dns.caa.is_empty() {
        chk("dns", "caa", "info", "", format!("{domain}.  CAA  0 issue \"letsencrypt.org\""))
    } else {
        chk("dns", "caa", "ok", dns.caa.join(", "), "")
    });

}

pub fn score(checks: &[Check]) -> (u32, String) {
    let mut s: i64 = 100;
    for c in checks {
        s -= match (c.status.as_str(), c.group.as_str()) {
            ("bad", "reputation") | ("bad", "exposure") => 25,
            ("bad", _) => 12,
            ("warn", _) => 4,
            _ => 0,
        };
    }
    if checks.iter().any(|c| c.code == "nxdomain") {
        s = 0;
    } else if checks.iter().any(|c| c.code == "down") {
        s = s.min(40);
    }
    let s = s.clamp(0, 100) as u32;
    let g = match s {
        90..=100 => "A",
        80..=89 => "B",
        70..=79 => "C",
        55..=69 => "D",
        _ => "F",
    };
    (s, g.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rdap_parse() {
        let v: Value = serde_json::json!({
            "events": [
                {"eventAction": "registration", "eventDate": "2007-10-09T18:20:50Z"},
                {"eventAction": "expiration", "eventDate": "2028-10-09T18:20:50Z"}
            ],
            "entities": [{"roles": ["registrar"], "vcardArray": ["vcard", [["version", {}, "text", "4.0"], ["fn", {}, "text", "MarkMonitor Inc."]]]}]
        });
        let w = parse_rdap(&v, chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap());
        assert_eq!(w.registrar, "MarkMonitor Inc.");
        assert_eq!(w.expires_in_days, Some(669));
        assert!(w.age_days.unwrap() > 6900);
    }

    #[test]
    fn crtsh_parse() {
        let v: Value = serde_json::json!([
            {"name_value": "*.example.org\nexample.org"},
            {"name_value": "shop.example.org\nmail.example.org"},
            {"name_value": "evil.example.org.attacker.com"}
        ]);
        assert_eq!(parse_crtsh(&v, "example.org"), vec!["mail.example.org", "shop.example.org"]);
    }

    #[test]
    fn tech_and_mixed() {
        let info = HttpInfo { server: "nginx/1.18.0".into(), headers: vec![("cf-ray".into(), "x".into())], ..Default::default() };
        let html = r#"<meta name="generator" content="WordPress 6.4.2"><script src="/wp-includes/js/jquery/jquery.min.js?ver=3.4.1"></script><img src="http://x.com/a.png"><link href="/wp-content/x.css">"#;
        let t = detect_tech(&info, html);
        assert!(t.contains(&"WordPress 6.4.2".to_string()));
        assert!(t.contains(&"WordPress".to_string()));
        assert!(t.contains(&"jQuery 3.4.1".to_string()));
        assert!(t.contains(&"Cloudflare".to_string()));
        assert!(t.contains(&"nginx".to_string()));
        assert_eq!(old_jquery(&t), Some("3.4.1".into()));
        assert_eq!(mixed_content(html), 1);
    }

    #[tokio::test]
    #[ignore]
    async fn live() {
        let d = std::env::var("INTEL_DOMAIN").unwrap_or("github.com".into());
        let it = run(&d, Options { own: true, google_key: String::new() }).await;
        println!("{}", serde_json::to_string_pretty(&it.checks).unwrap());
        println!("score {} {} tech {:?} notes {:?} ssl {:?}", it.score, it.grade, it.tech, it.notes, it.ssl);
    }

    #[test]
    fn scoring() {
        let c = vec![chk("dns", "spf", "warn", "", ""), chk("https", "ssl_invalid", "bad", "", ""), chk("reputation", "phishing", "bad", "", "")];
        assert_eq!(score(&c), (59, "D".into()));
        assert_eq!(score(&[]).1, "A");
        assert_eq!(score(&[chk("speed", "down", "bad", "", "")]).0, 40);
    }
}
