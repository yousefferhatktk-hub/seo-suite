//! Excel and PDF reports.

use std::path::Path;

use anyhow::Result;
use printpdf::{Color, IndirectFontRef, Line, Mm, PdfDocument, PdfLayerReference, Point, Rgb};
use rust_xlsxwriter::{Format, Workbook};

use crate::db::{KeywordRow, Project};
use crate::tools::audit::AuditReport;

const FONT: &[u8] = include_bytes!("../fonts/DejaVuSans.ttf");
const FONT_BOLD: &[u8] = include_bytes!("../fonts/DejaVuSans-Bold.ttf");

fn engine_name(e: &str) -> &'static str {
    match e {
        "google" => "Google",
        "bing" => "Bing",
        _ => "Yandex",
    }
}

fn best(row: &KeywordRow, engine: &str) -> (Option<i64>, Option<i64>, bool, Option<String>, String) {
    let cell = &row.engines.iter().find(|(e, _)| e == engine).unwrap().1;
    let b = cell.matches.first().map(|m| m.position);
    let page = cell.matches.first().map(|m| m.page);
    let url = cell.matches.first().map(|m| m.url.clone());
    let status = cell.status.clone().unwrap_or_default();
    // 1000 = newly entered top 100, -1000 = dropped out of top 100.
    let change = match (cell.had_previous, cell.previous_best, b) {
        (false, ..) => None,
        (true, None, Some(_)) => Some(1000),
        (true, Some(_), None) => Some(-1000),
        (true, prev, cur) => Some(prev.unwrap_or(crate::db::NOT_FOUND) - cur.unwrap_or(crate::db::NOT_FOUND)),
    };
    let _ = page;
    (b, change, cell.scan_id.is_some() && status == "ok", url, cell.matches.iter().map(|m| format!("#{}", m.position)).collect::<Vec<_>>().join(", "))
}

// ---------------- Excel ----------------

pub fn rankings_xlsx(path: &Path, p: &Project, rows: &[KeywordRow], trend: &[(String, String, f64)], nf: &str) -> Result<()> {
    let mut wb = Workbook::new();
    let bold = Format::new().set_bold().set_background_color(0xDBEAFE);
    let ws = wb.add_worksheet().set_name("Siralamalar")?;
    let mut col = 0u16;
    ws.write_with_format(0, col, "Anahtar kelime", &bold)?;
    col += 1;
    for e in &p.engines {
        for h in ["sıra", "değişim", "tüm sıralar", "URL"] {
            ws.write_with_format(0, col, format!("{} {h}", engine_name(e)), &bold)?;
            col += 1;
        }
        for c in &p.competitors {
            ws.write_with_format(0, col, format!("{} {c}", engine_name(e)), &bold)?;
            col += 1;
        }
    }
    for (i, r) in rows.iter().enumerate() {
        let row = i as u32 + 1;
        ws.write(row, 0, &r.keyword)?;
        let mut col = 1u16;
        for e in &p.engines {
            let (b, change, scanned, url, all) = best(r, e);
            match (scanned, b) {
                (true, Some(v)) => ws.write(row, col, v as f64)?,
                (true, None) => ws.write(row, col, nf)?,
                _ => ws.write(row, col, "")?,
            };
            match change {
                Some(1000) => {
                    ws.write(row, col + 1, "yeni")?;
                }
                Some(-1000) => {
                    ws.write(row, col + 1, "çıktı")?;
                }
                Some(c) => {
                    ws.write(row, col + 1, c as f64)?;
                }
                None => {}
            }
            ws.write(row, col + 2, all)?;
            ws.write(row, col + 3, url.unwrap_or_default())?;
            col += 4;
            let cell = &r.engines.iter().find(|(x, _)| x == e).unwrap().1;
            for c in &p.competitors {
                let v = cell.competitors.iter().find(|(d, _)| d == c).and_then(|x| x.1);
                match v {
                    Some(v) => ws.write(row, col, v as f64)?,
                    None if scanned => ws.write(row, col, nf)?,
                    None => ws.write(row, col, "")?,
                };
                col += 1;
            }
        }
    }
    ws.set_column_width(0, 36)?;
    ws.set_freeze_panes(1, 1)?;

    let ws2 = wb.add_worksheet().set_name("Ortalama")?;
    for (c, h) in ["Motor", "Tarih", "Ortalama sıra (bulunamadı = 201)"].iter().enumerate() {
        ws2.write_with_format(0, c as u16, *h, &bold)?;
    }
    for (i, (e, d, avg)) in trend.iter().enumerate() {
        ws2.write(i as u32 + 1, 0, engine_name(e))?;
        ws2.write(i as u32 + 1, 1, d)?;
        ws2.write(i as u32 + 1, 2, (avg * 10.0).round() / 10.0)?;
    }
    ws2.set_column_width(2, 26)?;
    wb.save(path)?;
    Ok(())
}

