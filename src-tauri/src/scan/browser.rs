//! Free scanning mode: drives a hidden embedded browser window (WebView2 on
//! Windows) through the real search result pages, like a person would.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rand::Rng;
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use super::urls::serp_url;
use super::Progress;
use crate::db::{NewResult, Project};
use crate::domain::{host_matches, host_of, unwrap_redirect};
use crate::settings::Settings;

const LABEL: &str = "scanner";
const EXTRACT_JS: &str = include_str!("extract.js");

#[derive(Deserialize, Debug, Default)]
#[serde(default, rename_all = "camelCase")]
struct PageData {
    url: String,
    captcha: bool,
    consent: bool,
    results: Vec<RawResult>,
    has_next: bool,
    next_url: String,
    /// Google local pack (map) businesses' websites, in pack order.
    local: Vec<RawResult>,
    /// Paid results.
    ads: Vec<RawResult>,
    error: Option<String>,
}

#[derive(Deserialize, Debug, Default)]
#[serde(default)]
struct RawResult {
    url: String,
    title: String,
}

pub struct BrowserScanner {
    app: AppHandle,
    settings: Settings,
    cancel: Arc<AtomicBool>,
    /// Index into settings.proxies; None = direct connection.
    proxy: Option<usize>,
    rotations: usize,
    /// SERP features of the last scan's first page: (kind "local" | "ad", results).
    pub last_features: Vec<(String, Vec<NewResult>)>,
}

