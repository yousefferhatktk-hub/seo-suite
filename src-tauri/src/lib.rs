//! SEO Suite: Google / Bing / Yandex rank tracker (Tauri backend).

mod db;
mod domain;
mod export;
mod locations;
mod monitor;
mod notify;
mod scan;
mod scheduler;
mod settings;
mod tools;
mod updater;

use std::path::{Path, PathBuf};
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
    if cfg!(mobile) {
        s.method = "api".into();
    }
    if s.indexnow_key.trim().is_empty() {
        s.indexnow_key = state.settings.lock().indexnow_key.clone();
    }
    {
        let cur = state.settings.lock();
        s.last_scheduled_run = cur.last_scheduled_run.clone();
        s.last_intel_run = cur.last_intel_run.clone();
    }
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
    if url::Url::parse(&format!("https://{}/", domain::normalize_domain(&project.domain))).is_err() {
        return Err(format!("Geçersiz site adresi: {}", project.domain.trim()));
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
fn overview(state: State<AppState>, project_id: i64, city: Option<String>) -> CmdResult<Vec<KeywordRow>> {
    let subs = state.settings.lock().include_subdomains;
    let db = state.db.lock();
    let p = db.project(project_id).map_err(err)?.for_city(city.as_deref().unwrap_or(""));
    db.overview(&p, subs).map_err(err)
}

#[tauri::command]
fn history(state: State<AppState>, project_id: i64, keyword_id: i64, engine: String, city: Option<String>) -> CmdResult<Vec<HistoryPoint>> {
    let subs = state.settings.lock().include_subdomains;
    let db = state.db.lock();
    let p = db.project(project_id).map_err(err)?.for_city(city.as_deref().unwrap_or(""));
    db.history(&p, keyword_id, &engine, subs).map_err(err)
}

#[tauri::command]
fn scan_features(state: State<AppState>, scan_id: i64) -> CmdResult<Vec<serde_json::Value>> {
    state.db.lock().features(scan_id).map_err(err)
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

// ---------- on-page optimisation ----------

#[tauri::command]
async fn analyze_page(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: i64,
    keyword: String,
    url: String,
) -> CmdResult<tools::onpage::Analysis> {
    let keyword = keyword.trim().to_string();
    if keyword.is_empty() {
        return Err("Anahtar kelime boş".into());
    }
    let (p, s, serp) = {
        let db = state.db.lock();
        let p = db.project(project_id).map_err(err)?;
        let serp = db.latest_serp(project_id, &keyword).map_err(err)?;
        (p, state.settings.lock().clone(), serp)
    };
    let progress = |m: &str| {
        let _ = tauri::Emitter::emit(&app, "onpage-progress", m.to_string());
    };
    let own = |host: &str| domain::host_matches(host, &p.domain);
    let mut note = None;
    // (url, domain) in ranking order
    let mut serp_rows: Vec<(String, String)> = match serp {
        Some((_, rows)) => rows.into_iter().map(|r| (r.url, r.domain)).collect(),
        None => vec![],
    };
    if serp_rows.is_empty() && s.method == "api" && !s.dataforseo_login.is_empty() {
        progress("SERP (DataForSEO)…");
        match scan::api::dataforseo("google", &p, &keyword, &s).await {
            Ok(rows) => {
                serp_rows = rows
                    .into_iter()
                    .map(|r| {
                        let d = domain::normalize_domain(&r.url);
                        (r.url, d)
                    })
                    .collect()
            }
            Err(e) => note = Some(e),
        }
    }
    if serp_rows.is_empty() && note.is_none() {
        note = Some("no_serp".into());
    }
    let target = if !url.trim().is_empty() {
        let u = url.trim();
        if u.contains("://") { u.to_string() } else { format!("https://{u}") }
    } else if let Some((u, _)) = serp_rows.iter().find(|(_, d)| own(d)) {
        u.clone()
    } else {
        format!("https://{}/", p.domain)
    };
    let mut seen = std::collections::HashSet::new();
    let comp_urls: Vec<String> = serp_rows
        .iter()
        .filter(|(_, d)| !own(d) && seen.insert(d.clone()))
        .map(|(u, _)| u.clone())
        .take(10)
        .collect();

    progress(&target);
    let page = tools::onpage::fetch(&target, &keyword).await;
    if let Some(e) = &page.error {
        return Err(format!("{target}: {e}"));
    }
    let mut set = tokio::task::JoinSet::new();
    for (i, u) in comp_urls.iter().enumerate() {
        let (u, k) = (u.clone(), keyword.clone());
        set.spawn(async move { (i, tools::onpage::fetch(&u, &k).await) });
    }
    let mut comps = vec![];
    while let Some(r) = set.join_next().await {
        if let Ok(x) = r {
            progress(&x.1.url);
            comps.push(x);
        }
    }
    comps.sort_by_key(|(i, _)| *i);
    let mut a = tools::onpage::build(&keyword, page, comps.into_iter().map(|(_, c)| c).collect());
    if a.note.is_none() {
        a.note = note;
    }
    Ok(a)
}

// ---------- link prospects ----------

#[derive(Serialize)]
struct ProspectRun {
    added: usize,
    found: usize,
    errors: Vec<String>,
}

#[tauri::command]
async fn find_prospects(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: i64,
    topic: String,
    kinds: Vec<String>,
) -> CmdResult<ProspectRun> {
    let topic = topic.trim().to_string();
    if topic.is_empty() || kinds.is_empty() {
        return Err("Konu ve en az bir fırsat türü seçin".into());
    }
    let (p, mut s) = {
        let p = state.db.lock().project(project_id).map_err(err)?;
        (p, state.settings.lock().clone())
    };
    if state.scan.running.swap(true, Ordering::SeqCst) {
        return Err("Zaten bir tarama çalışıyor".into());
    }
    state.scan.cancel.store(false, Ordering::SeqCst);
    let emit = |m: String| {
        let _ = tauri::Emitter::emit(&app, "prospect-progress", m);
    };
    let lang = if p.language.is_empty() { p.country.to_lowercase() } else { p.language.to_lowercase() };
    let qs = tools::prospects::queries(&kinds, &topic, &lang);
    let use_api = s.method == "api" && !s.dataforseo_login.is_empty();
    s.max_results = 100;
    let cancel = state.scan.cancel.clone();
    let mut browser = scan::browser::BrowserScanner::new(app.clone(), s.clone(), cancel.clone());
    let mut hits = vec![];
    let mut errors = vec![];
    for (i, (kind, q)) in qs.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        emit(format!("{}/{} · {q}", i + 1, qs.len()));
        let res = if use_api {
            scan::api::dataforseo("google", &p, q, &s).await
        } else {
            let prog = scan::Progress { project_id, keyword: q.clone(), engine: "google".into(), state: "running".into(), ..Default::default() };
            browser.scan_n("google", &p, q, &prog, 20, false).await
        };
        match res {
            Ok(rows) => hits.extend(rows.into_iter().take(30).map(|r| (kind.clone(), r.position, r.url, r.title))),
            Err(e) if e == "cancelled" => break,
            Err(e) => errors.push(format!("{q}: {e}")),
        }
    }
    browser.finish().await;
    let mut list = tools::prospects::aggregate(hits, &p.domain, &p.competitors);
    list.truncate(80);
    let found = list.len();
    emit(format!("{found} site · iletişim bilgileri kontrol ediliyor…"));
    let mut set = tokio::task::JoinSet::new();
    let mut enriched = vec![];
    for mut pr in list {
        if set.len() >= 8 {
            if let Some(Ok(x)) = set.join_next().await {
                enriched.push(x);
            }
        }
        let (own, comps) = (p.domain.clone(), p.competitors.clone());
        set.spawn(async move {
            tools::prospects::enrich(&mut pr, &own, &comps).await;
            pr
        });
    }
    while let Some(r) = set.join_next().await {
        if let Ok(x) = r {
            enriched.push(x);
        }
    }
    state.scan.running.store(false, Ordering::SeqCst);
    emit(String::new());
    let added = state.db.lock().save_prospects(project_id, &topic, &enriched).map_err(err)?;
    Ok(ProspectRun { added, found, errors })
}

#[tauri::command]
fn list_prospects(state: State<AppState>, project_id: i64) -> CmdResult<Vec<serde_json::Value>> {
    state.db.lock().prospects(project_id).map_err(err)
}

#[tauri::command]
fn update_prospect(state: State<AppState>, id: i64, status: String, note: String) -> CmdResult<()> {
    state.db.lock().update_prospect(id, &status, &note).map_err(err)
}

#[tauri::command]
fn delete_prospect(state: State<AppState>, id: i64) -> CmdResult<()> {
    state.db.lock().delete_prospect(id).map_err(err)
}

// ---------- indexing & Google ----------

/// Returns the IndexNow key (creating one on first use).
fn ensure_indexnow_key(state: &AppState) -> CmdResult<String> {
    let mut s = state.settings.lock();
    if !tools::indexnow::valid_key(&s.indexnow_key) {
        s.indexnow_key = tools::indexnow::new_key();
        s.save(&state.settings_path).map_err(err)?;
    }
    Ok(s.indexnow_key.clone())
}

#[derive(Serialize)]
struct IndexNowInfo {
    key: String,
    file_name: String,
    file_url: String,
    key_ok: bool,
}

#[tauri::command]
async fn indexnow_info(state: State<'_, AppState>, project_id: i64) -> CmdResult<IndexNowInfo> {
    let key = ensure_indexnow_key(&state)?;
    let domain = state.db.lock().project(project_id).map_err(err)?.domain;
    let key_ok = tools::indexnow::key_file_ok(&domain, &key).await;
    Ok(IndexNowInfo {
        file_name: format!("{key}.txt"),
        file_url: format!("{}{key}.txt", tools::indexnow::site_root(&domain)),
        key,
        key_ok,
    })
}

#[tauri::command]
async fn indexnow_save_keyfile(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<()> {
    let key = ensure_indexnow_key(&state)?;
    export_to(&app, &path, |p| std::fs::write(p, key).map_err(err))
}

#[derive(Serialize)]
pub struct IndexNowRun {
    result: Option<tools::indexnow::SubmitResult>,
    total: usize,
    pending: usize,
}

/// mode: "manual" (the given urls), "changed" (new/changed sitemap URLs), "all" (whole sitemap).
pub async fn indexnow_run(app: &AppHandle, project_id: i64, mode: &str, urls: Vec<String>) -> CmdResult<IndexNowRun> {
    let state = app.state::<AppState>();
    let key = ensure_indexnow_key(&state)?;
    let domain = state.db.lock().project(project_id).map_err(err)?.domain;
    if !tools::indexnow::key_file_ok(&domain, &key).await {
        return Err(format!("Anahtar dosyası sitede bulunamadı: {}{key}.txt", tools::indexnow::site_root(&domain)));
    }
    let pairs: Vec<(String, String)> = if mode == "manual" {
        urls.into_iter().map(|u| u.trim().to_string()).filter(|u| !u.is_empty()).map(|u| (u, String::new())).collect()
    } else {
        tools::indexnow::sitemap_urls(&domain, 50_000).await?
    };
    let total = pairs.len();
    let todo = if mode == "changed" { state.db.lock().indexnow_pending(project_id, &pairs).map_err(err)? } else { pairs };
    let pending = todo.len();
    if todo.is_empty() {
        return Ok(IndexNowRun { result: None, total, pending });
    }
    let list: Vec<String> = todo.iter().map(|(u, _)| u.clone()).collect();
    let r = tools::indexnow::submit(&domain, &key, &list).await?;
    if r.status < 300 {
        state.db.lock().indexnow_mark(project_id, &todo).map_err(err)?;
    }
    Ok(IndexNowRun { result: Some(r), total, pending })
}

#[tauri::command]
async fn indexnow_submit(app: AppHandle, project_id: i64, mode: String, urls: Vec<String>) -> CmdResult<IndexNowRun> {
    indexnow_run(&app, project_id, &mode, urls).await
}

fn gsc_ctx(state: &AppState, project_id: i64) -> CmdResult<(String, String, db::Project)> {
    let sa = state.settings.lock().gsc_service_account.clone();
    if sa.trim().is_empty() {
        return Err("Ayarlar'a Google servis hesabı JSON'unu girin".into());
    }
    let p = state.db.lock().project(project_id).map_err(err)?;
    let site = if p.gsc_site.trim().is_empty() { format!("sc-domain:{}", p.domain) } else { p.gsc_site.trim().to_string() };
    Ok((sa, site, p))
}

#[derive(Serialize)]
struct GscAccount {
    email: Option<String>,
    sites: Vec<String>,
}

#[tauri::command]
async fn gsc_sites(state: State<'_, AppState>) -> CmdResult<GscAccount> {
    let sa = state.settings.lock().gsc_service_account.clone();
    let email = tools::gsc::client_email(&sa);
    let sites = tools::gsc::sites(&sa).await?;
    Ok(GscAccount { email, sites })
}

#[tauri::command]
async fn gsc_performance(state: State<'_, AppState>, project_id: i64, days: i64, country_only: bool) -> CmdResult<Vec<tools::gsc::Row>> {
    let (sa, site, p) = gsc_ctx(&state, project_id)?;
    // Search Console uses ISO 3166-1 alpha-3 country codes.
    let country = if country_only { locations::alpha3(&p.country).unwrap_or("").to_string() } else { String::new() };
    tools::gsc::performance(&sa, &site, days, &country).await
}

#[tauri::command]
async fn gsc_submit_sitemap(state: State<'_, AppState>, project_id: i64, feed: String) -> CmdResult<()> {
    let (sa, site, _) = gsc_ctx(&state, project_id)?;
    tools::gsc::submit_sitemap(&sa, &site, feed.trim()).await
}

#[tauri::command]
async fn gsc_inspect(state: State<'_, AppState>, project_id: i64, urls: Vec<String>) -> CmdResult<Vec<tools::gsc::Inspection>> {
    let (sa, site, _) = gsc_ctx(&state, project_id)?;
    let urls: Vec<String> = urls.into_iter().map(|u| u.trim().to_string()).filter(|u| !u.is_empty()).collect();
    tools::gsc::inspect(&sa, &site, &urls).await
}

#[tauri::command]
async fn pagespeed(state: State<'_, AppState>, url: String, strategy: String) -> CmdResult<tools::pagespeed::SpeedReport> {
    let (key, lang) = {
        let s = state.settings.lock();
        (s.pagespeed_api_key.clone(), s.ui_language.clone())
    };
    let u = url.trim();
    let u = if u.contains("://") { u.to_string() } else { format!("https://{u}") };
    tools::pagespeed::run(&u, &strategy, &key, &lang).await
}

#[tauri::command]
async fn internal_links(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: i64,
    keyword: String,
    target: String,
) -> CmdResult<Vec<tools::internal::Suggestion>> {
    let (domain, audit) = {
        let db = state.db.lock();
        (db.project(project_id).map_err(err)?.domain, db.last_audit(project_id).map_err(err)?)
    };
    let target = target.trim();
    let target = if target.contains("://") { target.to_string() } else { format!("https://{}", target.trim_start_matches('/')) };
    let mut pages: Vec<String> = audit
        .map(|(_, r)| r.pages.into_iter().filter(|p| p.status == 200 && !p.noindex).map(|p| p.url).collect())
        .unwrap_or_default();
    if pages.is_empty() {
        pages = tools::indexnow::sitemap_urls(&domain, 500)
            .await
            .map_err(|_| "Önce Site denetimi çalıştırın (sayfa listesi gerekiyor)".to_string())?
            .into_iter()
            .map(|(u, _)| u)
            .collect();
    }
    pages.truncate(500);
    let total = pages.len();
    let mut set = tokio::task::JoinSet::new();
    let mut out = vec![];
    let mut done = 0;
    for u in pages {
        if set.len() >= 8 {
            if let Some(Ok(Some(x))) = set.join_next().await {
                out.push(x);
            }
            done += 1;
            let _ = tauri::Emitter::emit(&app, "internal-progress", format!("{done}/{total}"));
        }
        let (k, t) = (keyword.clone(), target.clone());
        set.spawn(async move {
            let r = tools::http().get(&u).send().await.ok()?;
            let final_url = r.url().to_string();
            let body = r.text().await.ok()?;
            tools::internal::check(&final_url, &body, &k, &t)
        });
    }
    while let Some(r) = set.join_next().await {
        if let Ok(Some(x)) = r {
            out.push(x);
        }
    }
    let _ = tauri::Emitter::emit(&app, "internal-progress", String::new());
    out.sort_by(|a, b| b.mentions.cmp(&a.mentions));
    Ok(out)
}

// ---------- per-page rankings ----------

#[tauri::command]
async fn page_rankings(app: AppHandle, state: State<'_, AppState>, project_id: i64, recrawl: bool, city: Option<String>) -> CmdResult<Vec<tools::pages::PageRow>> {
    let (p, subdomains, max, audit) = {
        let db = state.db.lock();
        let s = state.settings.lock();
        (db.project(project_id).map_err(err)?, s.include_subdomains, s.audit_max_pages.clamp(10, 5000), db.last_audit(project_id).map_err(err)?)
    };
    let pages = match audit {
        Some((_, r)) if !recrawl => r.pages,
        _ => {
            let app2 = app.clone();
            let progress = move |m: String| {
                let _ = tauri::Emitter::emit(&app2, "pages-progress", m);
            };
            let report = tools::audit::run(&progress, &p.domain, max).await?;
            state.db.lock().save_audit(project_id, &report).map_err(err)?;
            let _ = tauri::Emitter::emit(&app, "pages-progress", String::new());
            report.pages
        }
    };
    let pc = p.for_city(city.as_deref().unwrap_or(""));
    let rows = state.db.lock().overview(&pc, subdomains).map_err(err)?;
    Ok(tools::pages::build(&pages, &rows, &p.name, &p.language))
}

// ---------- technical tools ----------

// ---------- site intelligence, monitoring, dashboard, AI ----------

#[tauri::command]
async fn intel_scan(state: State<'_, AppState>, project_id: i64, domain: Option<String>) -> CmdResult<tools::intel::Intel> {
    let own_domain = state.db.lock().project(project_id).map_err(err)?.domain;
    let target = domain
        .map(|d| crate::domain::normalize_domain(&d))
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| own_domain.clone());
    let own = target == own_domain;
    let key = state.settings.lock().pagespeed_api_key.clone();
    let it = tools::intel::run(&target, tools::intel::Options { own, google_key: key }).await;
    state.db.lock().save_intel(&it).map_err(err)?;
    Ok(it)
}

#[tauri::command]
fn intel_last(state: State<AppState>, domain: String) -> CmdResult<Option<tools::intel::Intel>> {
    state.db.lock().last_intel(&crate::domain::normalize_domain(&domain)).map_err(err)
}

#[tauri::command]
fn intel_history(state: State<AppState>, domain: String) -> CmdResult<Vec<(String, i64)>> {
    state.db.lock().intel_scores(&crate::domain::normalize_domain(&domain)).map_err(err)
}

#[derive(Serialize)]
struct UptimeStats {
    enabled: bool,
    minutes: u64,
    /// (ts, ok, ms, status) for the last 24 hours
    points: Vec<(i64, bool, i64, i64)>,
    up_24h: Option<f64>,
    up_7d: Option<f64>,
    avg_ms: Option<f64>,
}

#[tauri::command]
fn uptime_stats(state: State<AppState>, project_id: i64) -> CmdResult<UptimeStats> {
    let s = state.settings.lock().clone();
    let now = chrono::Utc::now().timestamp();
    let week = state.db.lock().uptime_points(project_id, now - 7 * 86_400).map_err(err)?;
    let pct = |v: &[&(i64, bool, i64, i64)]| if v.is_empty() { None } else { Some(v.iter().filter(|x| x.1).count() as f64 / v.len() as f64) };
    let day: Vec<&(i64, bool, i64, i64)> = week.iter().filter(|x| x.0 >= now - 86_400).collect();
    let all: Vec<&(i64, bool, i64, i64)> = week.iter().collect();
    let oks: Vec<i64> = day.iter().filter(|x| x.1).map(|x| x.2).collect();
    Ok(UptimeStats {
        enabled: s.uptime_minutes > 0,
        minutes: s.uptime_minutes,
        up_24h: pct(&day),
        up_7d: pct(&all),
        avg_ms: if oks.is_empty() { None } else { Some(oks.iter().sum::<i64>() as f64 / oks.len() as f64) },
        points: day.into_iter().cloned().collect(),
    })
}

#[tauri::command]
async fn uptime_check_now(state: State<'_, AppState>, project_id: i64) -> CmdResult<(bool, i64, i64)> {
    let d = state.db.lock().project(project_id).map_err(err)?.domain;
    let r = monitor::ping(&d).await;
    if r.2 == 0 && !monitor::online().await {
        return Err("İnternet bağlantısı yok".into());
    }
    state.db.lock().save_uptime(project_id, chrono::Utc::now().timestamp(), r.0, r.1, r.2).map_err(err)?;
    Ok(r)
}

#[tauri::command]
fn visibility_trend(state: State<AppState>, project_id: i64, city: Option<String>) -> CmdResult<Vec<db::TrendPoint>> {
    let subs = state.settings.lock().include_subdomains;
    let db = state.db.lock();
    let p = db.project(project_id).map_err(err)?.for_city(city.as_deref().unwrap_or(""));
    db.visibility_trend(&p, subs).map_err(err)
}

/// Asks Claude for a short, prioritised review of the collected data.
#[tauri::command]
async fn ai_review(state: State<'_, AppState>, context: String, lang: String) -> CmdResult<String> {
    let key = state.settings.lock().anthropic_api_key.trim().to_string();
    if key.is_empty() {
        return Err("no_ai_key".into());
    }
    let language = match lang.as_str() {
        "en" => "English",
        "ru" => "Russian",
        _ => "Turkish",
    };
    let prompt = format!(
        "Below is data an SEO desktop tool collected about one website: rankings, a site audit, site intelligence (DNS, SSL, security headers, reputation, speed) and a list of open tasks. Write a review for the site owner in {language}.\n\
         1) In one or two sentences, what the site does and how visible it is in search right now.\n\
         2) The five changes that will move rankings most, in order. For each: what to do, where (URL or setting), and why it matters.\n\
         3) Anything urgent for trust or security (blacklists, expiring certificate or domain, exposed files).\n\
         4) A realistic two-week plan.\n\
         Only use what is in the data; say so when something is unknown. Plain language, short paragraphs, bullet points allowed, no headings.\n\n<data>\n{context}\n</data>"
    );
    let body = serde_json::json!({
        "model": "claude-opus-5-5",
        "max_tokens": 16000,
        "output_config": {"effort": "medium"},
        "fallbacks": "default",
        "messages": [{"role": "user", "content": prompt}]
    });
    let http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(600)).build().map_err(err)?;
    let r = http
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", key)
        .header("anthropic-version", "2026-10-21")
        .header("anthropic-beta", "server-side-fallback-2026-07-01")
        .json(&body)
        .send()
        .await
        .map_err(err)?;
    let status = r.status();
    let v: serde_json::Value = r.json().await.map_err(err)?;
    if !status.is_success() {
        return Err(v["error"]["message"].as_str().map(String::from).unwrap_or_else(|| format!("HTTP {status}")));
    }
    if v["stop_reason"] == "refusal" {
        return Err("refusal".into());
    }
    let text: String = v["content"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    Ok(text)
}

#[tauri::command]
async fn redirect_check(state: State<'_, AppState>, project_id: i64, urls: Vec<String>) -> CmdResult<Vec<tools::tech::Chain>> {
    let list: Vec<String> = urls.into_iter().map(|u| u.trim().to_string()).filter(|u| !u.is_empty()).collect();
    let list = if list.is_empty() {
        let d = state.db.lock().project(project_id).map_err(err)?.domain;
        tools::tech::variants(&d)
    } else {
        list.into_iter().map(|u| if u.contains("://") { u } else { format!("https://{u}") }).take(50).collect()
    };
    let mut set = tokio::task::JoinSet::new();
    for (i, u) in list.into_iter().enumerate() {
        set.spawn(async move { (i, tools::tech::chain(&u).await) });
    }
    let mut out = vec![];
    while let Some(Ok(x)) = set.join_next().await {
        out.push(x);
    }
    out.sort_by_key(|(i, _)| *i);
    Ok(out.into_iter().map(|(_, c)| c).collect())
}

#[derive(Serialize)]
struct RobotsResult {
    robots_url: String,
    found: bool,
    content: String,
    sitemaps: Vec<String>,
    checks: Vec<(String, String, tools::tech::RobotsVerdict)>,
}

#[tauri::command]
async fn robots_test(state: State<'_, AppState>, project_id: i64, paths: Vec<String>, content: Option<String>) -> CmdResult<RobotsResult> {
    let d = state.db.lock().project(project_id).map_err(err)?.domain;
    let robots_url = format!("{}robots.txt", tools::indexnow::site_root(&d));
    let (found, text) = match content.filter(|c| !c.trim().is_empty()) {
        Some(c) => (true, c),
        None => match tools::http().get(&robots_url).send().await {
            Ok(r) if r.status().is_success() => (true, r.text().await.unwrap_or_default()),
            _ => (false, String::new()),
        },
    };
    let mut checks = vec![];
    for p in paths.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).take(100) {
        let path = match url::Url::parse(p) {
            Ok(u) => format!("{}{}", u.path(), u.query().map(|q| format!("?{q}")).unwrap_or_default()),
            Err(_) => if p.starts_with('/') { p.to_string() } else { format!("/{p}") },
        };
        for agent in ["Googlebot", "Bingbot", "YandexBot"] {
            checks.push((p.to_string(), agent.to_string(), tools::tech::check(&text, agent, &path)));
        }
    }
    Ok(RobotsResult { robots_url, found, sitemaps: tools::tech::sitemaps(&text), content: text, checks })
}