pub fn audit_xlsx(path: &Path, report: &AuditReport) -> Result<()> {
    let mut wb = Workbook::new();
    let bold = Format::new().set_bold().set_background_color(0xDBEAFE);
    let ws = wb.add_worksheet().set_name("Sorunlar")?;
    for (c, h) in ["Önem", "Sorun", "URL", "Detay"].iter().enumerate() {
        ws.write_with_format(0, c as u16, *h, &bold)?;
    }
    for (i, is) in report.issues.iter().enumerate() {
        let r = i as u32 + 1;
        ws.write(r, 0, &is.severity)?;
        ws.write(r, 1, &is.code)?;
        ws.write(r, 2, &is.url)?;
        ws.write(r, 3, &is.detail)?;
    }
    ws.set_column_width(2, 60)?;
    ws.set_column_width(3, 60)?;
    let ws2 = wb.add_worksheet().set_name("Sayfalar")?;
    let heads = ["URL", "HTTP", "ms", "Başlık", "Açıklama", "H1", "Kelime", "İç link", "Dış link", "Alt'sız görsel", "Derinlik", "noindex", "Canonical"];
    for (c, h) in heads.iter().enumerate() {
        ws2.write_with_format(0, c as u16, *h, &bold)?;
    }
    for (i, p) in report.pages.iter().enumerate() {
        let r = i as u32 + 1;
        ws2.write(r, 0, &p.url)?;
        ws2.write(r, 1, p.status as f64)?;
        ws2.write(r, 2, p.ms as f64)?;
        ws2.write(r, 3, &p.title)?;
        ws2.write(r, 4, &p.description)?;
        ws2.write(r, 5, p.h1.join(" | "))?;
        ws2.write(r, 6, p.words as f64)?;
        ws2.write(r, 7, p.internal_links as f64)?;
        ws2.write(r, 8, p.external_links as f64)?;
        ws2.write(r, 9, p.images_without_alt as f64)?;
        ws2.write(r, 10, p.depth as f64)?;
        ws2.write(r, 11, if p.noindex { "evet" } else { "" })?;
        ws2.write(r, 12, p.canonical.clone().unwrap_or_default())?;
    }
    ws2.set_column_width(0, 60)?;
    ws2.set_column_width(3, 40)?;
    wb.save(path)?;
    Ok(())
}

// ---------------- PDF ----------------

struct Pdf {
    doc: printpdf::PdfDocumentReference,
    layer: PdfLayerReference,
    font: IndirectFontRef,
    bold: IndirectFontRef,
    y: f32,
}

const W: f32 = 210.0;
const H: f32 = 297.0;
const M: f32 = 16.0;

fn dark() -> Color {
    rgb(15, 23, 42)
}

fn muted() -> Color {
    rgb(100, 116, 139)
}

fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Rgb(Rgb::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, None))
}

impl Pdf {
    fn new(title: &str) -> Result<Self> {
        let (doc, page, layer) = PdfDocument::new(title, Mm(W), Mm(H), "1");
        let font = doc.add_external_font(FONT)?;
        let bold = doc.add_external_font(FONT_BOLD)?;
        let layer = doc.get_page(page).get_layer(layer);
        Ok(Self { doc, layer, font, bold, y: H - M })
    }

    fn page_break(&mut self, need: f32) {
        if self.y - need < M {
            let (p, l) = self.doc.add_page(Mm(W), Mm(H), "1");
            self.layer = self.doc.get_page(p).get_layer(l);
            self.y = H - M;
        }
    }

