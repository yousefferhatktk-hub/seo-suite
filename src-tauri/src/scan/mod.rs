//! Scan runner: walks a project's keywords across engines and stores results.

pub mod api;
pub mod browser;
pub mod urls;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::AppState;


#[derive(Default)]
pub struct ScanControl {
    pub running: AtomicBool,
    pub cancel: Arc<AtomicBool>,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub project_id: i64,
    pub done: usize,
    pub total: usize,
    pub keyword: String,
    pub engine: String,
    /// City label when the project has several cities.
    pub city: String,
    /// running | finished | cancelled
    pub state: String,
    pub errors: usize,
    pub last_error: Option<String>,
}

pub struct ScanRequest {
    pub project_id: i64,
    pub keyword_ids: Option<Vec<i64>>,
    pub engines: Option<Vec<String>>,
}

pub fn start(app: AppHandle, req: ScanRequest) -> Result<(), String> {
    if app.state::<AppState>().scan.running.load(Ordering::SeqCst) {
        return Err("Zaten bir tarama çalışıyor".into());
    }
    tauri::async_runtime::spawn(async move {
        if let Err(e) = run_exclusive(app.clone(), req).await {
            let _ = app.emit("scan-progress", Progress { state: "finished".into(), last_error: Some(e), ..Default::default() });
        }
    });
    Ok(())
}

/// Runs a scan to completion (one at a time), then sends rank-change notifications.
pub async fn run_exclusive(app: AppHandle, req: ScanRequest) -> Result<(), String> {
    let state = app.state::<AppState>();
    if state.scan.running.swap(true, Ordering::SeqCst) {
        return Err("Zaten bir tarama çalışıyor".into());
    }
    state.scan.cancel.store(false, Ordering::SeqCst);
    let project_id = req.project_id;
    let (only_ids, only_engines) = (req.keyword_ids.clone(), req.engines.clone());
    let result = run(app.clone(), req).await;
    state.scan.running.store(false, Ordering::SeqCst);
    result?;
    if !state.scan.cancel.load(Ordering::SeqCst) {
        let settings = state.settings.lock().clone();
        let summary = {
            let db = state.db.lock();
            db.project(project_id).and_then(|p| {
                let cities = p.city_keys();
                let mut lines = vec![];
                for (key, label) in &cities {
                    let pc = p.for_city(key);
                    let mut rows = db.overview(&pc, settings.include_subdomains)?;
                    // Only what this scan covered; older changes were already reported.
                    if let Some(ids) = &only_ids {
                        rows.retain(|r| ids.contains(&r.id));
                    }
                    if let Some(en) = &only_engines {
                        for r in &mut rows {
                            r.engines.retain(|(e, _)| en.contains(e));
                        }
                    }
                    for l in crate::notify::rank_changes(&pc, &rows, settings.notify_min_change, &settings.not_found_label()) {
                        lines.push(if cities.len() > 1 { format!("[{label}] {l}") } else { l });
                    }
                }
                Ok((p.name.clone(), lines))
            })
        };
        if let Ok((name, lines)) = summary {
            for e in crate::notify::send(&app, &settings, &format!("SEO Suite: {name} sıralama değişimleri"), &lines).await {
                log::warn!("{e}");
            }
        }
    }
    Ok(())
}

async fn run(app: AppHandle, req: ScanRequest) -> Result<(), String> {
    let state = app.state::<AppState>();
    let settings = state.settings.lock().clone();
    let (project, keywords) = {
        let db = state.db.lock();
        let p = db.project(req.project_id).map_err(|e| e.to_string())?;
        let mut kws = db.keywords(p.id).map_err(|e| e.to_string())?;
        if let Some(ids) = &req.keyword_ids {
            kws.retain(|(id, _)| ids.contains(id));
        }
        (p, kws)
    };
    let engines: Vec<String> = project
        .engines
        .iter()
        .filter(|e| req.engines.as_ref().map_or(true, |f| f.contains(e)))
        .cloned()
        .collect();
    let cities = project.city_keys();
    let multi_city = cities.len() > 1;
    let cancel = state.scan.cancel.clone();
    let mut progress = Progress {
        project_id: project.id,
        total: keywords.len() * engines.len() * cities.len(),
        state: "running".into(),
        ..Default::default()
    };
    let use_api = settings.method == "api";
    let mut browser = browser::BrowserScanner::new(app.clone(), settings.clone(), cancel.clone());

    // Engine-major order: finish one engine before the next, so each engine
    // gets a rest between keywords.
    'outer: for engine in &engines {
        for (city_key, city_label) in &cities {
        let project = project.for_city(city_key);
        progress.city = if multi_city { city_label.clone() } else { String::new() };
        for (kid, kw) in &keywords {
            if cancel.load(Ordering::Relaxed) {
                break 'outer;
            }
            progress.keyword = kw.clone();
            progress.engine = engine.clone();
            let _ = app.emit("scan-progress", progress.clone());
            let outcome = if use_api {
                if engine == "yandex" {
                    api::yandex(&project, kw, &settings).await
                } else {
                    api::dataforseo(engine, &project, kw, &settings).await
                }
            } else {
                browser.scan(engine, &project, kw, &progress).await
            };
            if matches!(&outcome, Err(e) if e == "cancelled") {
                break 'outer;
            }
            let method = if use_api { "api" } else { "browser" };
            {
                let db = state.db.lock();
                let saved = match &outcome {
                    Ok(r) => db.save_scan_city(*kid, engine, city_key, method, Ok(r)).and_then(|sid| {
                        if !use_api {
                            for (kind, list) in &browser.last_features {
                                db.save_features(sid, kind, list)?;
                            }
                        }
                        Ok(sid)
                    }),
                    Err(e) => db.save_scan_city(*kid, engine, city_key, method, Err(e)),
                };
                if let Err(e) = saved {
                    log::error!("save scan: {e}");
                }
            }
            if let Err(e) = outcome {
                progress.errors += 1;
                progress.last_error = Some(if multi_city { format!("{kw} ({engine}, {city_label}): {e}") } else { format!("{kw} ({engine}): {e}") });
            }
            progress.done += 1;
            let _ = app.emit("scan-progress", progress.clone());
            if !use_api && progress.done < progress.total {
                // Pause between keywords in browser mode.
                let secs = settings.delay_min_secs.max(2);
                for _ in 0..(secs * 4) {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                }
            }
        }
        }
    }
    if !use_api {
        browser.finish().await;
    }
    progress.state = if cancel.load(Ordering::Relaxed) { "cancelled".into() } else { "finished".into() };
    let _ = app.emit("scan-progress", progress);
    Ok(())
}
