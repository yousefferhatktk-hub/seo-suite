//! SQLite storage: projects, keywords, scans and their raw results.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::domain::{host_matches, normalize_domain};

pub const ENGINES: [&str; 3] = ["google", "bing", "yandex"];

/// Stand-in position for "not found" when averaging / comparing (deeper than any scan).
pub const NOT_FOUND: i64 = 201;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Project {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    pub domain: String,
    #[serde(default)]
    pub competitors: Vec<String>,
    pub country: String,
    pub language: String,
    /// Display label of the city, empty for whole country.
    #[serde(default)]
    pub city: String,
    /// Google / DataForSEO canonical location name for the city.
    #[serde(default)]
    pub google_location: String,
    /// Yandex `lr` region id, overrides the country default when set.
    #[serde(default)]
    pub yandex_region: Option<u32>,
    pub engines: Vec<String>,
    /// Search Console property, e.g. "sc-domain:example.com" or "https://www.example.com/".
    #[serde(default)]
    pub gsc_site: String,
    /// More cities scanned separately besides the main one (`city`).
    #[serde(default)]
    pub extra_cities: Vec<CityLoc>,
    /// City key the DB queries use: "" = main location, otherwise an extra city label.
    #[serde(skip)]
    pub scan_city: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CityLoc {
    pub label: String,
    #[serde(default)]
    pub google_location: String,
    #[serde(default)]
    pub yandex_region: Option<u32>,
}

impl Project {
    /// (key, display label) of every location: main first, then extra cities.
    pub fn city_keys(&self) -> Vec<(String, String)> {
        let main = if self.city.is_empty() { self.country.clone() } else { self.city.clone() };
        let mut v = vec![(String::new(), main)];
        for c in &self.extra_cities {
            if !c.label.trim().is_empty() && c.label != self.city && !v.iter().any(|(k, _)| k == &c.label) {
                v.push((c.label.clone(), c.label.clone()));
            }
        }
        v
    }

    /// This project as seen from one location (for URL building and DB queries).
    pub fn for_city(&self, key: &str) -> Project {
        let mut p = self.clone();
        p.scan_city = String::new();
        if let Some(c) = self.extra_cities.iter().find(|c| c.label == key && !key.is_empty()) {
            p.city = c.label.clone();
            p.google_location = c.google_location.clone();
            p.yandex_region = c.yandex_region;
            p.scan_city = key.to_string();
        }
        p
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct ResultRow {
    pub position: i64,
    pub page: i64,
    pub url: String,
    pub domain: String,
    pub title: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct EngineCell {
    pub scan_id: Option<i64>,
    pub scanned_at: Option<String>,
    pub status: Option<String>,
    pub error: Option<String>,
    /// All positions of the tracked domain in this scan.
    pub matches: Vec<ResultRow>,
    /// Best position in the previous successful scan (None = not in top 100 / no scan).
    pub previous_best: Option<i64>,
    pub had_previous: bool,
    /// Best position per competitor domain.
    pub competitors: Vec<(String, Option<i64>)>,
    /// Position of the site in the map (local pack) results, if any.
    pub local: Option<i64>,
    /// Position of the site among the ads, if any.
    pub ad: Option<i64>,
}

#[derive(Serialize, Clone, Debug)]
pub struct KeywordRow {
    pub id: i64,
    pub keyword: String,
    pub engines: Vec<(String, EngineCell)>,
}

#[derive(Serialize, Clone, Debug)]
pub struct HistoryPoint {
    pub scanned_at: String,
    pub best: Option<i64>,
}

#[derive(Serialize, Debug, Clone)]
pub struct TrendPoint {
    pub engine: String,
    pub day: String,
    pub visibility: f64,
    pub avg: Option<f64>,
    pub top10: usize,
    pub found: usize,
    pub measured: usize,
}

/// Approximate desktop organic CTR by position (same curve as the UI).
pub fn ctr(p: Option<i64>) -> f64 {
    const C: [f64; 11] = [0.0, 0.28, 0.15, 0.11, 0.08, 0.07, 0.05, 0.04, 0.03, 0.025, 0.02];
    match p {
        Some(p) if (1..=10).contains(&p) => C[p as usize],
        Some(p) if p <= 20 && p > 0 => 0.01,
        _ => 0.0,
    }
}

pub struct Db {
    conn: Connection,
}

pub struct NewResult {
    pub position: i64,
    pub page: i64,
    pub url: String,
    pub title: String,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            r#"
            PRAGMA journal_mode=WAL;
            PRAGMA foreign_keys=ON;
            CREATE TABLE IF NOT EXISTS projects (
                id INTEGER PRIMARY KEY,
                data TEXT NOT NULL,
                created_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE TABLE IF NOT EXISTS keywords (
                id INTEGER PRIMARY KEY,
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                keyword TEXT NOT NULL,
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                UNIQUE(project_id, keyword)
            );
            CREATE TABLE IF NOT EXISTS scans (
                id INTEGER PRIMARY KEY,
                keyword_id INTEGER NOT NULL REFERENCES keywords(id) ON DELETE CASCADE,
                engine TEXT NOT NULL,
                method TEXT NOT NULL,
                status TEXT NOT NULL,
                error TEXT,
                scanned_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE INDEX IF NOT EXISTS idx_scans_kw ON scans(keyword_id, engine, id);
            CREATE TABLE IF NOT EXISTS results (
                scan_id INTEGER NOT NULL REFERENCES scans(id) ON DELETE CASCADE,
                position INTEGER NOT NULL,
                page INTEGER NOT NULL,
                url TEXT NOT NULL,
                domain TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT ''
            );
            CREATE INDEX IF NOT EXISTS idx_results_scan ON results(scan_id);
            CREATE TABLE IF NOT EXISTS own_links (
                id INTEGER PRIMARY KEY,
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                source_url TEXT NOT NULL,
                note TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                UNIQUE(project_id, source_url)
            );
            CREATE TABLE IF NOT EXISTS link_checks (
                id INTEGER PRIMARY KEY,
                link_id INTEGER NOT NULL REFERENCES own_links(id) ON DELETE CASCADE,
                checked_at TEXT NOT NULL DEFAULT (datetime('now')),
                data TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_link_checks ON link_checks(link_id, id);
            CREATE TABLE IF NOT EXISTS prospects (
                id INTEGER PRIMARY KEY,
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                domain TEXT NOT NULL,
                topic TEXT NOT NULL DEFAULT '',
                data TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'new',
                note TEXT NOT NULL DEFAULT '',
                found_at TEXT NOT NULL DEFAULT (datetime('now')),
                UNIQUE(project_id, domain)
            );
            CREATE TABLE IF NOT EXISTS indexnow_log (
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                url TEXT NOT NULL,
                lastmod TEXT NOT NULL DEFAULT '',
                submitted_at TEXT NOT NULL DEFAULT (datetime('now')),
                PRIMARY KEY(project_id, url)
            );
            CREATE TABLE IF NOT EXISTS serp_features (
                scan_id INTEGER NOT NULL REFERENCES scans(id) ON DELETE CASCADE,
                kind TEXT NOT NULL,
                position INTEGER NOT NULL,
                url TEXT NOT NULL,
                domain TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT ''
            );
            CREATE INDEX IF NOT EXISTS idx_features_scan ON serp_features(scan_id);
            CREATE TABLE IF NOT EXISTS audits (
                id INTEGER PRIMARY KEY,
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                data TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS intel (
                id INTEGER PRIMARY KEY,
                domain TEXT NOT NULL,
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                score INTEGER NOT NULL,
                data TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_intel_domain ON intel(domain, id);
            CREATE TABLE IF NOT EXISTS uptime (
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                ts INTEGER NOT NULL,
                ok INTEGER NOT NULL,
                ms INTEGER NOT NULL,
                status INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_uptime ON uptime(project_id, ts);
            "#,
        )?;
        // v1.4: scans per city ("" = main location).
        let has_city: bool = conn
            .prepare("SELECT 1 FROM pragma_table_info('scans') WHERE name='city'")?
            .exists([])?;
        if !has_city {
            conn.execute_batch("ALTER TABLE scans ADD COLUMN city TEXT NOT NULL DEFAULT ''")?;
        }
        Ok(Self { conn })
    }

    // ---------- projects ----------

    pub fn save_project(&self, mut p: Project) -> Result<Project> {
        p.domain = normalize_domain(&p.domain);
        p.competitors = p
            .competitors
            .iter()
            .map(|c| normalize_domain(c))
            .filter(|c| !c.is_empty())
            .collect();
        if p.id == 0 {
            self.conn.execute("INSERT INTO projects(data) VALUES (?1)", params![serde_json::to_string(&p)?])?;
            p.id = self.conn.last_insert_rowid();
        }
        self.conn.execute(
            "UPDATE projects SET data=?1 WHERE id=?2",
            params![serde_json::to_string(&p)?, p.id],
        )?;
        Ok(p)
    }

    pub fn delete_project(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM projects WHERE id=?1", params![id])?;
        Ok(())
    }

    pub fn projects(&self) -> Result<Vec<Project>> {
        let mut st = self.conn.prepare("SELECT id, data FROM projects ORDER BY id")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = vec![];
        for row in rows {
            let (id, data) = row?;
            if let Ok(mut p) = serde_json::from_str::<Project>(&data) {
                p.id = id;
                out.push(p);
            }
        }
        Ok(out)
    }

    pub fn project(&self, id: i64) -> Result<Project> {
        let data: String = self.conn.query_row("SELECT data FROM projects WHERE id=?1", params![id], |r| r.get(0))?;
        let mut p: Project = serde_json::from_str(&data)?;
        p.id = id;
        Ok(p)
    }

    // ---------- keywords ----------

    /// Adds keywords (one per line), skipping blanks and duplicates. Returns how many were new.
    pub fn add_keywords(&self, project_id: i64, text: &str) -> Result<usize> {
        let mut n = 0;
        for kw in text.lines().map(|l| l.trim()).filter(|l| !l.is_empty()) {
            n += self.conn.execute(
                "INSERT OR IGNORE INTO keywords(project_id, keyword) VALUES (?1, ?2)",
                params![project_id, kw],
            )?;
        }
        Ok(n)
    }

    pub fn delete_keywords(&self, ids: &[i64]) -> Result<()> {
        for id in ids {
            self.conn.execute("DELETE FROM keywords WHERE id=?1", params![id])?;
        }
        Ok(())
    }

    pub fn keywords(&self, project_id: i64) -> Result<Vec<(i64, String)>> {
        let mut st = self.conn.prepare("SELECT id, keyword FROM keywords WHERE project_id=?1 ORDER BY id")?;
        let rows = st.query_map(params![project_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ---------- scans ----------

    pub fn save_scan(
        &self,
        keyword_id: i64,
        engine: &str,
        method: &str,
        outcome: std::result::Result<&[NewResult], &str>,
    ) -> Result<i64> {
        self.save_scan_city(keyword_id, engine, "", method, outcome)
    }

    pub fn save_scan_city(
        &self,
        keyword_id: i64,
        engine: &str,
        city: &str,
        method: &str,
        outcome: std::result::Result<&[NewResult], &str>,
    ) -> Result<i64> {
        let (status, error) = match &outcome {
            Ok(_) => ("ok", None),
            Err(e) => ("error", Some(e.to_string())),
        };
        self.conn.execute(
            "INSERT INTO scans(keyword_id, engine, method, status, error, city) VALUES (?1,?2,?3,?4,?5,?6)",
            params![keyword_id, engine, method, status, error, city],
        )?;
        let scan_id = self.conn.last_insert_rowid();
        if let Ok(results) = outcome {
            let tx = self.conn.unchecked_transaction()?;
            {
                let mut st = tx.prepare(
                    "INSERT INTO results(scan_id, position, page, url, domain, title) VALUES (?1,?2,?3,?4,?5,?6)",
                )?;
                for r in results {
                    st.execute(params![
                        scan_id,
                        r.position,
                        r.page,
                        r.url,
                        crate::domain::host_of(&r.url),
                        r.title
                    ])?;
                }
            }
            tx.commit()?;
        }
        Ok(scan_id)
    }

    pub fn scan_results(&self, scan_id: i64) -> Result<Vec<ResultRow>> {
        let mut st = self.conn.prepare(
            "SELECT position, page, url, domain, title FROM results WHERE scan_id=?1 ORDER BY position",
        )?;
        let rows = st.query_map(params![scan_id], |r| {
            Ok(ResultRow { position: r.get(0)?, page: r.get(1)?, url: r.get(2)?, domain: r.get(3)?, title: r.get(4)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn features(&self, scan_id: i64) -> Result<Vec<serde_json::Value>> {
        let mut st = self.conn.prepare("SELECT kind, position, url, domain, title FROM serp_features WHERE scan_id=?1 ORDER BY kind, position")?;
        let rows = st.query_map(params![scan_id], |r| {
            Ok(serde_json::json!({ "kind": r.get::<_, String>(0)?, "position": r.get::<_, i64>(1)?, "url": r.get::<_, String>(2)?, "domain": r.get::<_, String>(3)?, "title": r.get::<_, String>(4)? }))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn save_features(&self, scan_id: i64, kind: &str, list: &[NewResult]) -> Result<()> {
        for r in list {
            self.conn.execute(
                "INSERT INTO serp_features(scan_id, kind, position, url, domain, title) VALUES (?1,?2,?3,?4,?5,?6)",
                params![scan_id, kind, r.position, r.url, crate::domain::host_of(&r.url), r.title],
            )?;
        }
        Ok(())
    }

    /// Best position of `domain` in a SERP feature ("local" | "ad") of a scan.
    fn feature_pos(&self, scan_id: i64, kind: &str, domain: &str, subdomains: bool) -> Result<Option<i64>> {
        let mut st = self.conn.prepare("SELECT position, domain FROM serp_features WHERE scan_id=?1 AND kind=?2 ORDER BY position")?;
        let rows: Vec<(i64, String)> = st.query_map(params![scan_id, kind], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(rows
            .into_iter()
            .find(|(_, d)| if subdomains { host_matches(d, domain) } else { d == domain })
            .map(|(p, _)| p))
    }

    fn matches_in(&self, scan_id: i64, domain: &str, subdomains: bool) -> Result<Vec<ResultRow>> {
        Ok(self
            .scan_results(scan_id)?
            .into_iter()
            .filter(|r| if subdomains { host_matches(&r.domain, domain) } else { r.domain == domain })
            .collect())
    }

    fn last_scans(&self, keyword_id: i64, engine: &str, city: &str, limit: usize) -> Result<Vec<(i64, String, String, Option<String>)>> {
        let mut st = self.conn.prepare(
            "SELECT id, scanned_at, status, error FROM scans WHERE keyword_id=?1 AND engine=?2 AND city=?3 ORDER BY id DESC LIMIT ?4",
        )?;
        let rows = st.query_map(params![keyword_id, engine, city, limit as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Table data for a project: each keyword with the latest result per engine.
    pub fn overview(&self, project: &Project, subdomains: bool) -> Result<Vec<KeywordRow>> {
        let mut out = vec![];
        for (kid, kw) in self.keywords(project.id)? {
            let mut engines = vec![];
            for engine in ENGINES {
                let mut cell = EngineCell::default();
                let scans = self.last_scans(kid, engine, &project.scan_city, 20)?;
                if let Some((sid, at, status, error)) = scans.first().cloned() {
                    cell.scan_id = Some(sid);
                    cell.scanned_at = Some(at);
                    cell.status = Some(status.clone());
                    cell.error = error;
                    if status == "ok" {
                        cell.matches = self.matches_in(sid, &project.domain, subdomains)?;
                        cell.local = self.feature_pos(sid, "local", &project.domain, subdomains)?;
                        cell.ad = self.feature_pos(sid, "ad", &project.domain, subdomains)?;
                        for c in &project.competitors {
                            let best = self.matches_in(sid, c, subdomains)?.first().map(|r| r.position);
                            cell.competitors.push((c.clone(), best));
                        }
                    }
                    if let Some((psid, ..)) = scans.iter().skip(1).find(|s| s.2 == "ok") {
                        cell.had_previous = true;
                        cell.previous_best = self.matches_in(*psid, &project.domain, subdomains)?.first().map(|r| r.position);
                    }
                }
                engines.push((engine.to_string(), cell));
            }
            out.push(KeywordRow { id: kid, keyword: kw, engines });
        }
        Ok(out)
    }

    pub fn history(&self, project: &Project, keyword_id: i64, engine: &str, subdomains: bool) -> Result<Vec<HistoryPoint>> {
        let mut st = self.conn.prepare(
            "SELECT id, scanned_at FROM scans WHERE keyword_id=?1 AND engine=?2 AND city=?3 AND status='ok' ORDER BY id",
        )?;
        let rows: Vec<(i64, String)> = st
            .query_map(params![keyword_id, engine, project.scan_city], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let mut out = vec![];
        for (sid, at) in rows {
            let best = self.matches_in(sid, &project.domain, subdomains)?.first().map(|r| r.position);
            out.push(HistoryPoint { scanned_at: at, best });
        }
        Ok(out)
    }

    // ---------- own backlinks ----------

    /// Adds linking page URLs (one per line). Returns how many were new.
    pub fn add_own_links(&self, project_id: i64, text: &str) -> Result<usize> {
        let mut n = 0;
        for line in text.lines().map(|l| l.trim()).filter(|l| l.starts_with("http")) {
            n += self.conn.execute(
                "INSERT OR IGNORE INTO own_links(project_id, source_url) VALUES (?1, ?2)",
                params![project_id, line],
            )?;
        }
        Ok(n)
    }

    pub fn delete_own_links(&self, ids: &[i64]) -> Result<()> {
        for id in ids {
            self.conn.execute("DELETE FROM own_links WHERE id=?1", params![id])?;
        }
        Ok(())
    }

    pub fn own_link_ids(&self, project_id: i64) -> Result<Vec<(i64, String)>> {
        let mut st = self.conn.prepare("SELECT id, source_url FROM own_links WHERE project_id=?1 ORDER BY id")?;
        let rows = st.query_map(params![project_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn save_link_check(&self, link_id: i64, check: &crate::tools::monitor::LinkCheck) -> Result<()> {
        self.conn.execute(
            "INSERT INTO link_checks(link_id, data) VALUES (?1, ?2)",
            params![link_id, serde_json::to_string(check)?],
        )?;
        Ok(())
    }

    /// Each own link with its latest check and whether it changed since the one before.
    pub fn own_links(&self, project_id: i64) -> Result<Vec<serde_json::Value>> {
        let mut out = vec![];
        for (id, url) in self.own_link_ids(project_id)? {
            let mut st = self.conn.prepare("SELECT checked_at, data FROM link_checks WHERE link_id=?1 ORDER BY id DESC LIMIT 2")?;
            let checks: Vec<(String, String)> = st.query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            let parse = |s: &String| serde_json::from_str::<serde_json::Value>(s).unwrap_or_default();
            let last = checks.first().map(|c| parse(&c.1));
            let prev = checks.get(1).map(|c| parse(&c.1));
            let lost = matches!((&last, &prev), (Some(l), Some(p)) if p["found"] == true && l["found"] == false);
            out.push(serde_json::json!({
                "id": id,
                "source_url": url,
                "checked_at": checks.first().map(|c| c.0.clone()),
                "last": last,
                "lost_since_previous": lost,
            }));
        }
        Ok(out)
    }

    // ---------- site intelligence ----------

    pub fn save_intel(&self, it: &crate::tools::intel::Intel) -> Result<()> {
        self.conn.execute(
            "INSERT INTO intel(domain, score, data) VALUES (?1, ?2, ?3)",
            params![it.domain, it.score, serde_json::to_string(it)?],
        )?;
        // keep the last 60 reports per domain
        self.conn.execute(
            "DELETE FROM intel WHERE domain=?1 AND id NOT IN (SELECT id FROM intel WHERE domain=?1 ORDER BY id DESC LIMIT 60)",
            params![it.domain],
        )?;
        Ok(())
    }

    pub fn last_intel(&self, domain: &str) -> Result<Option<crate::tools::intel::Intel>> {
        let d: Option<String> = self
            .conn
            .query_row("SELECT data FROM intel WHERE domain=?1 ORDER BY id DESC LIMIT 1", params![domain], |r| r.get(0))
            .optional()?;
        Ok(d.and_then(|d| serde_json::from_str(&d).ok()))
    }

    /// (date, score) history, oldest first.
    pub fn intel_scores(&self, domain: &str) -> Result<Vec<(String, i64)>> {
        let mut st = self.conn.prepare("SELECT created_at, score FROM intel WHERE domain=?1 ORDER BY id DESC LIMIT 30")?;
        let mut v: Vec<(String, i64)> = st.query_map(params![domain], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        v.reverse();
        Ok(v)
    }

    // ---------- uptime ----------

    pub fn save_uptime(&self, project_id: i64, ts: i64, ok: bool, ms: i64, status: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO uptime(project_id, ts, ok, ms, status) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![project_id, ts, ok, ms, status],
        )?;
        self.conn.execute("DELETE FROM uptime WHERE ts < ?1", params![ts - 35 * 86_400])?;
        Ok(())
    }

    /// (ts, ok, ms, status) since `since`, oldest first.
    pub fn uptime_points(&self, project_id: i64, since: i64) -> Result<Vec<(i64, bool, i64, i64)>> {
        let mut st = self.conn.prepare("SELECT ts, ok, ms, status FROM uptime WHERE project_id=?1 AND ts>=?2 ORDER BY ts")?;
        let v = st.query_map(params![project_id, since], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        Ok(v.collect::<Result<_, _>>()?)
    }

    // ---------- visibility trend ----------

    /// Per engine and day: CTR-weighted visibility (0..1), average position of
    /// found keywords, number in the top 10 and number of keywords measured.
    /// A keyword keeps its last known position until it is scanned again.
    pub fn visibility_trend(&self, project: &Project, subdomains: bool) -> Result<Vec<TrendPoint>> {
        let kws = self.keywords(project.id)?;
        let mut out = vec![];
        for engine in ENGINES {
            // (day, keyword index, best position)
            let mut events: Vec<(String, usize, Option<i64>)> = vec![];
            for (i, (kid, _)) in kws.iter().enumerate() {
                let mut st = self.conn.prepare(
                    "SELECT id, substr(scanned_at,1,10) FROM scans WHERE keyword_id=?1 AND engine=?2 AND city=?3 AND status='ok' ORDER BY id",
                )?;
                let rows: Vec<(i64, String)> = st.query_map(params![kid, engine, project.scan_city], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
                for (sid, day) in rows {
                    let best = self.matches_in(sid, &project.domain, subdomains)?.first().map(|r| r.position);
                    events.push((day, i, best));
                }
            }
            if events.is_empty() {
                continue;
            }
            events.sort_by(|a, b| a.0.cmp(&b.0));
            let mut cur: Vec<Option<Option<i64>>> = vec![None; kws.len()];
            let mut idx = 0;
            while idx < events.len() {
                let day = events[idx].0.clone();
                while idx < events.len() && events[idx].0 == day {
                    cur[events[idx].1] = Some(events[idx].2);
                    idx += 1;
                }
                let measured: Vec<Option<i64>> = cur.iter().filter_map(|x| *x).collect();
                let n = measured.len();
                let found: Vec<i64> = measured.iter().filter_map(|x| *x).collect();
                let vis: f64 = measured.iter().map(|p| ctr(*p)).sum::<f64>();
                out.push(TrendPoint {
                    engine: engine.to_string(),
                    day,
                    visibility: if n > 0 { vis / (n as f64 * ctr(Some(1))) } else { 0.0 },
                    avg: if found.is_empty() { None } else { Some(found.iter().sum::<i64>() as f64 / found.len() as f64) },
                    top10: found.iter().filter(|p| **p <= 10).count(),
                    found: found.len(),
                    measured: n,
                });
            }
        }
        Ok(out)
    }

    // ---------- audits ----------

    pub fn save_audit(&self, project_id: i64, report: &crate::tools::audit::AuditReport) -> Result<()> {
        self.conn.execute(
            "INSERT INTO audits(project_id, data) VALUES (?1, ?2)",
            params![project_id, serde_json::to_string(report)?],
        )?;
        Ok(())
    }

    /// Latest audit with its date.
    pub fn last_audit(&self, project_id: i64) -> Result<Option<(String, crate::tools::audit::AuditReport)>> {
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT created_at, data FROM audits WHERE project_id=?1 ORDER BY id DESC LIMIT 1",
                params![project_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(row.and_then(|(at, d)| serde_json::from_str(&d).ok().map(|r| (at, r))))
    }

    /// Per engine and day: average best position (not found = NOT_FOUND) over all keywords.
    pub fn project_trend(&self, project: &Project, subdomains: bool) -> Result<Vec<(String, String, f64)>> {
        let mut acc: std::collections::BTreeMap<(String, String), (f64, usize)> = Default::default();
        for (kid, _) in self.keywords(project.id)? {
            for engine in ENGINES {
                let mut per_day: std::collections::BTreeMap<String, i64> = Default::default();
                for h in self.history(project, kid, engine, subdomains)? {
                    per_day.insert(h.scanned_at[..10].to_string(), h.best.unwrap_or(NOT_FOUND));
                }
                for (day, best) in per_day {
                    let e = acc.entry((engine.to_string(), day)).or_default();
                    e.0 += best as f64;
                    e.1 += 1;
                }
            }
        }
        Ok(acc.into_iter().map(|((e, d), (sum, n))| (e, d, sum / n as f64)).collect())
    }

    pub fn keyword_text(&self, keyword_id: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT keyword FROM keywords WHERE id=?1", params![keyword_id], |r| r.get(0))
            .optional()?)
    }

    /// Inserts new prospects, refreshing data of existing ones (status and note are kept).
    /// Returns how many were new.
    pub fn save_prospects(&self, project_id: i64, topic: &str, list: &[crate::tools::prospects::Prospect]) -> Result<usize> {
        let mut added = 0;
        for p in list {
            let data = serde_json::to_string(p)?;
            let n = self.conn.execute(
                "INSERT OR IGNORE INTO prospects(project_id, domain, topic, data) VALUES (?1,?2,?3,?4)",
                params![project_id, p.domain, topic, data],
            )?;
            if n == 0 {
                self.conn.execute(
                    "UPDATE prospects SET data=?3 WHERE project_id=?1 AND domain=?2",
                    params![project_id, p.domain, data],
                )?;
            }
            added += n;
        }
        Ok(added)
    }

    pub fn prospects(&self, project_id: i64) -> Result<Vec<serde_json::Value>> {
        let mut st = self.conn.prepare(
            "SELECT id, topic, data, status, note, found_at FROM prospects WHERE project_id=?1 ORDER BY id DESC",
        )?;
        let rows = st.query_map(params![project_id], |r| {
            let data: String = r.get(2)?;
            let mut v: serde_json::Value = serde_json::from_str(&data).unwrap_or_default();
            v["id"] = r.get::<_, i64>(0)?.into();
            v["topic"] = r.get::<_, String>(1)?.into();
            v["status"] = r.get::<_, String>(3)?.into();
            v["note"] = r.get::<_, String>(4)?.into();
            v["found_at"] = r.get::<_, String>(5)?.into();
            Ok(v)
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn update_prospect(&self, id: i64, status: &str, note: &str) -> Result<()> {
        self.conn.execute("UPDATE prospects SET status=?2, note=?3 WHERE id=?1", params![id, status, note])?;
        Ok(())
    }

    pub fn delete_prospect(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM prospects WHERE id=?1", params![id])?;
        Ok(())
    }

    /// Of (url, lastmod) pairs, those never submitted or whose lastmod changed.
    pub fn indexnow_pending(&self, project_id: i64, urls: &[(String, String)]) -> Result<Vec<(String, String)>> {
        let mut out = vec![];
        for (u, m) in urls {
            let prev: Option<String> = self
                .conn
                .query_row("SELECT lastmod FROM indexnow_log WHERE project_id=?1 AND url=?2", params![project_id, u], |r| r.get(0))
                .optional()?;
            if prev.as_deref() != Some(m.as_str()) {
                out.push((u.clone(), m.clone()));
            }
        }
        Ok(out)
    }

    pub fn indexnow_mark(&self, project_id: i64, urls: &[(String, String)]) -> Result<()> {
        for (u, m) in urls {
            self.conn.execute(
                "INSERT INTO indexnow_log(project_id, url, lastmod) VALUES (?1,?2,?3)
                 ON CONFLICT(project_id, url) DO UPDATE SET lastmod=excluded.lastmod, submitted_at=datetime('now')",
                params![project_id, u, m],
            )?;
        }
        Ok(())
    }

    /// Results of the latest successful scan of `keyword` in the project,
    /// preferring Google, then Bing, then Yandex. Returns (engine, results).
    pub fn latest_serp(&self, project_id: i64, keyword: &str) -> Result<Option<(String, Vec<ResultRow>)>> {
        for engine in ["google", "bing", "yandex"] {
            let sid: Option<i64> = self
                .conn
                .query_row(
                    "SELECT s.id FROM scans s JOIN keywords k ON k.id=s.keyword_id
                     WHERE k.project_id=?1 AND lower(k.keyword)=lower(?2) AND s.engine=?3 AND s.status='ok'
                     ORDER BY (s.city = '') DESC, s.id DESC LIMIT 1",
                    params![project_id, keyword.trim(), engine],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(sid) = sid {
                return Ok(Some((engine.to_string(), self.scan_results(sid)?)));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_with_change() {
        let db = Db::open(Path::new(":memory:")).unwrap();
        let p = db
            .save_project(Project {
                id: 0,
                name: "t".into(),
                domain: "https://www.asdsad.com".into(),
                competitors: vec!["rakip.com".into()],
                country: "TR".into(),
                language: "tr".into(),
                city: String::new(),
                google_location: String::new(),
                yandex_region: None,
                engines: vec!["google".into()],
                gsc_site: String::new(),
                extra_cities: vec![],
                scan_city: String::new(),
            })
            .unwrap();
        assert_eq!(p.domain, "asdsad.com");
        assert_eq!(db.add_keywords(p.id, "a\n\nb\na").unwrap(), 2);
        let kid = db.keywords(p.id).unwrap()[0].0;
        let r = |pos, u: &str| NewResult { position: pos, page: (pos - 1) / 10 + 1, url: u.into(), title: String::new() };
        db.save_scan(kid, "google", "browser", Ok(&[r(8, "https://asdsad.com/")])).unwrap();
        db.save_scan(
            kid,
            "google",
            "browser",
            Ok(&[r(1, "https://rakip.com/"), r(3, "https://www.asdsad.com/x"), r(17, "https://blog.asdsad.com/y")]),
        )
        .unwrap();
        let ov = db.overview(&p, true).unwrap();
        let cell = &ov[0].engines[0].1;
        assert_eq!(cell.matches.iter().map(|m| m.position).collect::<Vec<_>>(), vec![3, 17]);
        assert_eq!(cell.previous_best, Some(8));
        assert_eq!(cell.competitors[0].1, Some(1));
        assert_eq!(db.history(&p, kid, "google", true).unwrap().len(), 2);
    }

    #[test]
    fn cities_are_separate() {
        let db = Db::open(Path::new(":memory:")).unwrap();
        let mut p = db
            .save_project(Project {
                id: 0, name: "t".into(), domain: "a.com".into(), competitors: vec![], country: "TR".into(),
                language: "tr".into(), city: "İstanbul".into(), google_location: "Istanbul,Istanbul,Turkey".into(),
                yandex_region: Some(213), engines: vec!["google".into()], gsc_site: String::new(),
                extra_cities: vec![CityLoc { label: "Ankara".into(), google_location: "Ankara,Ankara,Turkey".into(), yandex_region: Some(11503) }],
                scan_city: String::new(),
            })
            .unwrap();
        p = db.project(p.id).unwrap();
        assert_eq!(p.city_keys(), vec![("".to_string(), "İstanbul".to_string()), ("Ankara".to_string(), "Ankara".to_string())]);
        let ank = p.for_city("Ankara");
        assert_eq!((ank.city.as_str(), ank.google_location.as_str(), ank.yandex_region), ("Ankara", "Ankara,Ankara,Turkey", Some(11503)));
        db.add_keywords(p.id, "k").unwrap();
        let kid = db.keywords(p.id).unwrap()[0].0;
        let r = |pos| [NewResult { position: pos, page: 1, url: "https://a.com/".into(), title: String::new() }];
        db.save_scan_city(kid, "google", "", "b", Ok(&r(4))).unwrap();
        db.save_scan_city(kid, "google", "Ankara", "b", Ok(&r(9))).unwrap();
        let best = |pp: &Project| db.overview(pp, true).unwrap()[0].engines[0].1.matches[0].position;
        assert_eq!(best(&p.for_city("")), 4);
        assert_eq!(best(&ank), 9);
        assert_eq!(db.history(&ank, kid, "google", true).unwrap().len(), 1);
    }
}