    fn text(&self, s: &str, size: f32, x: f32, y: f32, bold: bool, color: Color) {
        self.layer.set_fill_color(color);
        let f = if bold { &self.bold } else { &self.font };
        self.layer.use_text(s, size, Mm(x), Mm(y), f);
    }

    fn line(&self, pts: &[(f32, f32)], color: Color, width: f32) {
        self.layer.set_outline_color(color);
        self.layer.set_outline_thickness(width);
        self.layer.add_line(Line {
            points: pts.iter().map(|(x, y)| (Point::new(Mm(*x), Mm(*y)), false)).collect(),
            is_closed: false,
        });
    }

    fn heading(&mut self, s: &str) {
        self.page_break(16.0);
        self.y -= 8.0;
        self.text(s, 13.0, M, self.y, true, rgb(15, 23, 42));
        self.y -= 3.0;
        self.line(&[(M, self.y), (W - M, self.y)], rgb(203, 213, 225), 0.6);
        self.y -= 5.0;
    }

    fn save(self, path: &Path) -> Result<()> {
        let f = std::fs::File::create(path)?;
        self.doc.save(&mut std::io::BufWriter::new(f))?;
        Ok(())
    }
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n - 1).collect::<String>()) }
}

pub fn rankings_pdf(path: &Path, p: &Project, rows: &[KeywordRow], trend: &[(String, String, f64)], nf: &str) -> Result<()> {
    let mut pdf = Pdf::new(&format!("SEO Suite - {}", p.name))?;
    pdf.text("Sıralama Raporu", 20.0, M, pdf.y - 4.0, true, rgb(29, 78, 216));
    pdf.y -= 12.0;
    let loc = if p.city.is_empty() { p.country.clone() } else { format!("{} / {}", p.country, p.city) };
    pdf.text(&format!("{}  ·  {}  ·  {}", p.domain, loc, chrono::Local::now().format("%d.%m.%Y %H:%M")), 10.0, M, pdf.y, false, muted());
    pdf.y -= 4.0;

    // Summary per engine.
    pdf.heading("Özet");
    let col_w = (W - 2.0 * M) / p.engines.len().max(1) as f32;
    for (i, e) in p.engines.iter().enumerate() {
        let x = M + i as f32 * col_w;
        let (mut top3, mut top10, mut top100, mut none, mut up, mut down) = (0, 0, 0, 0, 0, 0);
        for r in rows {
            let (b, ch, scanned, ..) = best(r, e);
            if !scanned {
                continue;
            }
            match b {
                Some(v) if v <= 3 => top3 += 1,
                Some(v) if v <= 10 => top10 += 1,
                Some(_) => top100 += 1,
                None => none += 1,
            }
            match ch {
                Some(c) if c > 0 => up += 1,
                Some(c) if c < 0 => down += 1,
                _ => {}
            }
        }
        pdf.text(engine_name(e), 12.0, x, pdf.y, true, dark());
        let lines = [
            format!("İlk 3: {top3}"),
            format!("4-10: {top10}"),
            format!("11-100: {top100}"),
            format!("{nf}: {none}"),
            format!("Yükselen: {up}   Düşen: {down}"),
        ];
        for (j, l) in lines.iter().enumerate() {
            pdf.text(l, 9.5, x, pdf.y - 6.0 - j as f32 * 5.0, false, dark());
        }
    }
    pdf.y -= 34.0;

    // Trend chart: average position per engine over time.
    let days: Vec<String> = {
        let mut d: Vec<String> = trend.iter().map(|t| t.1.clone()).collect();
        d.sort();
        d.dedup();
        d
    };
    if days.len() >= 2 {
        pdf.heading("Ortalama sıra (zamanla)");
        pdf.page_break(62.0);
        let (x0, x1, y_top, y_bot) = (M + 10.0, W - M, pdf.y - 2.0, pdf.y - 52.0);
        let max_v = trend.iter().map(|t| t.2).fold(10.0_f64, f64::max).min(crate::db::NOT_FOUND as f64) as f32;
        let yv = |v: f32| y_top - (v - 1.0) / (max_v - 1.0) * (y_top - y_bot);
        for v in [1.0, (max_v / 2.0).round(), max_v] {
            pdf.line(&[(x0, yv(v)), (x1, yv(v))], rgb(226, 232, 240), 0.4);
            pdf.text(&if v as i64 >= crate::db::NOT_FOUND { nf.to_string() } else { format!("{}", v as i32) }, 7.5, M, yv(v) - 1.0, false, muted());
        }
        let xd = |i: usize| x0 + i as f32 * (x1 - x0) / (days.len() - 1) as f32;
        let colors = [("google", rgb(29, 78, 216)), ("bing", rgb(22, 163, 74)), ("yandex", rgb(220, 38, 38))];
        let mut lx = x0;
        for (e, c) in colors.iter() {
            let pts: Vec<(f32, f32)> = days
                .iter()
                .enumerate()
                .filter_map(|(i, d)| trend.iter().find(|t| t.0 == *e && &t.1 == d).map(|t| (xd(i), yv(t.2 as f32))))
                .collect();
            if pts.len() >= 2 {
                pdf.line(&pts, c.clone(), 1.4);
                pdf.line(&[(lx, y_bot - 7.0), (lx + 6.0, y_bot - 7.0)], c.clone(), 1.4);
                pdf.text(engine_name(e), 8.0, lx + 8.0, y_bot - 8.0, false, dark());
                lx += 30.0;
            }
        }
        pdf.text(&days[0], 7.5, x0, y_bot - 3.5, false, muted());
        pdf.text(days.last().unwrap(), 7.5, x1 - 16.0, y_bot - 3.5, false, muted());
        pdf.y = y_bot - 12.0;
    }

    // Keyword table.
    pdf.heading("Anahtar kelimeler");
    let kw_w = 70.0;
    let ecol = (W - 2.0 * M - kw_w) / p.engines.len().max(1) as f32;
    let header = |pdf: &mut Pdf| {
        pdf.text("Anahtar kelime", 9.0, M, pdf.y, true, muted());
        for (i, e) in p.engines.iter().enumerate() {
            pdf.text(engine_name(e), 9.0, M + kw_w + i as f32 * ecol, pdf.y, true, muted());
        }
        pdf.y -= 6.0;
    };
    header(&mut pdf);
    for r in rows {
        if pdf.y - 6.0 < M {
            pdf.page_break(100.0);
            header(&mut pdf);
        }
        pdf.text(&clip(&r.keyword, 40), 9.0, M, pdf.y, false, dark());
        for (i, e) in p.engines.iter().enumerate() {
            let (b, ch, scanned, ..) = best(r, e);
            let x = M + kw_w + i as f32 * ecol;
            let s = match (scanned, b) {
                (false, _) => "—".to_string(),
                (true, None) => nf.to_string(),
                (true, Some(v)) => format!("#{v}"),
            };
            let color = match b {
                Some(v) if v <= 3 => rgb(22, 163, 74),
                Some(v) if v <= 10 => rgb(29, 78, 216),
                _ => dark().clone(),
            };
            pdf.text(&s, 9.0, x, pdf.y, b.is_some(), color);
            if let Some(c) = ch.filter(|c| *c != 0) {
                let (sym, col) = if c > 0 { ("▲", rgb(22, 163, 74)) } else { ("▼", rgb(220, 38, 38)) };
                let n = if c.abs() == 1000 { if c > 0 { " yeni".into() } else { " çıktı".into() } } else { c.abs().to_string() };
                pdf.text(&format!("{sym}{n}"), 8.0, x + 13.0, pdf.y, false, col);
            }
        }
        pdf.y -= 5.2;
    }
    pdf.save(path)
}

