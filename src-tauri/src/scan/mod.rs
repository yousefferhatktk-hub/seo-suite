//! Scan runner: walks a project's keywords across engines and stores results.

pub mod api;
pub mod browser;
pub mod urls;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::AppState;

pub const MAX_PAGES: u32 = 10;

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
    let state = app.state::<AppState>();
    if state.scan.running.swap(true, Ordering::SeqCst) {
        return Err("Zaten bir tarama çalışıyor".into());
    }
    state.scan.cancel.store(false, Ordering::SeqCst);
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = run(app2.clone(), req).await;
        let st = app2.state::<AppState>();
        st.scan.running.store(false, Ordering::SeqCst);
        if let Err(e) = result {
            let _ = app2.emit("scan-progress", Progress { state: "finished".into(), last_error: Some(e), ..Default::default() });
        }
    });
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
    let cancel = state.scan.cancel.clone();
    let mut progress = Progress {
        project_id: project.id,
        total: keywords.len() * engines.len(),
        state: "running".into(),
        ..Default::default()
    };
    let use_api = settings.method == "api";
    let mut browser = browser::BrowserScanner::new(app.clone(), settings.clone(), cancel.clone());

    // Engine-major order: finish one engine before the next, so each engine
    // gets a rest between keywords.
    'outer: for engine in &engines {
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
                    Ok(r) => db.save_scan(*kid, engine, method, Ok(r)),
                    Err(e) => db.save_scan(*kid, engine, method, Err(e)),
                };
                if let Err(e) = saved {
                    log::error!("save scan: {e}");
                }
            }
            if let Err(e) = outcome {
                progress.errors += 1;
                progress.last_error = Some(format!("{kw} ({engine}): {e}"));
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
    if !use_api {
        browser.finish().await;
    }
    progress.state = if cancel.load(Ordering::Relaxed) { "cancelled".into() } else { "finished".into() };
    let _ = app.emit("scan-progress", progress);
    Ok(())
}
