//! Update check against GitHub Releases. CI publishes every build as
//! `v<version>` with the NSIS setup attached; the app compares versions and,
//! on request, downloads the setup and starts it.
//! Works only while the repository is public (private release assets need a login).

use serde::Serialize;
use tauri::AppHandle;

const REPO: &str = "yousefferhatktk-hub/seo-suite";

#[derive(Serialize, Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub notes: String,
}

/// Parses "v0.1.12" / "0.1.12" into comparable numbers.
pub fn parse_version(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches('v').split(['.', '-', '+']).map_while(|p| p.parse().ok()).collect()
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    let (a, b) = (parse_version(latest), parse_version(current));
    !a.is_empty() && a > b
}

pub async fn check(current: &str) -> Result<Option<UpdateInfo>, String> {
    let resp = crate::tools::http()
        .get(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        // 404 while the repository is private: no update channel.
        return Ok(None);
    }
    let v: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().unwrap_or_default();
    if !is_newer(tag, current) {
        return Ok(None);
    }
    let suffix = if cfg!(target_os = "android") { ".apk" } else { "-setup.exe" };
    let Some(url) = v["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["browser_download_url"].as_str())
        .find(|u| u.to_lowercase().ends_with(suffix))
        .map(String::from)
    else {
        // This release has no build for this platform.
        return Ok(None);
    };
    Ok(Some(UpdateInfo {
        version: tag.trim_start_matches('v').to_string(),
        url,
        notes: v["body"].as_str().unwrap_or_default().chars().take(2000).collect(),
    }))
}

/// Android: the browser downloads the APK and the system asks to install it.
#[cfg(mobile)]
pub async fn install(app: &AppHandle, url: &str) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) {
        return Err("Geçersiz güncelleme adresi".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// Downloads the setup to the temp folder, starts it and quits the app so
/// the installer can replace the files.
#[cfg(desktop)]
pub async fn install(app: &AppHandle, url: &str) -> Result<(), String> {
    if !url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) {
        return Err("Geçersiz güncelleme adresi".into());
    }
    let bytes = crate::tools::http()
        .get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;
    let path = std::env::temp_dir().join("SEO-Suite-update-setup.exe");
    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    std::process::Command::new(&path).spawn().map_err(|e| format!("Kurulum başlatılamadı: {e}"))?;
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("v0.1.12", "0.1.9"));
        assert!(is_newer("v1.0.0", "0.9.99"));
        assert!(!is_newer("v0.1.9", "0.1.9"));
        assert!(!is_newer("build-3", "0.1.0"));
    }
}
