/* SEO Suite frontend (vanilla JS, Tauri v2 global API). */
const T = window.__TAURI__;
const invoke = T.core.invoke;
const $ = (s) => document.querySelector(s);
const IS_MOBILE = /Android/i.test(navigator.userAgent);
const ENGINES = ["google", "bing", "yandex"];
const ENGINE_NAMES = { google: "Google", bing: "Bing", yandex: "Yandex" };

const state = {
  lang: "tr",
  settings: null,
  locations: { countries: [], cities: [] },
  projects: [],
  current: null,
  city: "",
  rows: [],
  selected: new Set(),
  scanning: false,
};

const NOT_FOUND = 201;
const nfLabel = () => `${state.settings && state.settings.max_results > 100 ? 200 : 100}+`;

// ---------- i18n ----------
function t(key, vars) {
  if (key === "notFound") return nfLabel();
  let s = (I18N[state.lang] && I18N[state.lang][key]) || I18N.tr[key] || key;
  if (vars) for (const k in vars) s = s.replace("{" + k + "}", vars[k]);
  return s;
}
function applyI18n() {
  document.documentElement.lang = state.lang;
  document.querySelectorAll("[data-i18n]").forEach((el) => (el.textContent = t(el.dataset.i18n)));
  document.querySelectorAll("[data-i18n-ph]").forEach((el) => (el.placeholder = t(el.dataset.i18nPh)));
  document.querySelectorAll("[data-i18n-title]").forEach((el) => (el.title = t(el.dataset.i18nTitle)));
  const act = document.querySelector(".ptabs button.active span");
  if (act && $("#tabTitle")) $("#tabTitle").textContent = act.textContent;
}
function countryName(code) {
  try {
    return new Intl.DisplayNames([state.lang], { type: "region" }).of(code);
  } catch {
    return code;
  }
}
function langName(code) {
  try {
    return new Intl.DisplayNames([state.lang], { type: "language" }).of(code);
  } catch {
    return code;
  }
}
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

function toast(msg, ms = 3500, action) {
  const el = $("#toast");
  el.innerHTML = esc(msg);
  if (action) {
    const b = document.createElement("button");
    b.className = "btn small";
    b.textContent = action.label;
    b.onclick = action.run;
    el.appendChild(b);
  }
  el.hidden = false;
  el._sticky = !ms;
  clearTimeout(el._t);
  if (ms) el._t = setTimeout(() => (el.hidden = true), ms);
}
// After an export: desktop can show the file in its folder, phones only confirm.
function savedToast(path) {
  if (IS_MOBILE) toast(t("saved"));
  else toast(t("exported", { p: path }), 6000, { label: "↗", run: () => T.opener.revealItemInDir(path) });
}
async function call(cmd, args) {
  try {
    return await invoke(cmd, args);
  } catch (e) {
    toast(t("error") + ": " + e, 6000);
    throw e;
  }
}

// ---------- projects ----------
async function loadProjects(selectId) {
  state.projects = await call("list_projects");
  const ul = $("#projectList");
  ul.innerHTML = "";
  for (const p of state.projects) {
    const li = document.createElement("li");
    li.innerHTML = `<strong>${esc(p.name)}</strong><small>${esc(p.domain)}</small>`;
    li.className = state.current && state.current.id === p.id ? "active" : "";
    li.onclick = () => openProject(p.id);
    ul.appendChild(li);
  }
  const id = selectId ?? (state.current && state.current.id) ?? (state.projects[0] && state.projects[0].id);
  if (id && state.projects.some((p) => p.id === id)) await openProject(id);
  else showEmpty();
}

function showEmpty() {
  state.current = null;
  $("#empty").hidden = false;
  $("#projectView").hidden = true;
}

async function openProject(id) {
  state.current = state.projects.find((p) => p.id === id);
  state.selected.clear();
  document.querySelectorAll("#projectList li").forEach((li, i) => li.classList.toggle("active", state.projects[i].id === id));
  $("#empty").hidden = true;
  $("#projectView").hidden = false;
  const p = state.current;
  $("#projName").textContent = p.name;
  const loc = [countryName(p.country), cityList(p).filter((c) => c.key || p.city).map((c) => c.label).join(", ")].filter(Boolean).join(" / ");
  fillCitySel();
  $("#projMeta").textContent = `${p.domain} · ${loc} · ${langName(p.language)} · ${p.engines.map((e) => ENGINE_NAMES[e]).join(", ")}`;
  await refreshTable();
  if (!state.current || state.current.id !== id) return; // another project was opened meanwhile
  if (window.onProjectOpened) window.onProjectOpened(p);
}