// ---------- exports ----------

/// Lets `write` create the file the user picked. Android hands out content://
/// addresses that normal file APIs cannot open, so there the file is made in
/// the cache folder and copied over.
fn export_to(app: &AppHandle, path: &str, write: impl FnOnce(&Path) -> CmdResult<()>) -> CmdResult<()> {
    #[cfg(desktop)]
    {
        let _ = app;
        write(Path::new(path))
    }
    #[cfg(mobile)]
    {
        use std::io::Write;
        use tauri_plugin_fs::{FilePath, FsExt, OpenOptions};
        let dir = app.path().app_cache_dir().map_err(err)?;
        std::fs::create_dir_all(&dir).map_err(err)?;
        let tmp = dir.join("export.tmp");
        write(&tmp)?;
        let data = std::fs::read(&tmp).map_err(err)?;
        let _ = std::fs::remove_file(&tmp);
        let target: FilePath = path.parse().map_err(|_| "path".to_string())?;
        let mut opts = OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        app.fs().open(target, opts).and_then(|mut f| f.write_all(&data)).map_err(err)
    }
}

/// "pdf" or "xlsx": given by the UI, since Android paths carry no extension.
fn wants_pdf(format: &Option<String>, path: &str) -> bool {
    match format {
        Some(f) => f.eq_ignore_ascii_case("pdf"),
        None => path.to_lowercase().ends_with(".pdf"),
    }
}