impl BrowserScanner {
    pub fn new(app: AppHandle, settings: Settings, cancel: Arc<AtomicBool>) -> Self {
        let proxy = if settings.proxies.is_empty() { None } else { Some(0) };
        Self { app, settings, cancel, proxy, rotations: 0, last_features: vec![] }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn window(&self) -> Option<WebviewWindow> {
        self.app.get_webview_window(LABEL)
    }

    async fn ensure_window(&mut self) -> Result<WebviewWindow, String> {
        if cfg!(mobile) {
            return Err("Telefonda ücretsiz tarayıcı taraması yok; Ayarlar'dan API bilgilerini gir".into());
        }
        if let Some(w) = self.window() {
            return Ok(w);
        }
        let base = self.app.path().app_data_dir().map_err(|e| e.to_string())?.join("scanner");
        let (dir, proxy_url) = match self.proxy.and_then(|i| self.settings.proxies.get(i)) {
            Some(p) => {
                let url = url::Url::parse(p.trim()).map_err(|e| format!("Geçersiz proxy '{p}': {e}"))?;
                (base.join(format!("proxy-{}", self.proxy.unwrap_or(0))), Some(url))
            }
            None => (base.join("direct"), None),
        };
        std::fs::create_dir_all(&dir).ok();
        let mut b = WebviewWindowBuilder::new(&self.app, LABEL, WebviewUrl::External("about:blank".parse().unwrap()))
            .title("SEO Suite - Tarayıcı")
            .inner_size(1100.0, 800.0)
            .visible(self.settings.show_browser)
            .data_directory(dir);
        if let Some(u) = proxy_url {
            b = b.proxy_url(u);
        }
        b.build().map_err(|e| e.to_string())
    }

    async fn close_window(&self) {
        if let Some(w) = self.window() {
            let _ = w.destroy();
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    /// Evaluates JS in the scanner and returns its (JSON-decoded) result.
    async fn eval(&self, js: &str, timeout: Duration) -> Option<serde_json::Value> {
        let w = self.window()?;
        let (tx, rx) = tokio::sync::oneshot::channel::<String>();
        let tx = parking_lot::Mutex::new(Some(tx));
        w.eval_with_callback(js.to_string(), move |s| {
            if let Some(tx) = tx.lock().take() {
                let _ = tx.send(s);
            }
        })
        .ok()?;
        let raw = tokio::time::timeout(timeout, rx).await.ok()?.ok()?;
        let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
        match v {
            serde_json::Value::String(s) => serde_json::from_str(&s).ok().or(Some(serde_json::Value::String(s))),
            other => Some(other),
        }
    }

    async fn load(&mut self, url: &str) -> Result<(), String> {
        let w = self.ensure_window().await?;
        w.navigate(url.parse().map_err(|e| format!("{e}"))?).map_err(|e| e.to_string())?;
        let probe = "JSON.stringify({rs: document.readyState, m: !!window.__seoMark, p: location.protocol})";
        let start = std::time::Instant::now();
        loop {
            if self.cancelled() {
                return Err("cancelled".into());
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
            if let Some(v) = self.eval(probe, Duration::from_secs(3)).await {
                // about:blank and the browser's own error page are "complete" too.
                let real = v["p"].as_str().is_some_and(|p| p.starts_with("http"));
                if real && v["rs"] == "complete" && v["m"] == false {
                    break;
                }
            }
            if start.elapsed() > Duration::from_secs(45) {
                return Err("Sayfa 45 saniyede yüklenmedi".into());
            }
        }
        // Let late scripts render the result list.
        tokio::time::sleep(Duration::from_millis(1200)).await;
        Ok(())
    }

    async fn extract(&self, engine: &str) -> Result<PageData, String> {
        let js = EXTRACT_JS.replace("__ENGINE__", engine);
        let v = self.eval(&js, Duration::from_secs(10)).await.ok_or("Sayfa okunamadı")?;
        let d: PageData = serde_json::from_value(v).map_err(|e| e.to_string())?;
        if let Some(e) = d.error {
            return Err(format!("Sayfa okuma hatası: {e}"));
        }
        Ok(d)
    }

    async fn sleep_random(&self) -> Result<(), String> {
        let (lo, hi) = (self.settings.delay_min_secs, self.settings.delay_max_secs.max(self.settings.delay_min_secs));
        let ms = rand::thread_rng().gen_range(lo * 1000..=hi * 1000);
        let mut left = ms;
        while left > 0 {
            if self.cancelled() {
                return Err("cancelled".into());
            }
            let step = left.min(250);
            tokio::time::sleep(Duration::from_millis(step)).await;
            left -= step;
        }
        Ok(())
    }

    /// Switches to the next proxy. Returns false when all proxies were tried.
    async fn rotate_proxy(&mut self) -> bool {
        let n = self.settings.proxies.len();
        if n == 0 || self.rotations + 1 >= n {
            return false;
        }
        self.rotations += 1;
        self.proxy = Some((self.proxy.unwrap_or(0) + 1) % n);
        self.close_window().await;
        true
    }

    /// Shows the browser so the user can solve a CAPTCHA / consent screen.
    async fn wait_for_user(&mut self, engine: &str, progress: &Progress) -> Result<(), String> {
        let w = self.ensure_window().await?;
        let _ = w.show();
        let _ = w.set_focus();
        let _ = self.app.emit("scan-attention", serde_json::json!({ "engine": engine, "message": progress.keyword }));
        let deadline = std::time::Instant::now() + Duration::from_secs(self.settings.captcha_wait_minutes.max(1) * 60);
        loop {
            if self.cancelled() {
                return Err("cancelled".into());
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
            if let Ok(d) = self.extract(engine).await {
                if !d.captcha && !d.consent {
                    break;
                }
            }
            if std::time::Instant::now() > deadline {
                return Err("CAPTCHA çözülmedi, bu kelime atlandı".into());
            }
        }
        if !self.settings.show_browser {
            let _ = w.hide();
        }
        self.rotations = 0;
        Ok(())
    }

    /// Scans up to 10 result pages for one keyword. Stops early when the
    /// tracked site and all competitors were found (if enabled).
    pub async fn scan(&mut self, engine: &str, project: &Project, keyword: &str, progress: &Progress) -> Result<Vec<NewResult>, String> {
        let max = self.settings.depth() as usize;
        self.scan_n(engine, project, keyword, progress, max, self.settings.stop_when_found).await
    }

    /// Like `scan`, but collects at most `max` results (rounded up to pages of 10).
    pub async fn scan_n(
        &mut self,
        engine: &str,
        project: &Project,
        keyword: &str,
        progress: &Progress,
        max: usize,
        stop_when_found: bool,
    ) -> Result<Vec<NewResult>, String> {
        let mut results: Vec<NewResult> = vec![];
        let mut seen = std::collections::HashSet::new();
        let mut page = 0u32;
        let mut attempts = 0;
        // Bing shows a varying number of results per page, so follow its own "next" link.
        let mut next_url: Option<String> = None;
        self.last_features.clear();
        // Bing often shows fewer than 10 organic results per page, so allow more pages there.
        let max_pages = (max as u32).div_ceil(10) * if engine == "bing" { 3 } else { 1 };
        while page < max_pages {
            let url = match (&next_url, engine) {
                (Some(u), "bing") => u.clone(),
                _ => serp_url(engine, project, keyword, page),
            };
            self.load(&url).await?;
            let data = self.extract(engine).await?;
            if !data.url.starts_with("http") {
                return Err("Sayfa yüklenemedi".into());
            }
            if data.captcha || data.consent {
                attempts += 1;
                if attempts > 4 {
                    return Err("Arama motoru sürekli doğrulama istiyor".into());
                }
                if data.captcha && self.rotate_proxy().await {
                    continue;
                }
                self.wait_for_user(engine, progress).await?;
                continue;
            }
            attempts = 0;
            self.rotations = 0;
            if page == 0 {
                let conv = |v: &[RawResult]| -> Vec<NewResult> {
                    v.iter()
                        .enumerate()
                        .map(|(i, r)| NewResult { position: i as i64 + 1, page: 1, url: unwrap_redirect(&r.url), title: r.title.clone() })
                        .collect()
                };
                self.last_features = vec![("local".into(), conv(&data.local)), ("ad".into(), conv(&data.ads))];
            }
            next_url = if data.next_url.starts_with("http") { Some(data.next_url.clone()) } else { None };
            let before = results.len();
            for r in data.results {
                let real = unwrap_redirect(&r.url);
                if !seen.insert(real.clone()) {
                    continue;
                }
                results.push(NewResult { position: results.len() as i64 + 1, page: page as i64 + 1, url: real, title: r.title });
                if results.len() >= max {
                    break;
                }
            }
            // Google/Yandex pages are built by offset, so a missing "next" link (e.g. a
            // different layout) does not end the scan; an empty page does.
            if results.len() >= max || results.len() == before || (!data.has_next && engine == "bing") {
                break;
            }
            if stop_when_found && all_found(project, &results, self.settings.include_subdomains) {
                break;
            }
            page += 1;
            self.sleep_random().await?;
        }
        Ok(results)
    }

    pub async fn finish(&self) {
        self.close_window().await;
    }
}

fn all_found(p: &Project, results: &[NewResult], subdomains: bool) -> bool {
    let hit = |d: &str| {
        results.iter().any(|r| {
            let h = host_of(&r.url);
            if subdomains { host_matches(&h, d) } else { h == d }
        })
    };
    hit(&p.domain) && p.competitors.iter().all(|c| hit(c))
}