// Locations of a project: [{key, label}], main first ("" key).
function cityList(p) {
  const main = p.city || countryName(p.country);
  const extra = (p.extra_cities || []).filter((c) => c.label && c.label !== p.city).map((c) => ({ key: c.label, label: c.label }));
  return [{ key: "", label: main }, ...extra];
}
function fillCitySel() {
  const p = state.current;
  const list = cityList(p);
  const sel = $("#citySel");
  sel.hidden = list.length < 2;
  if (!list.some((c) => c.key === state.city) && state.city !== "__compare") state.city = "";
  if (list.length < 2) state.city = "";
  sel.innerHTML = list.map((c) => `<option value="${esc(c.key)}">📍 ${esc(c.label)}</option>`).join("") + `<option value="__compare">⇄ ${t("compareCities")}</option>`;
  sel.value = state.city;
}
async function refreshTable() {
  if (!state.current) return;
  const compare = state.city === "__compare";
  $("#cmpWrap").hidden = !compare;
  $("#kwTable").closest(".table-wrap").hidden = compare;
  const id = state.current.id, city = state.city;
  const rows = await call("overview", { projectId: id, city: compare ? "" : city });
  if (!state.current || state.current.id !== id || state.city !== city) return;
  state.rows = rows;
  renderTable();
  if (compare) await renderCompare();
}
async function renderCompare() {
  const p = state.current;
  const list = cityList(p);
  const all = await Promise.all(list.map((c) => call("overview", { projectId: p.id, city: c.key })));
  if (!state.current || state.current.id !== p.id) return;
  const short = { google: "G", bing: "B", yandex: "Y" };
  const q = ($("#filter").value || "").trim().toLowerCase();
  $("#cmpTable thead").innerHTML = `<tr><th>${t("keyword")}</th>${list.map((c) => `<th>${esc(c.label)}</th>`).join("")}</tr>`;
  $("#cmpTable tbody").innerHTML = all[0]
    .filter((r) => !q || r.keyword.toLowerCase().includes(q))
    .map((r, i) => {
      const cells = all.map((rows) => {
        const row = rows.find((x) => x.id === r.id);
        if (!row) return "<td>—</td>";
        const parts = row.engines.map(([e, cell]) => {
          if (!cell.scan_id) return `<span class="muted">${short[e]} —</span>`;
          const b = bestOf(cell);
          return b == null ? `<span class="muted">${short[e]} ${nfLabel()}</span>` : `<span class="${b <= 3 ? "pos top3" : b <= 10 ? "pos top10" : ""}">${short[e]} <b>#${b}</b></span>`;
        });
        return `<td class="small">${parts.join("<br>")}</td>`;
      });
      return `<tr><td><b>${esc(r.keyword)}</b></td>${cells.join("")}</tr>`;
    })
    .join("");
}

function bestOf(cell) {
  return cell.matches.length ? cell.matches[0].position : null;
}

function renderCell(cell) {
  if (!cell.scan_id) return `<span class="muted">${t("notScanned")}</span>`;
  if (cell.status !== "ok") return `<span class="err" title="${esc(cell.error)}">⚠</span>`;
  const best = bestOf(cell);
  let html;
  if (best == null) html = `<span class="pos none">${t("notFound")}</span>`;
  else {
    const m = cell.matches[0];
    html = `<span class="pos ${best <= 3 ? "top3" : best <= 10 ? "top10" : ""}">#${best}</span><small class="muted"> ${t("pageShort")}${m.page}</small>`;
    if (cell.matches.length > 1) html += `<small class="multi" title="${cell.matches.map((x) => "#" + x.position).join(", ")}">+${cell.matches.length - 1}</small>`;
  }
  if (cell.had_previous) {
    const prev = cell.previous_best ?? NOT_FOUND;
    const now = best ?? NOT_FOUND;
    const d = prev - now;
    if (d > 0) html += ` <small class="up">▲${prev === NOT_FOUND ? "" : d}</small>`;
    else if (d < 0) html += ` <small class="down">▼${now === NOT_FOUND ? "" : -d}</small>`;
  }
  if (cell.local != null) html += ` <span class="feat map" title="${esc(t("featLocal"))}">📍${cell.local}</span>`;
  if (cell.ad != null) html += ` <span class="feat ad" title="${esc(t("featAd"))}">${t("adShort")}${cell.ad}</span>`;
  return html;
}