pub fn audit_pdf(path: &Path, domain: &str, report: &AuditReport, labels: &dyn Fn(&str) -> String) -> Result<()> {
    let mut pdf = Pdf::new(&format!("SEO Suite - {domain}"))?;
    pdf.text("Site Denetimi", 20.0, M, pdf.y - 4.0, true, rgb(29, 78, 216));
    pdf.y -= 12.0;
    pdf.text(&format!("{}  ·  {}", report.start_url, chrono::Local::now().format("%d.%m.%Y %H:%M")), 10.0, M, pdf.y, false, muted());
    pdf.y -= 12.0;
    let errors = report.issues.iter().filter(|i| i.severity == "error").count();
    let warnings = report.issues.iter().filter(|i| i.severity == "warning").count();
    let notices = report.issues.len() - errors - warnings;
    pdf.text(&format!("Sağlık puanı: {}/100", report.score), 16.0, M, pdf.y, true, dark());
    pdf.y -= 8.0;
    pdf.text(
        &format!("Taranan sayfa: {}   Hata: {errors}   Uyarı: {warnings}   Bilgi: {notices}", report.pages.len()),
        10.0,
        M,
        pdf.y,
        false,
        dark(),
    );
    pdf.y -= 4.0;
    // Issue counts by type.
    let mut by: std::collections::BTreeMap<(u8, String), usize> = Default::default();
    for i in &report.issues {
        let sev = match i.severity.as_str() { "error" => 0, "warning" => 1, _ => 2 };
        *by.entry((sev, i.code.clone())).or_default() += 1;
    }
    pdf.heading("Sorun türleri");
    for ((sev, code), n) in &by {
        pdf.page_break(6.0);
        let c = match sev { 0 => rgb(220, 38, 38), 1 => rgb(217, 119, 6), _ => muted().clone() };
        pdf.text("●", 9.0, M, pdf.y, false, c);
        pdf.text(&format!("{}  ({n})", labels(code)), 9.5, M + 5.0, pdf.y, false, dark());
        pdf.y -= 5.5;
    }
    pdf.heading("Ayrıntılar");
    for i in report.issues.iter().take(400) {
        pdf.page_break(11.0);
        let c = match i.severity.as_str() { "error" => rgb(220, 38, 38), "warning" => rgb(217, 119, 6), _ => muted().clone() };
        pdf.text(&labels(&i.code), 9.0, M, pdf.y, true, c);
        pdf.text(&clip(&i.url, 95), 8.0, M + 55.0, pdf.y, false, dark());
        pdf.y -= 4.2;
        if !i.detail.is_empty() {
            pdf.text(&clip(&i.detail, 120), 7.5, M + 55.0, pdf.y, false, muted());
            pdf.y -= 4.2;
        }
        pdf.y -= 1.0;
    }
    pdf.save(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Db, NewResult, ENGINES};

    #[test]
    fn writes_reports() {
        let db = Db::open(Path::new(":memory:")).unwrap();
        let p = db
            .save_project(Project {
                id: 0, name: "Test".into(), domain: "a.com".into(), competitors: vec!["b.com".into()],
                country: "TR".into(), language: "tr".into(), city: "İstanbul".into(), google_location: String::new(),
                yandex_region: None, engines: ENGINES.iter().map(|s| s.to_string()).collect(), gsc_site: String::new(), extra_cities: vec![], scan_city: String::new(),
            })
            .unwrap();
        db.add_keywords(p.id, "araç kiralama\nşişli oto").unwrap();
        for (kid, _) in db.keywords(p.id).unwrap() {
            for pos in [9, 4] {
                db.save_scan(kid, "google", "browser", Ok(&[NewResult { position: pos, page: 1, url: "https://a.com/".into(), title: String::new() }])).unwrap();
            }
        }
        let rows = db.overview(&p, true).unwrap();
        let trend = db.project_trend(&p, true).unwrap();
        let dir = std::env::temp_dir();
        rankings_xlsx(&dir.join("t.xlsx"), &p, &rows, &trend, "200+").unwrap();
        rankings_pdf(&dir.join("t.pdf"), &p, &rows, &trend, "200+").unwrap();
        let rep = AuditReport { start_url: "https://a.com/".into(), score: 80, ..Default::default() };
        audit_xlsx(&dir.join("a.xlsx"), &rep).unwrap();
        audit_pdf(&dir.join("a.pdf"), "a.com", &rep, &|c| c.to_string()).unwrap();
        assert!(std::fs::metadata(dir.join("t.pdf")).unwrap().len() > 1000);
    }
}

#[cfg(test)]
mod manual {
    #[test]
    #[ignore]
    fn from_local_db() {
        let path = std::path::PathBuf::from(std::env::var("SEO_DB").unwrap());
        let db = crate::db::Db::open(&path).unwrap();
        let p = db.projects().unwrap().remove(0);
        let rows = db.overview(&p, true).unwrap();
        let trend = db.project_trend(&p, true).unwrap();
        super::rankings_pdf(std::path::Path::new("/tmp/real.pdf"), &p, &rows, &trend, "200+").unwrap();
    }
}
