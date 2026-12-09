//! User settings, stored as JSON in the app data directory.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// "browser" (free, embedded browser) or "api" (DataForSEO + Yandex Search API).
    pub method: String,
    pub ui_language: String,
    pub dataforseo_login: String,
    pub dataforseo_password: String,
    pub yandex_api_key: String,
    pub yandex_folder_id: String,
    /// One proxy per line: http://host:port or socks5://host:port.
    pub proxies: Vec<String>,
    /// Random wait between result pages, seconds.
    pub delay_min_secs: u64,
    pub delay_max_secs: u64,
    /// Show the scanner browser window while it works.
    pub show_browser: bool,
    /// Max minutes to wait for the user to solve a CAPTCHA before skipping.
    pub captcha_wait_minutes: u64,
    /// Count subdomains (blog.site.com) as the tracked site.
    pub include_subdomains: bool,
    /// Browser mode: stop paging once the site and all competitors are found.
    pub stop_when_found: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            method: "browser".into(),
            ui_language: "tr".into(),
            dataforseo_login: String::new(),
            dataforseo_password: String::new(),
            yandex_api_key: String::new(),
            yandex_folder_id: String::new(),
            proxies: vec![],
            delay_min_secs: 4,
            delay_max_secs: 9,
            show_browser: false,
            captcha_wait_minutes: 5,
            include_subdomains: true,
            stop_when_found: true,
        }
    }
}

impl Settings {
    pub fn load(path: &PathBuf) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &PathBuf) -> anyhow::Result<()> {
        std::fs::write(path, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}
