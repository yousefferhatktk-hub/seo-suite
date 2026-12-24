/* Overview dashboard: KPIs, visibility trend, top tasks, movers, opportunities, uptime. */
(function () {
  const COLORS = { google: "var(--s1)", bing: "var(--s2)", yandex: "var(--s3)" };
  const dash = { trend: [], range: 30 };
  const pct = (x) => (x * 100).toFixed(1).replace(".0", "") + "%";
  const cityArg = () => (state.city === "__compare" ? "" : state.city);

  function kpi(label, value, sub, cls = "") {
    return `<div class="kpi ${cls}"><small>${label}</small><b>${value}</b><span class="muted small">${sub || "&nbsp;"}</span></div>`;
  }
  function delta(now, prev, lowerIsBetter, fmt) {
    if (now == null || prev == null || Math.abs(now - prev) < 1e-9) return "";
    const better = lowerIsBetter ? now < prev : now > prev;
    return `<span class="${better ? "lenok" : "lenbad"}">${better ? "▲" : "▼"} ${fmt(Math.abs(now - prev))}</span> ${t("kpiVsPrev")}`;
  }

  function mainEngine(p, trend) {
    return p.engines.find((e) => trend.some((x) => x.engine === e)) || p.engines[0];
  }

  async function load() {
    const p = state.current;
    if (!p) return;
    const [rows, trend, audit, intel, up] = await Promise.all([
      call("overview", { projectId: p.id, city: cityArg() }).catch(() => []),
      call("visibility_trend", { projectId: p.id, city: cityArg() }).catch(() => []),
      call("last_audit", { projectId: p.id }).catch(() => null),
      Intel.last(p.domain).catch(() => null),
      call("uptime_stats", { projectId: p.id }).catch(() => null),
    ]);
    if (!state.current || state.current.id !== p.id) return;
    dash.trend = trend;
    const eng = mainEngine(p, trend);
    const series = trend.filter((x) => x.engine === eng);
    const last = series[series.length - 1], prev = series[series.length - 2];
    const en = ENGINE_NAMES[eng];

    const k = [];
    k.push(kpi(`${t("kpiVis")} · ${en}`, last ? pct(last.visibility) : "—", last && prev ? delta(last.visibility, prev.visibility, false, pct) : ""));
    k.push(kpi(`${t("kpiAvg")} · ${en}`, last && last.avg != null ? last.avg.toFixed(1) : "—", last && prev ? delta(last.avg, prev.avg, true, (x) => x.toFixed(1)) : ""));
    k.push(kpi(`${t("kpiTop10")} · ${en}`, last ? `${last.top10}<em>/${last.measured}</em>` : "—", last && prev ? delta(last.top10, prev.top10, false, (x) => x) : ""));
    k.push(kpi(t("kpiHealth"), audit ? `${audit[1].score}<em>/100</em>` : "—", audit ? esc(audit[0].slice(0, 10)) : t("kpiRunAudit"), audit ? (audit[1].score >= 80 ? "good" : audit[1].score >= 60 ? "mid" : "bad") : ""));
    k.push(kpi(t("kpiSecurity"), intel ? `${intel.grade} <em>${intel.score}</em>` : "—", intel ? esc(intel.at) : t("kpiRunIntel"), intel ? (intel.score >= 80 ? "good" : intel.score >= 60 ? "mid" : "bad") : ""));
    k.push(kpi(t("kpiUptime"), up && up.up_24h != null ? pct(up.up_24h) : "—", up && up.avg_ms != null ? `${Math.round(up.avg_ms)} ms` : up && !up.enabled ? t("upOff").split(".")[0] : "", up && up.up_24h != null ? (up.up_24h >= 0.99 ? "good" : "bad") : ""));
    const ssl = intel && intel.ssl;
    k.push(kpi(t("kpiSsl"), ssl ? (ssl.valid ? `${ssl.days_left}<em> ${t("days")}</em>` : "✕") : "—", ssl && ssl.valid ? esc(ssl.issuer) : "", ssl ? (ssl.valid && ssl.days_left > 20 ? "good" : "bad") : ""));
    const w = intel && intel.whois;
    k.push(kpi(t("kpiDomain"), w && w.age_days != null ? `${(w.age_days / 365.25).toFixed(1)}<em> ${t("years")}</em>` : "—", w && w.expires_in_days != null ? `${w.expires_in_days} ${t("daysLeft")}` : intel && intel.tranco ? `Tranco #${intel.tranco}` : ""));
    $("#ovKpis").innerHTML = k.join("");
    $("#ovUpdated").textContent = intel ? t("ovUpdated", { d: intel.at }) : "";

    drawChart();
    renderMovers(rows, eng);
    renderOpps(rows, eng);
    renderUptime(up);
    const tasks = await Plan.build().catch(() => []);
    if (!tasks || !state.current || state.current.id !== p.id) return;
    renderTasks();
  }

  // ---------- chart ----------
  function drawChart() {
    const box = $("#ovChart");
    const p = state.current;
    let data = dash.trend;
    if (dash.range) {
      const from = new Date(Date.now() - dash.range * 86400e3).toISOString().slice(0, 10);
      data = data.filter((x) => x.day >= from);
    }
    const engines = p.engines.filter((e) => data.some((x) => x.engine === e));
    const days = [...new Set(data.map((x) => x.day))].sort();
    if (!days.length) {
      box.innerHTML = `<div class="empty small">${t("chartNoData")}</div>`;
      return;
    }
    const W = Math.max(320, box.clientWidth || 600), H = 230, L = 44, R = 64, T = 12, B = 26;
    const maxV = Math.max(0.05, ...data.map((x) => x.visibility));
    const top = Math.ceil((maxV * 1.15) / 0.05) * 0.05;
    const x = (d) => (days.length === 1 ? L + (W - L - R) / 2 : L + (days.indexOf(d) / (days.length - 1)) * (W - L - R));
    const y = (v) => T + (1 - v / top) * (H - T - B);
    let svg = `<svg viewBox="0 0 ${W} ${H}" width="100%" height="${H}" role="img" aria-label="${esc(t("ovTrend"))}">`;
    for (let i = 0; i <= 4; i++) {
      const v = (top / 4) * i;
      svg += `<line x1="${L}" x2="${W - R}" y1="${y(v)}" y2="${y(v)}" class="grid"/><text x="${L - 6}" y="${y(v) + 4}" text-anchor="end" class="ax">${pct(v)}</text>`;
    }
    const step = Math.max(1, Math.ceil(days.length / 6));
    days.forEach((d, i) => {
      if (i % step === 0 || i === days.length - 1) svg += `<text x="${x(d)}" y="${H - 6}" text-anchor="middle" class="ax">${d.slice(5).replace("-", ".")}</text>`;
    });
    const ends = [];
    for (const e of engines) {
      const pts = data.filter((q) => q.engine === e);
      const path = pts.map((q, i) => `${i ? "L" : "M"}${x(q.day).toFixed(1)},${y(q.visibility).toFixed(1)}`).join("");
      svg += `<path d="${path}" fill="none" stroke="${COLORS[e]}" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"/>`;
      if (pts.length === 1) svg += `<circle cx="${x(pts[0].day)}" cy="${y(pts[0].visibility)}" r="4" fill="${COLORS[e]}" stroke="var(--panel)" stroke-width="2"/>`;
      const lp = pts[pts.length - 1];
      ends.push({ e, y: y(lp.visibility), v: lp.visibility });
    }
    // direct end labels, nudged apart
    ends.sort((a, b) => a.y - b.y);
    for (let i = 1; i < ends.length; i++) if (ends[i].y - ends[i - 1].y < 14) ends[i].y = ends[i - 1].y + 14;
    for (const l of ends) svg += `<text x="${W - R + 6}" y="${l.y + 4}" class="endlbl">${ENGINE_NAMES[l.e]} ${pct(l.v)}</text>`;
    svg += `<line id="ovCross" class="cross" y1="${T}" y2="${H - B}" x1="0" x2="0" visibility="hidden"/><rect id="ovHit" x="${L}" y="${T}" width="${W - L - R}" height="${H - T - B}" fill="transparent"/></svg>`;
    const legend = engines.map((e) => `<span class="lg"><i style="background:${COLORS[e]}"></i>${ENGINE_NAMES[e]}</span>`).join("");
    box.innerHTML = `${engines.length > 1 ? `<div class="legend">${legend}</div>` : ""}<div class="chart-wrap">${svg}<div id="ovTip" class="tip" hidden></div></div>`;

    const hit = box.querySelector("#ovHit"), cross = box.querySelector("#ovCross"), tip = box.querySelector("#ovTip");
    const svgEl = box.querySelector("svg");
    hit.onmousemove = (ev) => {
      const r = svgEl.getBoundingClientRect();
      const mx = ((ev.clientX - r.left) / r.width) * W;
      let best = days[0];
      for (const d of days) if (Math.abs(x(d) - mx) < Math.abs(x(best) - mx)) best = d;
      cross.setAttribute("x1", x(best));
      cross.setAttribute("x2", x(best));
      cross.setAttribute("visibility", "visible");
      const rowsAt = engines
        .map((e) => data.find((q) => q.engine === e && q.day === best))
        .filter(Boolean)
        .map((q) => `<div><i style="background:${COLORS[q.engine]}"></i>${ENGINE_NAMES[q.engine]} <b>${pct(q.visibility)}</b> <span class="muted">· ${t("kpiAvg")} ${q.avg != null ? q.avg.toFixed(1) : "—"} · ${t("kpiTop10")} ${q.top10}/${q.measured}</span></div>`)
        .join("");
      tip.innerHTML = `<b>${best}</b>${rowsAt}`;
      tip.hidden = false;
      const px = (x(best) / W) * r.width;
      tip.style.left = `${Math.min(px + 12, r.width - 240)}px`;
      tip.style.top = "8px";
    };
    hit.onmouseleave = () => {
      tip.hidden = true;
      cross.setAttribute("visibility", "hidden");
    };
  }

  // ---------- lists ----------
  function renderTasks() {
    const done = Plan.doneSet();
    const open = Plan.plan.tasks.filter((x) => !done.has(x.id)).slice(0, 6);
    $("#ovTasks").innerHTML = open.length ? open.map((x) => Plan.taskHtml(x, false)).join("") : `<div class="muted small">${t("planEmpty")}</div>`;
    $("#ovTasks").classList.add("compact");
    Plan.wireTasks($("#ovTasks"));
  }

  function renderMovers(rows, eng) {
    const nf = state.settings.max_results > 100 ? 201 : 101;
    const list = [];
    for (const r of rows) {
      const c = Object.fromEntries(r.engines)[eng];
      if (!c || c.status !== "ok" || !c.had_previous) continue;
      const now = c.matches.length ? c.matches[0].position : nf;
      const before = c.previous_best != null ? c.previous_best : nf;
      if (now !== before) list.push({ kw: r.keyword, now, before, d: before - now });
    }
    list.sort((a, b) => Math.abs(b.d) - Math.abs(a.d));
    const fmt = (v) => (v >= nf ? nfLabel() : "#" + v);
    $("#ovMovers").innerHTML = list.length
      ? `<table class="res"><thead><tr><th>${t("keyword")}</th><th>${ENGINE_NAMES[eng]}</th><th></th></tr></thead><tbody>${list
          .slice(0, 10)
          .map((m) => `<tr><td>${esc(m.kw)}</td><td>${fmt(m.before)} → <b>${fmt(m.now)}</b></td><td class="${m.d > 0 ? "lenok" : "lenbad"}">${m.d > 0 ? "▲" : "▼"} ${Math.abs(m.d)}</td></tr>`)
          .join("")}</tbody></table>`
      : `<p class="muted small">${t("moversNone")}</p>`;
  }

  function renderOpps(rows, eng) {
    const list = [];
    for (const r of rows) {
      const c = Object.fromEntries(r.engines)[eng];
      if (!c || c.status !== "ok" || !c.matches.length) continue;
      const m = c.matches[0];
      if (m.position >= 4 && m.position <= 20) list.push({ kw: r.keyword, pos: m.position, url: m.url });
    }
    list.sort((a, b) => a.pos - b.pos);
    $("#ovOpps").innerHTML = list.length
      ? `<table class="res"><thead><tr><th>${t("keyword")}</th><th>#</th><th>URL</th></tr></thead><tbody>${list
          .slice(0, 10)
          .map((o) => `<tr><td>${esc(o.kw)}</td><td><b>${o.pos}</b></td><td class="small ellip"><a href="#" data-url="${esc(o.url)}">${esc(o.url.replace(/^https?:\/\/(www\.)?/, ""))}</a></td></tr>`)
          .join("")}</tbody></table>`
      : `<p class="muted small">${t("oppsNone")}</p>`;
    $("#ovOpps").querySelectorAll("a[data-url]").forEach((a) => (a.onclick = (ev) => {
      ev.preventDefault();
      T.opener.openUrl(a.dataset.url);
    }));
  }

  function renderUptime(up) {
    const box = $("#ovUptime");
    if (!up || !up.enabled) {
      box.innerHTML = `<p class="muted small">${t("upOff")}</p>`;
      return;
    }
    if (!up.points.length) {
      box.innerHTML = `<p class="muted small">${t("upNoData", { n: up.minutes })}</p>`;
      return;
    }
    const pts = up.points.slice(-96);
    const bars = pts
      .map((q) => `<i class="${q[1] ? "u-ok" : "u-bad"}" title="${new Date(q[0] * 1000).toLocaleString()} · ${q[1] ? t("upOk") : t("upDown")} · ${q[3] || "—"} · ${q[2]} ms"></i>`)
      .join("");
    box.innerHTML = `<div class="up-stats">
        <div><small>${t("up24")}</small><b>${up.up_24h != null ? pct(up.up_24h) : "—"}</b></div>
        <div><small>${t("up7")}</small><b>${up.up_7d != null ? pct(up.up_7d) : "—"}</b></div>
        <div><small>${t("upAvg")}</small><b>${up.avg_ms != null ? Math.round(up.avg_ms) + " ms" : "—"}</b></div>
      </div><div class="up-bars">${bars}</div>`;
  }

  // ---------- actions ----------
  $("#ovRefresh").onclick = async () => {
    const b = $("#ovRefresh");
    b.disabled = true;
    const old = b.textContent;
    b.textContent = t("inWorking");
    try {
      await Promise.all([Intel.scan(state.current.domain), call("uptime_check_now", { projectId: state.current.id }).catch(() => null)]);
      await Plan.build({ network: true });
      await load();
    } catch (e) {
      toast(String(e), 8000);
    } finally {
      b.disabled = false;
      b.textContent = old;
    }
  };
  $("#upNow").onclick = async () => {
    await call("uptime_check_now", { projectId: state.current.id });
    renderUptime(await call("uptime_stats", { projectId: state.current.id }));
  };
  $("#ovAllTasks").onclick = (ev) => {
    ev.preventDefault();
    document.querySelector('.ptabs button[data-tab="plan"]').click();
  };
  $("#ovRange").querySelectorAll("button").forEach((b) => (b.onclick = () => {
    $("#ovRange").querySelectorAll("button").forEach((x) => x.classList.toggle("active", x === b));
    dash.range = +b.dataset.d;
    drawChart();
  }));
  window.addEventListener("resize", () => {
    if (!$("#tab-overview").hidden && state.current) drawChart();
  });

  const prevShown = window.onTabShown;
  window.onTabShown = (name) => {
    if (prevShown) prevShown(name);
    if (name === "overview") load();
  };
  window.onIntelUpdated = () => {
    if (!$("#tab-overview").hidden) load();
  };
  const prevRefresh = window.refreshTable;
  window.refreshTable = async (...a) => {
    const r = prevRefresh ? await prevRefresh(...a) : undefined;
    if (state.current && !$("#tab-overview").hidden) load();
    return r;
  };
})();