#[tauri::command]
async fn write_text_file(app: AppHandle, path: String, content: String) -> CmdResult<()> {
    export_to(&app, &path, |p| std::fs::write(p, content).map_err(err))
}

#[tauri::command]
async fn export_rankings(app: AppHandle, state: State<'_, AppState>, project_id: i64, path: String, city: Option<String>, format: Option<String>) -> CmdResult<()> {
    let (subs, nf) = {
        let s = state.settings.lock();
        (s.include_subdomains, s.not_found_label())
    };
    let db = state.db.lock();
    let p = db.project(project_id).map_err(err)?.for_city(city.as_deref().unwrap_or(""));
    let rows = db.overview(&p, subs).map_err(err)?;
    let trend = db.project_trend(&p, subs).map_err(err)?;
    drop(db);
    let pdf = wants_pdf(&format, &path);
    export_to(&app, &path, |out| {
        if pdf {
            export::rankings_pdf(out, &p, &rows, &trend, &nf).map_err(err)
        } else {
            export::rankings_xlsx(out, &p, &rows, &trend, &nf).map_err(err)
        }
    })
}

#[tauri::command]
async fn export_audit(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: i64,
    path: String,
    labels: std::collections::HashMap<String, String>,
    format: Option<String>,
) -> CmdResult<()> {
    let db = state.db.lock();
    let p = db.project(project_id).map_err(err)?;
    let (_, report) = db.last_audit(project_id).map_err(err)?.ok_or("Önce site denetimi çalıştır")?;
    drop(db);
    let pdf = wants_pdf(&format, &path);
    export_to(&app, &path, |out| {
        if pdf {
            let label = |c: &str| labels.get(c).cloned().unwrap_or_else(|| c.to_string());
            export::audit_pdf(out, &p.domain, &report, &label).map_err(err)
        } else {
            export::audit_xlsx(out, &report).map_err(err)
        }
    })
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

#[cfg(desktop)]
fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

#[cfg(desktop)]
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
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .on_window_event(|window, event| {
            // Only desktops have a tray to hide in.
            if cfg!(mobile) {
                return;
            }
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
            let mut settings = Settings::load(&settings_path);
            if cfg!(mobile) {
                // The free mode needs a second browser window, which phones do not have.
                settings.method = "api".into();
            }
            app.manage(AppState {
                db: Mutex::new(db),
                settings: Mutex::new(settings),
                settings_path,
                scan: Default::default(),
            });
            #[cfg(desktop)]
            setup_tray(app)?;
            // Android 13+ shows no notifications until the user allows them.
            #[cfg(mobile)]
            {
                use tauri_plugin_notification::NotificationExt;
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    let _ = handle.notification().request_permission();
                });
            }
            scheduler::spawn(app.handle().clone());
            monitor::spawn(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            intel_scan,
            intel_last,
            intel_history,
            uptime_stats,
            uptime_check_now,
            visibility_trend,
            ai_review,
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
            analyze_page,
            find_prospects,
            list_prospects,
            update_prospect,
            delete_prospect,
            write_text_file,
            indexnow_info,
            indexnow_save_keyfile,
            indexnow_submit,
            gsc_sites,
            gsc_performance,
            gsc_submit_sitemap,
            gsc_inspect,
            pagespeed,
            internal_links,
            page_rankings,
            scan_features,
            redirect_check,
            robots_test,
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