// ---------- table filter / sort ----------
const sort = { key: "", dir: 1 };
const cellBest = (c) => (c && c.status === "ok" ? bestOf(c) : null);
function cellChange(c) {
  if (!c || c.status !== "ok" || !c.had_previous) return 0;
  return (c.previous_best ?? NOT_FOUND) - (bestOf(c) ?? NOT_FOUND); // > 0: moved up
}
const cellFailed = (c) => !!c.scan_id && c.status !== "ok";
const QUICK = {
  top10: (c) => cellBest(c) != null && cellBest(c) <= 10,
  near: (c) => cellBest(c) > 10 && cellBest(c) <= 20,
  up: (c) => cellChange(c) > 0,
  down: (c) => cellChange(c) < 0,
  none: (c) => !!c.scan_id && c.status === "ok" && bestOf(c) == null,
  failed: cellFailed,
};
const projectCells = (r) => r.engines.filter(([e]) => state.current.engines.includes(e)).map(([, c]) => c);
const lastScan = (r) => projectCells(r).reduce((m, c) => (c.scanned_at && c.scanned_at > m ? c.scanned_at : m), "");
function visibleRows() {
  const q = $("#filter").value.trim().toLowerCase();
  const quick = QUICK[$("#quickFilter").value];
  const rows = state.rows.filter((r) => (!q || r.keyword.toLowerCase().includes(q)) && (!quick || projectCells(r).some(quick)));
  const { key, dir } = sort;
  if (key === "kw") rows.sort((a, b) => dir * a.keyword.localeCompare(b.keyword, state.lang));
  else if (key === "last") rows.sort((a, b) => dir * lastScan(b).localeCompare(lastScan(a)));
  else if (state.current.engines.includes(key)) {
    const v = new Map(rows.map((r) => [r.id, cellBest(Object.fromEntries(r.engines)[key])]));
    rows.sort((a, b) => {
      const x = v.get(a.id), y = v.get(b.id);
      if (x == null || y == null) return (x == null) - (y == null); // unranked always last
      return dir * (x - y);
    });
  }
  return rows;
}
function failedScans() {
  const ids = [], engines = new Set();
  for (const r of state.rows)
    for (const [e, c] of r.engines)
      if (state.current.engines.includes(e) && cellFailed(c)) {
        if (!ids.includes(r.id)) ids.push(r.id);
        engines.add(e);
      }
  return { ids, engines: [...engines] };
}

function renderTable() {
  const p = state.current;
  const showComp = $("#showComp").checked && p.competitors.length > 0;
  const engines = p.engines;
  const arrow = (k) => (sort.key === k ? (sort.dir > 0 ? " ↑" : " ↓") : "");
  const head = [`<th class="cb"><input type="checkbox" id="selAll"></th>`, `<th class="sortable" data-sort="kw">${t("keyword")}${arrow("kw")}</th>`];
  for (const e of engines) {
    head.push(`<th lang="en" class="sortable" data-sort="${e}">${ENGINE_NAMES[e]}${arrow(e)}</th>`);
    if (showComp) for (const c of p.competitors) head.push(`<th lang="en" class="comp" title="${esc(c)}">${esc(c)}<br><small>${ENGINE_NAMES[e]}</small></th>`);
  }
  head.push(`<th class="sortable" data-sort="last">${t("lastScan")}${arrow("last")}</th>`);
  $("#kwTable thead").innerHTML = `<tr>${head.join("")}</tr>`;

  document.querySelectorAll("#kwTable th.sortable").forEach((th) => (th.onclick = () => {
    if (sort.key !== th.dataset.sort) Object.assign(sort, { key: th.dataset.sort, dir: 1 });
    else if (sort.dir > 0) sort.dir = -1;
    else Object.assign(sort, { key: "", dir: 1 });
    renderTable();
  }));
  const failed = failedScans().ids.length;
  $("#retryBtn").hidden = !failed;
  $("#retryBtn").textContent = t("retryFailed", { n: failed });

  const rows = visibleRows();
  const body = rows.map((r) => {
    const cells = Object.fromEntries(r.engines);
    const tds = [`<td class="cb"><input type="checkbox" data-id="${r.id}" ${state.selected.has(r.id) ? "checked" : ""}></td>`, `<td class="kw">${esc(r.keyword)}</td>`];
    let last = null;
    for (const e of engines) {
      const c = cells[e];
      tds.push(`<td class="cell" data-engine="${e}">${renderCell(c)}</td>`);
      if (showComp)
        for (const comp of p.competitors) {
          const v = (c.competitors.find((x) => x[0] === comp) || [])[1];
          tds.push(`<td class="comp">${c.status === "ok" ? (v ? "#" + v : t("notFound")) : t("notScanned")}</td>`);
        }
      if (c.scanned_at && (!last || c.scanned_at > last)) last = c.scanned_at;
    }
    tds.push(`<td class="muted">${last ? fmtDate(last) : t("notScanned")}</td>`);
    return `<tr data-id="${r.id}">${tds.join("")}</tr>`;
  });
  $("#kwTable tbody").innerHTML = body.join("");
  $("#noKeywords").hidden = state.rows.length > 0;

  $("#selAll").onchange = (ev) => {
    rows.forEach((r) => (ev.target.checked ? state.selected.add(r.id) : state.selected.delete(r.id)));
    renderTable();
  };
  document.querySelectorAll("#kwTable tbody input[type=checkbox]").forEach((cb) => {
    cb.onclick = (ev) => ev.stopPropagation();
    cb.onchange = () => (cb.checked ? state.selected.add(+cb.dataset.id) : state.selected.delete(+cb.dataset.id));
  });
  document.querySelectorAll("#kwTable tbody tr").forEach((tr) => {
    tr.onclick = (ev) => {
      const td = ev.target.closest("td.cell");
      openDetail(+tr.dataset.id, td ? td.dataset.engine : null);
    };
  });
}

