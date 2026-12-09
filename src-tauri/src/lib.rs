//! SEO Suite: Google / Bing / Yandex rank tracker (Tauri backend).

mod db;
mod domain;
mod locations;
mod scan;
mod settings;
mod tools;

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use db::{Db, HistoryPoint, KeywordRow, Project, ResultRow};
use settings::Settings;

pub struct AppState {
    pub db: Mutex<Db>,
    pub settings: Mutex<Settings>,
    pub settings_path: PathBuf,
    pub scan: scan::ScanControl,
}

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    state.settings.lock().clone()
}

#[tauri::command]
fn save_settings(state: State<AppState>, settings: Settings) -> CmdResult<()> {
    let mut s = settings;
    s.proxies = s.proxies.iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    s.save(&state.settings_path).map_err(err)?;
    *state.settings.lock() = s;
    Ok(())
}

#[derive(Serialize)]
struct Locations {
    countries: Vec<locations::Country>,
    cities: Vec<locations::City>,
}

#[tauri::command]
fn list_locations() -> Locations {
    Locations { countries: locations::COUNTRIES.to_vec(), cities: locations::CITIES.to_vec() }
}

#[tauri::command]
fn list_projects(state: State<AppState>) -> CmdResult<Vec<Project>> {
    state.db.lock().projects().map_err(err)
}

#[tauri::command]
fn save_project(state: State<AppState>, project: Project) -> CmdResult<Project> {
    if project.domain.trim().is_empty() {
        return Err("Site adresi boş olamaz".into());
    }
    state.db.lock().save_project(project).map_err(err)
}

#[tauri::command]
fn delete_project(state: State<AppState>, id: i64) -> CmdResult<()> {
    state.db.lock().delete_project(id).map_err(err)
}

#[tauri::command]
fn add_keywords(state: State<AppState>, project_id: i64, text: String) -> CmdResult<usize> {
    state.db.lock().add_keywords(project_id, &text).map_err(err)
}

#[tauri::command]
fn delete_keywords(state: State<AppState>, ids: Vec<i64>) -> CmdResult<()> {
    state.db.lock().delete_keywords(&ids).map_err(err)
}

#[tauri::command]
fn overview(state: State<AppState>, project_id: i64) -> CmdResult<Vec<KeywordRow>> {
    let subs = state.settings.lock().include_subdomains;
    let db = state.db.lock();
    let p = db.project(project_id).map_err(err)?;
    db.overview(&p, subs).map_err(err)
}

#[tauri::command]
fn history(state: State<AppState>, project_id: i64, keyword_id: i64, engine: String) -> CmdResult<Vec<HistoryPoint>> {
    let subs = state.settings.lock().include_subdomains;
    let db = state.db.lock();
    let p = db.project(project_id).map_err(err)?;
    db.history(&p, keyword_id, &engine, subs).map_err(err)
}

#[tauri::command]
fn scan_results(state: State<AppState>, scan_id: i64) -> CmdResult<Vec<ResultRow>> {
    state.db.lock().scan_results(scan_id).map_err(err)
}

#[tauri::command]
fn start_scan(app: AppHandle, project_id: i64, keyword_ids: Option<Vec<i64>>, engines: Option<Vec<String>>) -> CmdResult<()> {
    scan::start(app, scan::ScanRequest { project_id, keyword_ids, engines })
}

#[tauri::command]
fn cancel_scan(state: State<AppState>) {
    state.scan.cancel.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn scan_running(state: State<AppState>) -> bool {
    state.scan.running.load(Ordering::SeqCst)
}

#[tauri::command]
fn show_scanner(app: AppHandle) {
    if let Some(w) = app.get_webview_window("scanner") {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

// ---------- keyword research ----------

#[tauri::command]
async fn keyword_research(app: AppHandle, state: State<'_, AppState>, req: tools::keywords::ResearchRequest) -> CmdResult<tools::keywords::ResearchResult> {
    let s = state.settings.lock().clone();
    tools::keywords::research(&app, &s, req).await
}

// ---------- backlinks ----------

#[tauri::command]
async fn backlinks_query(state: State<'_, AppState>, req: tools::backlinks::BacklinkRequest) -> CmdResult<serde_json::Value> {
    let s = state.settings.lock().clone();
    let gap = req.kind == "gap";
    let r = tools::backlinks::run(&s, req).await?;
    if gap {
        return Ok(serde_json::json!({ "items": tools::backlinks::flatten_gap(&r), "total_count": r["total_count"] }));
    }
    Ok(r)
}

#[tauri::command]
fn own_links_list(state: State<AppState>, project_id: i64) -> CmdResult<Vec<serde_json::Value>> {
    state.db.lock().own_links(project_id).map_err(err)
}

#[tauri::command]
fn own_links_add(state: State<AppState>, project_id: i64, text: String) -> CmdResult<usize> {
    state.db.lock().add_own_links(project_id, &text).map_err(err)
}

#[tauri::command]
fn own_links_delete(state: State<AppState>, ids: Vec<i64>) -> CmdResult<()> {
    state.db.lock().delete_own_links(&ids).map_err(err)
}

/// Re-checks every saved backlink of a project. Returns how many are missing.
#[tauri::command]
async fn own_links_check(app: AppHandle, state: State<'_, AppState>, project_id: i64) -> CmdResult<usize> {
    let (domain, links) = {
        let db = state.db.lock();
        (db.project(project_id).map_err(err)?.domain, db.own_link_ids(project_id).map_err(err)?)
    };
    let mut missing = 0;
    for (i, (id, url)) in links.iter().enumerate() {
        let _ = tauri::Emitter::emit(&app, "links-progress", format!("{}/{}", i + 1, links.len()));
        let c = tools::monitor::check(url, &domain).await;
        if !c.found {
            missing += 1;
        }
        state.db.lock().save_link_check(*id, &c).map_err(err)?;
    }
    let _ = tauri::Emitter::emit(&app, "links-progress", String::new());
    Ok(missing)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let db = Db::open(&dir.join("seo-suite.db"))?;
            let settings_path = dir.join("settings.json");
            let settings = Settings::load(&settings_path);
            app.manage(AppState {
                db: Mutex::new(db),
                settings: Mutex::new(settings),
                settings_path,
                scan: Default::default(),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            list_locations,
            list_projects,
            save_project,
            delete_project,
            add_keywords,
            delete_keywords,
            overview,
            history,
            scan_results,
            start_scan,
            cancel_scan,
            scan_running,
            show_scanner,
            keyword_research,
            backlinks_query,
            own_links_list,
            own_links_add,
            own_links_delete,
            own_links_check
        ])
        .run(tauri::generate_context!())
        .expect("error while running SEO Suite");
}
