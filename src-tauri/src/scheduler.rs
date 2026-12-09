//! Daily scheduled scans while the app is running (also from the tray).

use std::time::Duration;

use chrono::Local;
use tauri::{AppHandle, Manager};

use crate::scan::{self, ScanRequest};
use crate::AppState;

pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(30)).await;
            if is_due(&app) {
                run_all(&app).await;
            }
        }
    });
}

/// True once per day after the configured time (also catches up a missed run
/// when the app is started later that day).
fn is_due(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let s = state.settings.lock().clone();
    if !s.schedule_enabled || state.scan.running.load(std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    let now = Local::now();
    let today = now.format("%Y-%m-%d").to_string();
    due(&s.schedule_time, &now.format("%H:%M").to_string(), &s.last_scheduled_run, &today)
}

pub fn due(schedule_time: &str, now_hm: &str, last_run: &str, today: &str) -> bool {
    last_run != today && now_hm >= normalize_hm(schedule_time).as_str()
}

fn normalize_hm(t: &str) -> String {
    let mut parts = t.trim().split(':').map(|x| x.parse::<u32>().unwrap_or(0));
    let h = parts.next().unwrap_or(9).min(23);
    let m = parts.next().unwrap_or(0).min(59);
    format!("{h:02}:{m:02}")
}

pub async fn run_all(app: &AppHandle) {
    let state = app.state::<AppState>();
    {
        let mut s = state.settings.lock();
        s.last_scheduled_run = Local::now().format("%Y-%m-%d").to_string();
        let _ = s.save(&state.settings_path);
    }
    let projects = state.db.lock().projects().unwrap_or_default();
    for p in &projects {
        if let Err(e) = scan::run_exclusive(app.clone(), ScanRequest { project_id: p.id, keyword_ids: None, engines: None }).await {
            log::warn!("scheduled scan {}: {e}", p.name);
        }
        if state.scan.cancel.load(std::sync::atomic::Ordering::SeqCst) {
            break;
        }
    }
    let settings = state.settings.lock().clone();
    if settings.schedule_indexnow {
        for p in &projects {
            if let Err(e) = crate::indexnow_run(app, p.id, "changed", vec![]).await {
                log::warn!("indexnow {}: {e}", p.name);
            }
        }
    }
    if settings.schedule_link_check {
        for p in &projects {
            let lost = crate::check_project_links(app, p.id).await.unwrap_or_default();
            if !lost.is_empty() {
                let _ = crate::notify::send(app, &settings, &format!("SEO Suite: {} kaybolan backlinkler", p.name), &lost).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_logic() {
        assert!(due("9:00", "09:00", "2026-12-08", "2026-12-09"));
        assert!(due("09:00", "15:30", "", "2026-12-09"));
        assert!(!due("09:00", "08:59", "2026-12-08", "2026-12-09"));
        assert!(!due("09:00", "10:00", "2026-12-09", "2026-12-09"));
    }
}
