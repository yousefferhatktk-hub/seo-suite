//! Rank-change summaries and delivery to Windows, Telegram and email.

use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

use crate::db::{KeywordRow, Project};
use crate::settings::Settings;

fn engine_name(e: &str) -> &'static str {
    match e {
        "google" => "Google",
        "bing" => "Bing",
        _ => "Yandex",
    }
}

/// Lines like "araç kiralama · Google: 8 → 3 (▲5)" for changes at or above
/// `min_change`, plus entries/exits of the top 100. Biggest moves first.
pub fn rank_changes(p: &Project, rows: &[KeywordRow], min_change: i64, not_found: &str) -> Vec<String> {
    let mut out: Vec<(i64, String)> = vec![];
    for r in rows {
        for (engine, cell) in &r.engines {
            if !p.engines.contains(engine) || !cell.had_previous || cell.status.as_deref() != Some("ok") {
                continue;
            }
            let now = cell.matches.first().map(|m| m.position);
            let prev = cell.previous_best;
            let fmt = |v: Option<i64>| v.map(|x| x.to_string()).unwrap_or_else(|| not_found.to_string());
            let delta = prev.unwrap_or(crate::db::NOT_FOUND) - now.unwrap_or(crate::db::NOT_FOUND);
            if delta == 0 || (delta.abs() < min_change.max(1) && prev.is_some() && now.is_some()) {
                continue;
            }
            let arrow = if delta > 0 { "▲" } else { "▼" };
            let amount = if prev.is_none() || now.is_none() { String::new() } else { delta.abs().to_string() };
            out.push((
                delta.abs(),
                format!("{} · {}: {} → {} ({arrow}{amount})", r.keyword, engine_name(engine), fmt(prev), fmt(now)),
            ));
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().map(|x| x.1).collect()
}

pub async fn send(app: &AppHandle, s: &Settings, title: &str, lines: &[String]) -> Vec<String> {
    let mut errors = vec![];
    if lines.is_empty() {
        return errors;
    }
    let body = lines.iter().take(40).cloned().collect::<Vec<_>>().join("\n")
        + &if lines.len() > 40 { format!("\n… +{}", lines.len() - 40) } else { String::new() };

    if s.notify_windows {
        let short = lines.iter().take(4).cloned().collect::<Vec<_>>().join("\n");
        if let Err(e) = app.notification().builder().title(title).body(short).show() {
            errors.push(format!("Windows bildirimi: {e}"));
        }
    }
    if !s.telegram_bot_token.is_empty() && !s.telegram_chat_id.is_empty() {
        if let Err(e) = telegram(s, &format!("{title}\n\n{body}")).await {
            errors.push(format!("Telegram: {e}"));
        }
    }
    if !s.smtp_host.is_empty() && !s.smtp_to.is_empty() {
        if let Err(e) = email(s, title, &body).await {
            errors.push(format!("E-posta: {e}"));
        }
    }
    errors
}

/// Telegram rejects messages over 4096 UTF-16 units; cut at a line end below that.
fn telegram_text(text: &str) -> String {
    let (mut out, mut n) = (String::new(), 0);
    for line in text.lines() {
        let line: String = line.chars().take(1000).collect();
        let k = line.encode_utf16().count() + 1;
        if n + k > 4000 {
            out.push('…');
            break;
        }
        n += k;
        out.push_str(&line);
        out.push('\n');
    }
    out
}

pub async fn telegram(s: &Settings, text: &str) -> Result<(), String> {
    let text = telegram_text(text);
    let url = format!("https://api.telegram.org/bot{}/sendMessage", s.telegram_bot_token.trim());
    let resp = crate::tools::http()
        .post(url)
        .json(&serde_json::json!({ "chat_id": s.telegram_chat_id.trim(), "text": text, "disable_web_page_preview": true }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    if v["ok"] == true {
        Ok(())
    } else {
        Err(v["description"].as_str().unwrap_or("hata").to_string())
    }
}

pub async fn email(s: &Settings, subject: &str, body: &str) -> Result<(), String> {
    let from = if s.smtp_from.is_empty() { &s.smtp_user } else { &s.smtp_from };
    let mut builder = Message::builder()
        .from(from.parse().map_err(|e| format!("Gönderen adresi: {e}"))?)
        .subject(subject)
        .header(ContentType::TEXT_PLAIN);
    for to in s.smtp_to.split([',', ';']).map(|x| x.trim()).filter(|x| !x.is_empty()) {
        builder = builder.to(to.parse().map_err(|e| format!("Alıcı adresi {to}: {e}"))?);
    }
    let msg = builder.body(body.to_string()).map_err(|e| e.to_string())?;
    let relay = if s.smtp_port == 465 {
        AsyncSmtpTransport::<Tokio1Executor>::relay(&s.smtp_host)
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&s.smtp_host)
    }
    .map_err(|e| e.to_string())?;
    let mailer = relay
        .port(s.smtp_port)
        .credentials(Credentials::new(s.smtp_user.clone(), s.smtp_password.clone()))
        .build();
    mailer.send(msg).await.map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Db, NewResult};
    use std::path::Path;

    #[test]
    fn telegram_limit() {
        let long = vec!["ş".repeat(110); 60].join("\n");
        let out = telegram_text(&long);
        assert!(out.encode_utf16().count() <= 4096 && out.ends_with('…'));
        assert_eq!(telegram_text("a\nb"), "a\nb\n");
    }

    #[test]
    fn summarizes_changes() {
        let db = Db::open(Path::new(":memory:")).unwrap();
        let p = db
            .save_project(Project {
                id: 0, name: "t".into(), domain: "a.com".into(), competitors: vec![], country: "TR".into(),
                language: "tr".into(), city: String::new(), google_location: String::new(), yandex_region: None,
                engines: vec!["google".into()], gsc_site: String::new(), extra_cities: vec![], scan_city: String::new(),
            })
            .unwrap();
        db.add_keywords(p.id, "k1\nk2\nk3").unwrap();
        let ids: Vec<i64> = db.keywords(p.id).unwrap().into_iter().map(|k| k.0).collect();
        let r = |pos| [NewResult { position: pos, page: 1, url: "https://a.com/".into(), title: String::new() }];
        db.save_scan(ids[0], "google", "b", Ok(&r(8))).unwrap();
        db.save_scan(ids[0], "google", "b", Ok(&r(3))).unwrap(); // +5
        db.save_scan(ids[1], "google", "b", Ok(&r(5))).unwrap();
        db.save_scan(ids[1], "google", "b", Ok(&r(6))).unwrap(); // -1, below threshold
        db.save_scan(ids[2], "google", "b", Ok(&[])).unwrap();
        db.save_scan(ids[2], "google", "b", Ok(&r(40))).unwrap(); // entered top 100
        let lines = rank_changes(&p, &db.overview(&p, true).unwrap(), 3, "100+");
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().any(|l| l == "k1 · Google: 8 → 3 (▲5)"));
        assert!(lines.iter().any(|l| l == "k3 · Google: 100+ → 40 (▲)"));
    }
}
