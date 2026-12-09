//! SEO Suite: Google / Bing / Yandex rank tracker (Tauri backend).

mod db;
mod domain;
mod export;
mod locations;
mod notify;
mod scan;
mod scheduler;
mod settings;
mod tools;
mod updater;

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

/// Re-checks every saved backlink of a project. Returns a line per link
/// that was present on the previous check and is now missing.
pub async fn check_project_links(app: &AppHandle, project_id: i64) -> CmdResult<Vec<String>> {
    let state = app.state::<AppState>();
    let (domain, links) = {
        let db = state.db.lock();
        (db.project(project_id).map_err(err)?.domain, db.own_link_ids(project_id).map_err(err)?)
    };
    let before: std::collections::HashMap<i64, bool> = state
        .db
        .lock()
        .own_links(project_id)
        .map_err(err)?
        .into_iter()
        .filter_map(|v| Some((v["id"].as_i64()?, v["last"]["found"].as_bool().unwrap_or(false))))
        .collect();
    let mut lost = vec![];
    for (i, (id, url)) in links.iter().enumerate() {
        let _ = tauri::Emitter::emit(app, "links-progress", format!("{}/{}", i + 1, links.len()));
        let c = tools::monitor::check(url, &domain).await;
        if !c.found && before.get(id).copied().unwrap_or(false) {
            lost.push(format!("{url} ({})", c.error.clone().unwrap_or_else(|| "link yok".into())));
        }
        state.db.lock().save_link_check(*id, &c).map_err(err)?;
    }
    let _ = tauri::Emitter::emit(app, "links-progress", String::new());
    Ok(lost)
}

/// Re-checks every saved backlink of a project. Returns how many are missing now.
#[tauri::command]
async fn own_links_check(app: AppHandle, state: State<'_, AppState>, project_id: i64) -> CmdResult<usize> {
    check_project_links(&app, project_id).await?;
    let rows = state.db.lock().own_links(project_id).map_err(err)?;
    Ok(rows.iter().filter(|r| r["last"]["found"] == false).count())
}

// ---------- site audit ----------

#[tauri::command]
async fn run_audit(app: AppHandle, state: State<'_, AppState>, project_id: i64) -> CmdResult<tools::audit::AuditReport> {
    let (domain, max) = {
        let p = state.db.lock().project(project_id).map_err(err)?;
        (p.domain, state.settings.lock().audit_max_pages.clamp(10, 5000))
    };
    let app2 = app.clone();
    let progress = move |m: String| {
        let _ = tauri::Emitter::emit(&app2, "audit-progress", m);
    };
    let report = tools::audit::run(&progress, &domain, max).await?;
    state.db.lock().save_audit(project_id, &report).map_err(err)?;
    Ok(report)
}

#[tauri::command]
fn last_audit(state: State<AppState>, project_id: i64) -> CmdResult<Option<(String, tools::audit::AuditReport)>> {
    state.db.lock().last_audit(project_id).map_err(err)
}

// ---------- exports ----------

#[tauri::command]
fn export_rankings(state: State<AppState>, project_id: i64, path: String) -> CmdResult<()> {
    let subs = state.settings.lock().include_subdomains;
    let db = state.db.lock();
    let p = db.project(project_id).map_err(err)?;
    let rows = db.overview(&p, subs).map_err(err)?;
    let trend = db.project_trend(&p, subs).map_err(err)?;
    let path = PathBuf::from(path);
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        export::rankings_pdf(&path, &p, &rows, &trend).map_err(err)
    } else {
        export::rankings_xlsx(&path, &p, &rows, &trend).map_err(err)
    }
}

#[tauri::command]
fn export_audit(state: State<AppState>, project_id: i64, path: String, labels: std::collections::HashMap<String, String>) -> CmdResult<()> {
    let db = state.db.lock();
    let p = db.project(project_id).map_err(err)?;
    let (_, report) = db.last_audit(project_id).map_err(err)?.ok_or("Önce site denetimi çalıştır")?;
    let path = PathBuf::from(path);
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        let label = |c: &str| labels.get(c).cloned().unwrap_or_else(|| c.to_string());
        export::audit_pdf(&path, &p.domain, &report, &label).map_err(err)
    } else {
        export::audit_xlsx(&path, &report).map_err(err)
    }
}

// ---------- notifications / schedule ----------

#[tauri::command]
async fn test_notification(app: AppHandle, state: State<'_, AppState>) -> CmdResult<Vec<String>> {
    let s = state.settings.lock().clone();
    Ok(notify::send(&app, &s, "SEO Suite test", &["Bildirimler çalışıyor ✓".to_string()]).await)
}

#[tauri::command]
fn run_schedule_now(app: AppHandle) {
    tauri::async_runtime::spawn(async move { scheduler::run_all(&app).await });
}

#[tauri::command]
async fn check_update(app: AppHandle) -> CmdResult<Option<updater::UpdateInfo>> {
    updater::check(&app.package_info().version.to_string()).await
}

#[tauri::command]
async fn install_update(app: AppHandle, url: String) -> CmdResult<()> {
    updater::install(&app, &url).await
}

#[tauri::command]
fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
    let show = MenuItem::with_id(app, "show", "SEO Suite", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Çıkış / Exit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    let mut b = TrayIconBuilder::with_id("main")
        .tooltip("SEO Suite")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "quit" => app.exit(0),
            _ => show_main(app),
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, .. } = e {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    b.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    let to_tray = window.app_handle().state::<AppState>().settings.lock().minimize_to_tray;
                    if to_tray {
                        api.prevent_close();
                        let _ = window.hide();
                    } else {
                        window.app_handle().exit(0);
                    }
                }
            }
        })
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
            setup_tray(app)?;
            scheduler::spawn(app.handle().clone());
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
            own_links_check,
            run_audit,
            last_audit,
            export_rankings,
            export_audit,
            test_notification,
            run_schedule_now,
            check_update,
            install_update,
            app_version
        ])
        .run(tauri::generate_context!())
        .expect("error while running SEO Suite");
}