function fmtDate(s) {
  // SQLite datetime('now') is UTC "YYYY-MM-DD HH:MM:SS".
  // Google sends RFC 3339, which already carries its zone.
  const iso = s.replace(" ", "T");
  const d = new Date(/(Z|[+-]\d\d:?\d\d)$/.test(iso) ? iso : iso + "Z");
  return d.toLocaleString(state.lang, { dateStyle: "short", timeStyle: "short" });
}

// ---------- detail ----------
async function openDetail(keywordId, engine) {
  const row = state.rows.find((r) => r.id === keywordId);
  if (!row) return;
  const p = state.current;
  engine = engine || p.engines[0];
  $("#detailTitle").textContent = row.keyword;
  const tabs = $("#detailTabs");
  tabs.innerHTML = "";
  for (const e of p.engines) {
    const b = document.createElement("button");
    b.className = "tab" + (e === engine ? " active" : "");
    b.textContent = ENGINE_NAMES[e];
    b.onclick = () => openDetail(keywordId, e);
    tabs.appendChild(b);
  }
  const rescan = document.createElement("button");
  rescan.className = "btn small";
  rescan.textContent = t("rescan");
  rescan.onclick = () => {
    $("#detailDlg").close();
    startScan([keywordId]);
  };
  tabs.appendChild(rescan);

  const cell = Object.fromEntries(row.engines)[engine];
  const body = $("#detailBody");
  if (!cell.scan_id) {
    body.innerHTML = `<p class="muted">${t("noScan")}</p>`;
  } else if (cell.status !== "ok") {
    body.innerHTML = `<p class="err">${t("error")}: ${esc(cell.error)}</p>`;
  } else {
    const [results, hist, feats] = await Promise.all([
      call("scan_results", { scanId: cell.scan_id }),
      call("history", { projectId: p.id, keywordId, engine, city: state.city === "__compare" ? "" : state.city }),
      call("scan_features", { scanId: cell.scan_id }),
    ]);
    const own = (d) => d === p.domain || d.endsWith("." + p.domain);
    const featTable = (kind) => {
      const list = feats.filter((f) => f.kind === kind);
      if (!list.length) return "";
      return `<h3>${t(kind === "local" ? "featLocalTitle" : "featAdTitle")}</h3><table class="res"><tbody>${list
        .map((r) => `<tr class="${own(r.domain) ? "mine" : isComp(r.domain) ? "rival" : ""}"><td>#${r.position}</td><td><div>${esc(r.title)}</div><a href="#" data-url="${esc(r.url)}">${esc(r.url)}</a></td></tr>`)
        .join("")}</tbody></table>`;
    };
    const matchSet = new Set(cell.matches.map((m) => m.position));
    const compDomains = p.competitors;
    const isComp = (d) => compDomains.some((c) => d === c || d.endsWith("." + c));
    const resTable = (list) =>
      `<table class="res"><thead><tr><th>${t("position")}</th><th>${t("pageShort")}</th><th>${t("title")} / ${t("url")}</th></tr></thead><tbody>${list
        .map(
          (r) =>
            `<tr class="${matchSet.has(r.position) ? "mine" : isComp(r.domain) ? "rival" : ""}"><td>#${r.position}</td><td>${r.page}</td><td><div>${esc(r.title)}</div><a href="#" data-url="${esc(r.url)}">${esc(r.url)}</a></td></tr>`
        )
        .join("")}</tbody></table>`;
    body.innerHTML = `
      <h3>${t("positions")}</h3>
      ${cell.matches.length ? resTable(cell.matches) : `<p class="muted">${t("noMatch")}</p>`}
      ${featTable("local")}${featTable("ad")}
      <h3>${t("history")}</h3>
      <div class="chart">${chartSvg(hist)}</div>
      <h3>${t("allResults")} <small class="muted">(${results.length}) · ${fmtDate(cell.scanned_at)}</small></h3>
      ${resTable(results)}`;
    body.querySelectorAll("a[data-url]").forEach((a) => (a.onclick = (ev) => {
      ev.preventDefault();
      T.opener.openUrl(a.dataset.url);
    }));
  }
  if (!$("#detailDlg").open) $("#detailDlg").showModal();
}

function chartSvg(points) {
  if (points.length < 2) return `<p class="muted">${t("needTwo")}</p>`;
  const W = 760, H = 200, P = 34;
  const vals = points.map((p) => p.best ?? NOT_FOUND);
  const maxV = Math.min(NOT_FOUND, Math.max(10, ...vals));
  const x = (i) => P + (i * (W - 2 * P)) / (points.length - 1);
  const y = (v) => P + ((v - 1) * (H - 2 * P)) / (maxV - 1);
  const path = vals.map((v, i) => `${i ? "L" : "M"}${x(i).toFixed(1)},${y(v).toFixed(1)}`).join(" ");
  const ticks = [1, Math.round(maxV / 2), maxV].map((v) => `<text x="4" y="${y(v) + 4}" class="tick">${v >= NOT_FOUND ? nfLabel() : v}</text><line x1="${P}" x2="${W - P}" y1="${y(v)}" y2="${y(v)}" class="grid"/>`);
  const dots = vals.map((v, i) => `<circle cx="${x(i)}" cy="${y(v)}" r="4"><title>${fmtDate(points[i].scanned_at)}: ${v >= NOT_FOUND ? nfLabel() : "#" + v}</title></circle>`);
  return `<svg viewBox="0 0 ${W} ${H}" class="line">${ticks.join("")}<path d="${path}"/>${dots.join("")}</svg>`;
}

// ---------- project dialog ----------
function fillCountrySelects(p) {
  const cs = $("#pCountry");
  cs.innerHTML = state.locations.countries.map((c) => `<option value="${c.code}">${esc(countryName(c.code))}</option>`).join("");
  cs.value = p.country;
  const langs = ["tr", "en", "ru", "de", "fr", "es", "it", "nl", "ar", "az", "kk", "uz", "uk"];
  $("#pLang").innerHTML = langs.map((l) => `<option value="${l}">${esc(langName(l))}</option>`).join("");
  $("#pLang").value = p.language;
  fillCities(p);
}
function fillCities(p) {
  const code = $("#pCountry").value;
  const cities = state.locations.cities.filter((c) => c.country === code);
  const sel = $("#pCity");
  sel.innerHTML =
    `<option value="">${t("wholeCountry")}</option>` +
    cities.map((c, i) => `<option value="${i}">${esc(c.label)}</option>`).join("") +
    `<option value="custom">${t("customCity")}</option>`;
  sel._cities = cities;
  const idx = p ? cities.findIndex((c) => c.canonical === p.google_location) : -1;
  if (p && p.google_location && idx < 0) sel.value = "custom";
  else sel.value = idx >= 0 ? String(idx) : "";
  $("#pGoogleLoc").value = p ? p.google_location || "" : "";
  $("#pYandexLr").value = p && p.yandex_region ? p.yandex_region : "";
  $("#customCity").hidden = sel.value !== "custom";
  const extra = new Set(((p && p.extra_cities) || []).map((c) => c.label));
  $("#pExtraCities").innerHTML = cities.length
    ? cities.map((c, i) => `<label class="chk"><input type="checkbox" value="${i}" ${extra.has(c.label) ? "checked" : ""} /> ${esc(c.label)}</label>`).join("")
    : `<span class="muted small">—</span>`;
  $("#pExtraCities")._cities = cities;
}

function openProjectDialog(p) {
  const isNew = !p;
  p = p || { id: 0, name: "", domain: "", competitors: [], country: "TR", language: "tr", city: "", google_location: "", yandex_region: null, engines: [...ENGINES] };
  $("#pName").value = p.name;
  $("#pDomain").value = p.domain;
  $("#pComp").value = p.competitors.join("\n");
  $("#pGscSite").value = p.gsc_site || "";
  fillCountrySelects(p);
  document.querySelectorAll("#projectDlg .engines input").forEach((cb) => (cb.checked = p.engines.includes(cb.value)));
  $("#delProjBtn").hidden = isNew;
  $("#projectDlg")._project = p;
  $("#projectDlg").returnValue = ""; // Esc keeps the old value, which could be "save"
  $("#projectDlg").showModal();
}

async function saveProjectFromDialog() {
  const base = $("#projectDlg")._project;
  const sel = $("#pCity");
  let city = "", gl = "", lr = null;
  if (sel.value === "custom") {
    gl = $("#pGoogleLoc").value.trim();
    lr = $("#pYandexLr").value ? +$("#pYandexLr").value : null;
    city = gl.split(",")[0] || "";
  } else if (sel.value !== "") {
    const c = sel._cities[+sel.value];
    city = c.label;
    gl = c.canonical;
    lr = c.yandex_region;
  }
  const project = {
    ...base,
    name: $("#pName").value.trim() || $("#pDomain").value.trim(),
    domain: $("#pDomain").value.trim(),
    competitors: $("#pComp").value.split("\n").map((s) => s.trim()).filter(Boolean),
    country: $("#pCountry").value,
    language: $("#pLang").value,
    city,
    google_location: gl,
    yandex_region: lr,
    engines: [...document.querySelectorAll("#projectDlg .engines input:checked")].map((c) => c.value),
    gsc_site: $("#pGscSite").value.trim(),
    extra_cities: [...$("#pExtraCities").querySelectorAll("input:checked")]
      .map((cb) => $("#pExtraCities")._cities[+cb.value])
      .filter((c) => c.label !== city)
      .map((c) => ({ label: c.label, google_location: c.canonical, yandex_region: c.yandex_region })),
  };
  if (!project.engines.length) project.engines = ["google"];
  const saved = await call("save_project", { project });
  await loadProjects(saved.id);
}

// ---------- scanning ----------
async function startScan(keywordIds, engines) {
  if (!state.current) return;
  if (!state.rows.length) return toast(t("noKeywords"));
  // Before the call: a scan that ends at once must not leave the button on "stop".
  setScanning(true);
  try {
    await call("start_scan", { projectId: state.current.id, keywordIds: keywordIds || null, engines: engines || null });
  } catch (e) {
    setScanning(await invoke("scan_running"));
    throw e;
  }
}
function setScanning(on) {
  state.scanning = on;
  $("#scanBtn").hidden = on;
  $("#cancelBtn").hidden = !on;
  $("#progress").hidden = !on && $("#progress").hidden;
}
let refreshTimer = null;
function onProgress(p) {
  if ($("#toast")._sticky) $("#toast").hidden = true;
  const pr = $("#progress");
  pr.hidden = false;
  const pct = p.total ? Math.round((p.done * 100) / p.total) : 100;
  $("#progressFill").style.width = pct + "%";
  let text;
  if (p.state === "running") text = `${t("scanning")}: ${p.done}/${p.total} · ${ENGINE_NAMES[p.engine] || ""}${p.city ? " · 📍 " + p.city : ""} · "${p.keyword}"`;
  else text = `${p.state === "cancelled" ? t("cancelled") : t("done")}: ${p.done}/${p.total}`;
  if (p.errors) text += ` · ${p.errors} ${t("errors")}` + (p.lastError ? ` (${p.lastError})` : "");
  $("#progressText").textContent = text;
  if (p.state !== "running") {
    setScanning(false);
    setTimeout(() => (pr.hidden = true), 15000);
  }
  if (state.current && p.projectId === state.current.id) {
    clearTimeout(refreshTimer);
    refreshTimer = setTimeout(refreshTable, 300);
  }
}

// ---------- settings ----------
function openSettings() {
  const s = state.settings;
  $("#sUiLang").value = s.ui_language;
  $("#sMethod").value = s.method;
  $("#sDfsLogin").value = s.dataforseo_login;
  $("#sDfsPass").value = s.dataforseo_password;
  $("#sYKey").value = s.yandex_api_key;
  $("#sYFolder").value = s.yandex_folder_id;
  $("#sProxies").value = s.proxies.join("\n");
  $("#sDelayMin").value = s.delay_min_secs;
  $("#sDelayMax").value = s.delay_max_secs;
  $("#sCaptchaWait").value = s.captcha_wait_minutes;
  $("#sShowBrowser").checked = s.show_browser;
  $("#sStopFound").checked = s.stop_when_found;
  $("#sSubdomains").checked = s.include_subdomains;
  $("#sDepth").value = s.max_results > 100 ? "200" : "100";
  $("#sSchedOn").checked = s.schedule_enabled;
  $("#sSchedTime").value = s.schedule_time;
  $("#sMinChange").value = s.notify_min_change;
  $("#sAuditMax").value = s.audit_max_pages;
  $("#sSchedLinks").checked = s.schedule_link_check;
  $("#sSchedIndexNow").checked = s.schedule_indexnow;
  $("#sGscSa").value = s.gsc_service_account || "";
  $("#sPsiKey").value = s.pagespeed_api_key || "";
  $("#sUpMin").value = s.uptime_minutes ?? 5;
  $("#sMonAlerts").checked = s.monitor_alerts ?? true;
  $("#sAiKey").value = s.anthropic_api_key || "";
  $("#sTray").checked = s.minimize_to_tray;
  $("#sNotifyWin").checked = s.notify_windows;
  $("#sTgToken").value = s.telegram_bot_token;
  $("#sTgChat").value = s.telegram_chat_id;
  $("#sSmtpHost").value = s.smtp_host;
  $("#sSmtpPort").value = s.smtp_port;
  $("#sSmtpTo").value = s.smtp_to;
  $("#sSmtpUser").value = s.smtp_user;
  $("#sSmtpPass").value = s.smtp_password;
  $("#sSmtpFrom").value = s.smtp_from;
  $("#settingsDlg").returnValue = "";
  $("#settingsDlg").showModal();
}
function settingsFromDialog() {
  return {
    ...state.settings,
    ui_language: $("#sUiLang").value,
    method: $("#sMethod").value,
    dataforseo_login: $("#sDfsLogin").value.trim(),
    dataforseo_password: $("#sDfsPass").value.trim(),
    yandex_api_key: $("#sYKey").value.trim(),
    yandex_folder_id: $("#sYFolder").value.trim(),
    proxies: $("#sProxies").value.split("\n").map((x) => x.trim()).filter(Boolean),
    delay_min_secs: Math.max(1, +$("#sDelayMin").value || 4),
    delay_max_secs: Math.max(1, +$("#sDelayMax").value || 9),
    captcha_wait_minutes: Math.max(1, +$("#sCaptchaWait").value || 5),
    show_browser: $("#sShowBrowser").checked,
    stop_when_found: $("#sStopFound").checked,
    include_subdomains: $("#sSubdomains").checked,
    max_results: +$("#sDepth").value,
    schedule_enabled: $("#sSchedOn").checked,
    schedule_time: $("#sSchedTime").value || "09:00",
    notify_min_change: Math.max(1, +$("#sMinChange").value || 3),
    audit_max_pages: Math.max(10, +$("#sAuditMax").value || 300),
    schedule_link_check: $("#sSchedLinks").checked,
    schedule_indexnow: $("#sSchedIndexNow").checked,
    gsc_service_account: $("#sGscSa").value.trim(),
    pagespeed_api_key: $("#sPsiKey").value.trim(),
    uptime_minutes: Math.max(0, Math.min(1440, parseInt($("#sUpMin").value, 10) || 0)),
    monitor_alerts: $("#sMonAlerts").checked,
    anthropic_api_key: $("#sAiKey").value.trim(),
    minimize_to_tray: $("#sTray").checked,
    notify_windows: $("#sNotifyWin").checked,
    telegram_bot_token: $("#sTgToken").value.trim(),
    telegram_chat_id: $("#sTgChat").value.trim(),
    smtp_host: $("#sSmtpHost").value.trim(),
    smtp_port: +$("#sSmtpPort").value || 587,
    smtp_to: $("#sSmtpTo").value.trim(),
    smtp_user: $("#sSmtpUser").value.trim(),
    smtp_password: $("#sSmtpPass").value,
    smtp_from: $("#sSmtpFrom").value.trim(),
  };
}
async function saveSettingsFromDialog() {
  const s = settingsFromDialog();
  await call("save_settings", { settings: s });
  state.settings = s;
  state.lang = s.ui_language;
  applyI18n();
  if (state.current) openProject(state.current.id);
  toast(t("saved"));
}

// ---------- wiring ----------
async function init() {
  state.settings = await call("get_settings");
  state.lang = state.settings.ui_language || "tr";
  state.locations = await call("list_locations");
  applyI18n();

  document.body.classList.toggle("mobile", IS_MOBILE);
  if (IS_MOBILE) $('#sMethod option[value="browser"]').remove();
  document.querySelectorAll(".dlg-cancel").forEach((b) => (b.onclick = () => b.closest("dialog").close("cancel")));
  // Phone layout: the sidebar slides in from the menu button.
  const nav = (open) => document.body.classList.toggle("nav-open", open);
  $("#menuBtn").onclick = () => nav(!document.body.classList.contains("nav-open"));
  $("#navShade").onclick = () => nav(false);
  $("#sidebar").addEventListener("click", (e) => e.target.closest("button, #projectList li") && nav(false));

  $("#newProjectBtn").onclick = () => openProjectDialog(null);
  $("#emptyNewBtn").onclick = () => openProjectDialog(null);
  $("#editProjBtn").onclick = () => openProjectDialog(state.current);
  $("#pCountry").onchange = () => {
    const c = state.locations.countries.find((x) => x.code === $("#pCountry").value);
    if (c) $("#pLang").value = c.default_lang;
    fillCities(null);
  };
  $("#pCity").onchange = () => ($("#customCity").hidden = $("#pCity").value !== "custom");
  $("#citySel").onchange = () => {
    state.city = $("#citySel").value;
    refreshTable();
  };
  $("#projectDlg").addEventListener("close", () => {
    if ($("#projectDlg").returnValue === "save") saveProjectFromDialog();
  });
  $("#delProjBtn").onclick = async () => {
    const p = $("#projectDlg")._project;
    if (!(await T.dialog.confirm(`${p.name}: ${t("confirmDelete")}`, { kind: "warning" }))) return;
    $("#projectDlg").close("cancel");
    await call("delete_project", { id: p.id });
    state.current = null;
    await loadProjects();
  };

  $("#addKwBtn").onclick = () => {
    $("#kwText").value = "";
    $("#kwDlg").returnValue = "";
    $("#kwDlg").showModal();
  };
  $("#kwDlg").addEventListener("close", async () => {
    if ($("#kwDlg").returnValue !== "save") return;
    const n = await call("add_keywords", { projectId: state.current.id, text: $("#kwText").value });
    toast(t("added", { n }));
    await refreshTable();
  });

  $("#scanBtn").onclick = () => startScan(null);
  $("#cancelBtn").onclick = () => invoke("cancel_scan");
  $("#scanSelBtn").onclick = () => (state.selected.size ? startScan([...state.selected]) : toast(t("selectFirst")));
  $("#delSelBtn").onclick = async () => {
    if (!state.selected.size) return toast(t("selectFirst"));
    if (!(await T.dialog.confirm(`${state.selected.size} × ${t("confirmDelete")}`, { kind: "warning" }))) return;
    await call("delete_keywords", { ids: [...state.selected] });
    state.selected.clear();
    await refreshTable();
  };
  $("#filter").oninput = () => {
    renderTable();
    if (state.city === "__compare") renderCompare();
  };
  $("#quickFilter").onchange = renderTable;
  $("#retryBtn").onclick = () => {
    const f = failedScans();
    if (f.ids.length) startScan(f.ids, f.engines);
  };
  $("#showComp").onchange = renderTable;
  $("#detailClose").onclick = () => $("#detailDlg").close();

  $("#settingsBtn").onclick = openSettings;
  $("#testNotifyBtn").onclick = async () => {
    // Save first so the test uses what is on screen.
    const s = settingsFromDialog();
    await call("save_settings", { settings: s });
    state.settings = s;
    const errs = await call("test_notification");
    toast(errs.length ? errs.join(" · ") : t("testOk"), 8000);
  };
  $("#runNowBtn").onclick = async () => {
    await call("run_schedule_now");
    toast(t("runStarted"));
  };
  async function exportRankings(ext) {
    const p = state.current;
    const path = await T.dialog.save({ defaultPath: `${p.domain}-siralama.${ext}`, filters: [{ name: ext.toUpperCase(), extensions: [ext] }] });
    if (!path) return;
    await call("export_rankings", { projectId: p.id, path, city: state.city === "__compare" ? "" : state.city, format: ext });
    savedToast(path);
  }
  // CSV of the rows on screen (current filter and order).
  async function exportCsv() {
    const p = state.current;
    const q = (v) => `"${String(v ?? "").replace(/"/g, '""')}"`;
    const head = [t("keyword"), ...p.engines.flatMap((e) => [ENGINE_NAMES[e], `${ENGINE_NAMES[e]} (${t("csvPrev")})`, `${ENGINE_NAMES[e]} URL`]), t("lastScan")];
    const rows = visibleRows().map((r) => {
      const cells = Object.fromEntries(r.engines);
      return [
        r.keyword,
        ...p.engines.flatMap((e) => {
          const c = cells[e];
          if (!c.scan_id || c.status !== "ok") return ["", "", ""];
          return [bestOf(c) ?? nfLabel(), c.had_previous ? c.previous_best ?? nfLabel() : "", c.matches.length ? c.matches[0].url : ""];
        }),
        lastScan(r),
      ];
    });
    const path = await T.dialog.save({ defaultPath: `${p.domain}-siralama.csv`, filters: [{ name: "CSV", extensions: ["csv"] }] });
    if (!path) return;
    await call("write_text_file", { path, content: "\ufeff" + [head, ...rows].map((r) => r.map(q).join(";")).join("\r\n") });
    savedToast(path);
  }
  $("#exportCsvBtn").onclick = exportCsv;
  $("#exportXlsxBtn").onclick = () => exportRankings("xlsx");
  $("#exportPdfBtn").onclick = () => exportRankings("pdf");
  $("#settingsDlg").addEventListener("close", () => {
    if ($("#settingsDlg").returnValue === "save") saveSettingsFromDialog();
  });

  await T.event.listen("scan-progress", (e) => onProgress(e.payload));
  await T.event.listen("scan-attention", (e) =>
    toast(t("captchaToast", { engine: ENGINE_NAMES[e.payload.engine] || e.payload.engine }), 0, { label: t("openBrowser"), run: () => invoke("show_scanner") })
  );

  if (await invoke("scan_running")) setScanning(true);
  $("#appVer").textContent = "v" + (await invoke("app_version"));
  invoke("check_update")
    .then((u) => {
      if (!u) return;
      $("#updateVer").textContent = "v" + u.version;
      $("#updateBox").hidden = false;
      $("#updateBtn").onclick = async () => {
        $("#updateBtn").disabled = true;
        toast(t(IS_MOBILE ? "updatingMobile" : "updating"), IS_MOBILE ? 8000 : 0);
        try {
          await invoke("install_update", { url: u.url });
          if (IS_MOBILE) $("#updateBtn").disabled = false;
        } catch (e) {
          $("#updateBtn").disabled = false;
          toast(t("error") + ": " + e, 8000);
        }
      };
      // On phones the box above sits in the closed menu, so say it on screen too.
      if (IS_MOBILE) toast(`${t("updateAvailable")} v${u.version}`, 15000, { label: t("updateNow"), run: () => $("#updateBtn").click() });
    })
    .catch(() => {});
  await loadProjects();
}

// The other scripts hook into this one, so start only when all are loaded.
document.addEventListener("DOMContentLoaded", init);
