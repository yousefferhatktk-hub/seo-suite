//! User settings, stored as JSON in the app data directory.

use serde::{Deserialize, Serialize};
use std::io::Write;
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
    /// How deep to scan: 100 or 200 results.
    pub max_results: u32,

    // ---- schedule ----
    pub schedule_enabled: bool,
    /// Local time "HH:MM".
    pub schedule_time: String,
    /// Also re-check saved backlinks on scheduled runs.
    pub schedule_link_check: bool,
    /// Date (YYYY-MM-DD) of the last scheduled run.
    pub last_scheduled_run: String,
    /// Closing the window keeps the app running in the system tray.
    pub minimize_to_tray: bool,

    // ---- notifications ----
    pub notify_windows: bool,
    /// Only report rank changes of at least this many positions.
    pub notify_min_change: i64,
    pub telegram_bot_token: String,
    pub telegram_chat_id: String,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_user: String,
    pub smtp_password: String,
    pub smtp_from: String,
    pub smtp_to: String,

    // ---- audit ----
    pub audit_max_pages: usize,

    // ---- indexing / Google ----
    /// IndexNow key (8-128 chars, a-z A-Z 0-9 -). Generated on first use.
    pub indexnow_key: String,
    /// Scheduled runs also send new/changed sitemap URLs via IndexNow.
    pub schedule_indexnow: bool,
    /// Google Cloud service account JSON (Search Console access).
    pub gsc_service_account: String,
    /// Google API key for PageSpeed Insights (optional, free).
    pub pagespeed_api_key: String,

    // ---- monitoring / site intelligence ----
    /// Check the project sites every N minutes while the app runs (0 = off).
    pub uptime_minutes: u64,
    /// Daily site-intelligence refresh with alerts (SSL, blacklists, exposed files).
    pub monitor_alerts: bool,
    /// Date (YYYY-MM-DD) of the last daily intelligence refresh.
    pub last_intel_run: String,
    /// Claude API key for the AI review (optional).
    pub anthropic_api_key: String,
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
            max_results: 200,
            schedule_enabled: false,
            schedule_time: "09:00".into(),
            schedule_link_check: true,
            last_scheduled_run: String::new(),
            minimize_to_tray: true,
            notify_windows: true,
            notify_min_change: 3,
            telegram_bot_token: String::new(),
            telegram_chat_id: String::new(),
            smtp_host: String::new(),
            smtp_port: 587,
            smtp_user: String::new(),
            smtp_password: String::new(),
            smtp_from: String::new(),
            smtp_to: String::new(),
            audit_max_pages: 300,
            indexnow_key: String::new(),
            schedule_indexnow: false,
            gsc_service_account: String::new(),
            pagespeed_api_key: String::new(),
            uptime_minutes: 5,
            monitor_alerts: true,
            last_intel_run: String::new(),
            anthropic_api_key: String::new(),
        }
    }
}

impl Settings {
    /// 100 or 200.
    pub fn depth(&self) -> u32 {
        if self.max_results > 100 { 200 } else { 100 }
    }

    /// Label for "not in the scanned results", e.g. "200+".
    pub fn not_found_label(&self) -> String {
        format!("{}+", self.depth())
    }

    pub fn load(path: &PathBuf) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        serde_json::from_str(&text).unwrap_or_else(|e| {
            log::error!("settings.json: {e}");
            // Keep the unreadable file: it may still hold the user's API keys.
            let _ = std::fs::copy(path, path.with_extension("json.bak"));
            Self::default()
        })
    }

    pub fn save(&self, path: &PathBuf) -> anyhow::Result<()> {
        // Write next to the file and swap, so a crash never leaves half a file.
        let tmp = path.with_extension("json.tmp");
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(serde_json::to_string_pretty(self)?.as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_is_atomic_and_damaged_file_is_kept() {
        let dir = std::env::temp_dir().join(format!("seo-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let s = Settings { telegram_chat_id: "42".into(), ..Default::default() };
        s.save(&path).unwrap();
        s.save(&path).unwrap(); // replaces the existing file
        assert_eq!(Settings::load(&path).telegram_chat_id, "42");
        std::fs::write(&path, "{\"telegram_chat_id\": \"4").unwrap();
        assert_eq!(Settings::load(&path).telegram_chat_id, "");
        assert!(std::fs::read_to_string(dir.join("settings.json.bak")).unwrap().contains("telegram_chat_id"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
