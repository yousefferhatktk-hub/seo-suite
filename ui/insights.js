/* Rank summary strip, competitor tab (share of voice, gaps, cannibalization) and technical tools tab. */
(function () {
  // Approximate organic CTR by position (desktop), used for visibility / share of voice.
  const CTR = [0, 0.28, 0.15, 0.11, 0.08, 0.07, 0.05, 0.04, 0.03, 0.025, 0.02];
  const ctr = (p) => (p == null ? 0 : p <= 10 ? CTR[p] : p <= 20 ? 0.01 : 0);
  const best = (cell) => (cell && cell.status === "ok" && cell.matches.length ? cell.matches[0].position : null);
  const link = (u, text) => `<a href="#" data-url="${esc(u)}">${esc(text || u)}</a>`;
  const wire = (root) =>
    root.querySelectorAll("a[data-url]").forEach((a) => (a.onclick = (ev) => {
      ev.preventDefault();
      T.opener.openUrl(a.dataset.url);
    }));
  const pct = (x) => (x * 100).toFixed(1).replace(".0", "") + "%";

  function engineStats(rows, engine) {
    let n = 0, found = 0, sum = 0, top3 = 0, top10 = 0, vis = 0;
    for (const r of rows) {
      const cell = Object.fromEntries(r.engines)[engine];
      if (!cell || cell.status !== "ok") continue;
      n++;
      const b = best(cell);
      vis += ctr(b);
      if (b != null) {
        found++;
        sum += b;
        if (b <= 3) top3++;
        if (b <= 10) top10++;
      }
    }
    return { n, found, avg: found ? sum / found : null, top3, top10, vis: n ? vis / (n * CTR[1]) : 0 };
  }

  // ---------- summary strip on the rankings tab ----------
  function renderSummary() {
    const p = state.current;
    if (!p || state.city === "__compare") return ($("#rankSummary").hidden = true);
    const rows = state.rows || [];
    const blocks = [`<div class="s"><small>${t("sumTracked")}</small><b>${rows.length}</b></div>`];
    for (const e of p.engines) {
      const s = engineStats(rows, e);
      if (!s.n) continue;
      blocks.push(`<div class="s eng"><small>${ENGINE_NAMES[e]}</small><span><b>${pct(s.vis)}</b><em class="muted">${t("sumVisibility")}</em></span><span><b>${s.avg == null ? "—" : s.avg.toFixed(1)}</b><em class="muted">${t("sumAvg")}</em></span><span><b>${s.top3}/${s.top10}/${s.found}</b><em class="muted">${t("sumTop")}</em></span></div>`);
    }
    $("#rankSummary").innerHTML = blocks.join("");
    $("#rankSummary").hidden = rows.length === 0;
  }

  // ---------- competitors ----------
  function fillEngines() {
    const p = state.current;
    const sel = $("#compEngine");
    const cur = sel.value;
    sel.innerHTML = p.engines.map((e) => `<option value="${e}">${ENGINE_NAMES[e]}</option>`).join("");
    if (p.engines.includes(cur)) sel.value = cur;
  }

  function pageKey(u) {
    try {
      const x = new URL(u);
      return x.hostname.replace(/^www\./, "") + x.pathname.replace(/\/+$/, "");
    } catch (_) {
      return u;
    }
  }

  function renderComp() {
    const p = state.current;
    if (!p) return;
    fillEngines();
    const engine = $("#compEngine").value;
    const rows = state.rows || [];
    const cells = rows.map((r) => ({ kw: r.keyword, cell: Object.fromEntries(r.engines)[engine] })).filter((x) => x.cell && x.cell.status === "ok");
    // Share of voice: summed CTR of each domain's best position, over all tracked keywords.
    const doms = [p.domain, ...p.competitors];
    const score = Object.fromEntries(doms.map((d) => [d, 0]));
    for (const { cell } of cells) {
      score[p.domain] += ctr(best(cell));
      for (const [d, pos] of cell.competitors) if (d in score) score[d] += ctr(pos);
    }
    const total = Object.values(score).reduce((a, b) => a + b, 0) || 1;
    const max = Math.max(...Object.values(score), 0.0001);
    const bars = doms
      .sort((a, b) => score[b] - score[a])
      .map((d) => `<div class="hbar ${d === p.domain ? "me" : ""}"><span>${esc(d)}</span><div class="track"><div class="fill" style="width:${(score[d] / max) * 100}%"></div></div><span>${pct(score[d] / total)}</span></div>`)
      .join("");
    $("#compSov").innerHTML = `<h3>${t("compSov")}</h3><div class="muted small">${t("compSovHint", { n: cells.length })}</div>${
      p.competitors.length ? bars : `<p class="muted">${t("compNone")}</p>`
    }`;

    // Gaps: a competitor is in the top 10, we are not.
    const gaps = [];
    for (const { kw, cell } of cells) {
      const mine = best(cell);
      const winners = cell.competitors.filter(([, pos]) => pos != null && pos <= 10 && (mine == null || pos < mine));
      if (winners.length && (mine == null || mine > 10)) gaps.push({ kw, mine, winners });
    }
    gaps.sort((a, b) => b.winners.length - a.winners.length);
    $("#compGapList").innerHTML = gaps.length
      ? `<table class="res"><thead><tr><th>${t("keyword")}</th><th>${t("compYou")}</th><th>${t("competitors")}</th></tr></thead><tbody>${gaps
          .map((g) => `<tr><td><b>${esc(g.kw)}</b></td><td>${g.mine == null ? nfLabel() : "#" + g.mine}</td><td class="small">${g.winners.map(([d, pos]) => `${esc(d)} <b>#${pos}</b>`).join("<br>")}</td></tr>`)
          .join("")}</tbody></table>`
      : `<p class="muted small">${t("compNoGap")}</p>`;

    // Cannibalization: several of our own pages rank for the same keyword.
    const can = [];
    for (const { kw, cell } of cells) {
      const byPage = new Map();
      for (const m of cell.matches) if (!byPage.has(pageKey(m.url))) byPage.set(pageKey(m.url), m);
      if (byPage.size > 1) can.push({ kw, pages: [...byPage.values()] });
    }
    $("#cannibalList").innerHTML = can.length
      ? `<table class="res"><tbody>${can
          .map((c) => `<tr><td><b>${esc(c.kw)}</b></td><td class="small">${c.pages.map((m) => `<b>#${m.position}</b> ${link(m.url)}`).join("<br>")}</td></tr>`)
          .join("")}</tbody></table>`
      : `<p class="muted small">${t("cannibalNone")}</p>`;
    wire($("#tab-comp"));
  }
  $("#compEngine").onchange = renderComp;

  // ---------- technical tools ----------
  const lines = (s) => s.split("\n").map((x) => x.trim()).filter(Boolean);
  async function busy(btn, status, fn) {
    btn.disabled = true;
    status.textContent = t("working");
    try {
      await fn();
    } finally {
      btn.disabled = false;
      status.textContent = "";
    }
  }
  const stCls = (s) => (s >= 200 && s < 300 ? "ok" : s >= 300 && s < 400 ? "" : "bad");

  $("#rdRun").onclick = () =>
    busy($("#rdRun"), $("#rdStatus"), async () => {
      const r = await call("redirect_check", { projectId: state.current.id, urls: lines($("#rdUrls").value) });
      const finals = new Set(r.filter((c) => !c.error && c.final_status === 200).map((c) => c.final_url));
      let html = `<table class="res"><thead><tr><th>${t("rdStart")}</th><th>${t("rdHops")}</th><th>${t("rdFinal")}</th></tr></thead><tbody>`;
      for (const c of r) {
        const hops = c.hops.map((h) => `<span class="tag ${stCls(h.status)}">${h.status}</span>`).join(" → ");
        const warn = c.hops.length > 2 ? ` <span class="err small">${t("rdLong")}</span>` : c.hops.some((h) => h.status === 302 || h.status === 307) ? ` <span class="small" style="color:var(--warn)">${t("rdTemp")}</span>` : "";
        html += `<tr><td>${link(c.start)}</td><td>${hops}${warn}</td><td>${c.error ? `<span class="err small">${esc(c.error)}</span>` : `${link(c.final_url)} <span class="tag ${stCls(c.final_status)}">${c.final_status}</span>`}</td></tr>`;
      }
      html += `</tbody></table>`;
      if (!lines($("#rdUrls").value).length) html += `<p class="small ${finals.size === 1 ? "lenok" : "lenbad"}">${finals.size === 1 ? t("rdCanonOk") : t("rdCanonBad", { n: finals.size })}</p>`;
      $("#rdResult").innerHTML = html;
      wire($("#rdResult"));
    });

  // Only text the user typed is tested; otherwise the live file is downloaded each time.
  let rbEdited = false;
  $("#rbContent").oninput = () => (rbEdited = !!$("#rbContent").value.trim());
  let rbProject = null;
  const prevOpened = window.onProjectOpened;
  window.onProjectOpened = (p) => {
    if (rbProject !== p.id) {
      rbProject = p.id;
      rbEdited = false;
      $("#rbContent").value = "";
      $("#rbResult").innerHTML = "";
      $("#rdResult").innerHTML = "";
    }
    if (prevOpened) prevOpened(p);
  };
  $("#rbRun").onclick = () =>
    busy($("#rbRun"), $("#rbStatus"), async () => {
      const paths = lines($("#rbPaths").value);
      const id = state.current.id;
      const r = await call("robots_test", { projectId: id, paths: paths.length ? paths : ["/"], content: rbEdited ? $("#rbContent").value : null });
      if (!state.current || state.current.id !== id) return;
      if (!rbEdited) $("#rbContent").value = r.content;
      let html = `<p class="small">${link(r.robots_url)} · ${r.found ? `<span class="lenok">${t("rbFound")}</span>` : `<span class="lenbad">${t("rbMissing")}</span>`} · Sitemap: ${r.sitemaps.length ? r.sitemaps.map((s) => link(s)).join(", ") : `<span class="lenbad">${t("rbNoSitemap")}</span>`}</p>`;
      html += `<table class="res"><thead><tr><th>URL</th><th>Googlebot</th><th>Bingbot</th><th>YandexBot</th></tr></thead><tbody>`;
      const by = {};
      for (const [u, agent, v] of r.checks) (by[u] = by[u] || {})[agent] = v;
      for (const [u, m] of Object.entries(by)) {
        const cell = (v) => `<span class="tag ${v.allowed ? "ok" : "bad"}">${v.allowed ? t("rbAllowed") : t("rbBlocked")}</span>${v.rule ? `<div class="muted small mono">${esc(v.rule)}</div>` : ""}`;
        html += `<tr><td class="mono">${esc(u)}</td><td>${cell(m.Googlebot)}</td><td>${cell(m.Bingbot)}</td><td>${cell(m.YandexBot)}</td></tr>`;
      }
      $("#rbResult").innerHTML = html + `</tbody></table>`;
      wire($("#rbResult"));
    });

  // SERP snippet preview with pixel widths (Google truncates by pixels, not characters).
  const canvas = document.createElement("canvas").getContext("2d");
  const width = (txt, font) => ((canvas.font = font), canvas.measureText(txt).width);
  function cut(txt, font, max) {
    if (width(txt, font) <= max) return txt;
    let s = txt;
    while (s && width(s + " …", font) > max) s = s.slice(0, -1);
    return s.trimEnd() + " …";
  }
  function preview() {
    const ti = $("#spTitle").value, de = $("#spDesc").value, u = $("#spUrl").value || (state.current ? `https://${state.current.domain}/` : "");
    const tw = Math.round(width(ti, "20px Arial")), dw = Math.round(width(de, "14px Arial"));
    $("#spTitleLen").innerHTML = `${t("opTitle")}: <b class="${tw > 0 && tw <= 580 ? "lenok" : "lenbad"}">${ti.length} ${t("chars")} · ${tw}px</b> / 580px`;
    $("#spDescLen").innerHTML = ` · ${t("opDesc")}: <b class="${dw >= 400 && dw <= 920 ? "lenok" : "lenbad"}">${de.length} ${t("chars")} · ${dw}px</b> / 920px`;
    let shown = u;
    try {
      const x = new URL(u);
      shown = x.hostname + (x.pathname.length > 1 ? " › " + x.pathname.split("/").filter(Boolean).join(" › ") : "");
    } catch (_) {}
    $("#spPrevUrl").textContent = shown;
    $("#spPrevTitle").textContent = cut(ti || "—", "20px Arial", 580);
    $("#spPrevDesc").textContent = cut(de, "14px Arial", 920 * 2 - 40);
  }
  ["#spTitle", "#spDesc", "#spUrl"].forEach((s) => ($(s).oninput = preview));

  // ---------- hooks ----------
  const prevRefresh = window.refreshTable;
  window.refreshTable = async function () {
    await prevRefresh();
    renderSummary();
    if (!$("#tab-comp").hidden) renderComp();
  };
  const prevShown = window.onTabShown;
  window.onTabShown = (name) => {
    if (prevShown) prevShown(name);
    if (name === "comp") renderComp();
    if (name === "tech") preview();
  };
  window.Insights = { ctr, best, pageKey, engineStats, CTR };
})();
