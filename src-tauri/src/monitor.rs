//! Background monitoring while the app runs: uptime checks every few minutes
//! and a daily site-intelligence refresh that alerts on things that hurt
//! rankings or visitors (site down, certificate expiring, blacklisted,
//! exposed files, dangling subdomains, domain about to expire).

use std::collections::HashMap;
use std::time::Duration;

use chrono::Local;
use tauri::{AppHandle, Manager};

use crate::tools::intel::{self, Intel};
use crate::AppState;

pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // (last check unix ts, consecutive failures, alerted-down)
        let mut seen: HashMap<i64, (i64, u32, bool)> = HashMap::new();
        tokio::time::sleep(Duration::from_secs(20)).await;
        loop {
            uptime_round(&app, &mut seen).await;
            daily_intel(&app).await;
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

/// Is this device itself online? Keeps a dropped Wi-Fi from being reported as a site outage.
pub async fn online() -> bool {
    let Ok(http) = reqwest::Client::builder().timeout(Duration::from_secs(5)).build() else { return true };
    for u in ["https://www.gstatic.com/generate_204", "https://cloudflare.com/cdn-cgi/trace"] {
        if http.get(u).send().await.is_ok() {
            return true;
        }
    }
    false
}

pub async fn ping(domain: &str) -> (bool, i64, i64) {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) SEO-Suite-Monitor")
        .build()
        .expect("client");
    // Some sites only answer on www, so try that before calling it down.
    let mut ms = 0;
    for url in [format!("https://{domain}/"), format!("https://www.{domain}/")] {
        let t = std::time::Instant::now();
        let r = http.get(url).send().await;
        ms = t.elapsed().as_millis() as i64;
        if let Ok(r) = r {
            let st = r.status().as_u16() as i64;
            return (st < 500, ms, st);
        }
    }
    (false, ms, 0)
}

async fn uptime_round(app: &AppHandle, seen: &mut HashMap<i64, (i64, u32, bool)>) {
    let state = app.state::<AppState>();
    let settings = state.settings.lock().clone();
    if settings.uptime_minutes == 0 {
        return;
    }
    let projects = state.db.lock().projects().unwrap_or_default();
    let now = chrono::Utc::now().timestamp();
    for p in projects {
        let e = seen.entry(p.id).or_insert((0, 0, false));
        if now - e.0 < settings.uptime_minutes as i64 * 60 {
            continue;
        }
        let (ok, ms, status) = ping(&p.domain).await;
        if status == 0 && !online().await {
            return;
        }
        e.0 = now;
        let _ = state.db.lock().save_uptime(p.id, now, ok, ms, status);
        if ok {
            if e.2 {
                let _ = crate::notify::send(app, &settings, &format!("✅ {} tekrar açık", p.domain), &[format!("{ms} ms")]).await;
            }
            *e = (now, 0, false);
        } else {
            e.1 += 1;
            // two failures in a row before alerting, to skip one-off blips
            if e.1 >= 2 && !e.2 {
                e.2 = true;
                let why = if status == 0 { "bağlantı yok".to_string() } else { format!("HTTP {status}") };
                let _ = crate::notify::send(app, &settings, &format!("🔴 {} yanıt vermiyor", p.domain), &[why]).await;
            }
        }
    }
}

/// Alert lines comparing a fresh report with the previous one.
pub fn alerts(new: &Intel, old: Option<&Intel>) -> Vec<String> {
    let mut out = vec![];
    if let Some(d) = new.ssl.as_ref().and_then(|s| s.days_left) {
        if d < 14 {
            out.push(format!("SSL sertifikasının bitmesine {d} gün kaldı"));
        }
    }
    if new.checks.iter().any(|c| c.code == "ssl_invalid") {
        out.push("SSL sertifikası geçersiz".into());
    }
    if let Some(d) = new.whois.as_ref().and_then(|w| w.expires_in_days) {
        if d < 30 {
            out.push(format!("Alan adının süresi {d} gün içinde doluyor"));
        }
    }
    let was_bad = |code: &str| old.map(|o| o.checks.iter().any(|c| c.code == code && c.status == "bad")).unwrap_or(false);
    for c in new.checks.iter().filter(|c| c.status == "bad") {
        let first = !was_bad(&c.code);
        match c.group.as_str() {
            "reputation" if first => out.push(format!("Kara listede: {} {}", c.code, c.value)),
            "exposure" if first => out.push(format!("Herkese açık dosya: {}", c.value)),
            "subdomains" if first => out.push(format!("Sahipsiz alt alan adı: {}", c.value.replace('\n', ", "))),
            _ => {}
        }
    }
    if let Some(o) = old {
        if o.score >= new.score + 10 {
            out.push(format!("Güvenlik puanı düştü: {} → {}", o.score, new.score));
        }
    }
    out
}

async fn daily_intel(app: &AppHandle) {
    let state = app.state::<AppState>();
    let settings = state.settings.lock().clone();
    let today = Local::now().format("%Y-%m-%d").to_string();
    if !settings.monitor_alerts || settings.last_intel_run == today || !online().await {
        return;
    }
    {
        let mut s = state.settings.lock();
        s.last_intel_run = today;
        let _ = s.save(&state.settings_path);
    }
    let projects = state.db.lock().projects().unwrap_or_default();
    for p in projects {
        let old = state.db.lock().last_intel(&p.domain).ok().flatten();
        let new = intel::run(&p.domain, intel::Options { own: true, google_key: settings.pagespeed_api_key.clone() }).await;
        let lines = alerts(&new, old.as_ref());
        let _ = state.db.lock().save_intel(&new);
        if !lines.is_empty() {
            let _ = crate::notify::send(app, &settings, &format!("⚠ {}", p.domain), &lines).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::intel::{Check, Ssl};

    #[test]
    fn alert_rules() {
        let mut a = Intel { score: 90, ..Default::default() };
        a.ssl = Some(Ssl { valid: true, days_left: Some(5), ..Default::default() });
        a.checks.push(Check { group: "reputation".into(), code: "phishing".into(), status: "bad".into(), ..Default::default() });
        let old = Intel { score: 100, checks: a.checks.clone(), ..Default::default() };
        let l = alerts(&a, Some(&old));
        assert_eq!(l.len(), 2, "{l:?}"); // ssl + score drop, list hit already known
        assert!(alerts(&a, None).iter().any(|x| x.contains("Kara listede")));
    }
}
