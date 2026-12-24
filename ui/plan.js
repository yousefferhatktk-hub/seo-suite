/* Action plan: every open problem from rankings, the audit and site intelligence,
   ranked by priority, with where it is and how to fix it. Plus the AI review. */
(function () {
  const PR = { critical: 0, high: 1, normal: 2 };
  const CATS = ["setup", "security", "tech", "content", "rank", "links"];
  const CONTENT_CODES = new Set(["no_title", "long_title", "short_title", "no_description", "long_description", "no_h1", "multiple_h1", "thin_content", "img_alt", "duplicate_title", "duplicate_description"]);
  const CRIT_INTEL = new Set(["ssl_invalid", "http_redirect", "xrobots_noindex", "down", "nxdomain", "dangling", "expiry"]);
  const plan = { tasks: [], filter: "all", built: null, projectId: null, canon: null };

  const doneKey = () => `plan-done-${state.current.id}`;
  const doneSet = () => new Set(JSON.parse(localStorage.getItem(doneKey()) || "[]"));
  const saveDone = (s) => localStorage.setItem(doneKey(), JSON.stringify([...s]));

  function bestOf(cell) {
    return cell && cell.status === "ok" && cell.matches.length ? cell.matches[0] : null;
  }

  async function build(opts = {}) {
    const p = state.current;
    if (!p) return [];
    const [rows, audit, intel] = await Promise.all([
      call("overview", { projectId: p.id, city: "" }).catch(() => []),
      call("last_audit", { projectId: p.id }).catch(() => null),
      Intel.last(p.domain).catch(() => null),
    ]);
    let canon = plan.canon;
    if (opts.network || plan.projectId !== p.id || !canon) canon = await call("redirect_check", { projectId: p.id, urls: [] }).catch(() => null);
    // Another project was opened during the network checks: leave its plan alone.
    if (!state.current || state.current.id !== p.id) return null;
    plan.canon = canon;
    const tasks = [];
    const add = (x) => tasks.push({ where: [], fix: "", ...x });

    // ---- setup
    const scanned = rows.some((r) => r.engines.some(([, c]) => c.status === "ok"));
    if (!rows.length || !scanned) add({ id: "setup-scan", cat: "setup", pr: "high", title: t("t_scan"), desc: t("d_scan"), go: "rank" });
    if (!audit) add({ id: "setup-audit", cat: "setup", pr: "high", title: t("t_run_audit"), desc: t("d_run_audit"), go: "audit" });
    if (!intel) add({ id: "setup-intel", cat: "setup", pr: "high", title: t("t_run_intel"), desc: t("d_run_intel"), go: "intel" });
    if (!p.gsc_site) add({ id: "setup-gsc", cat: "setup", pr: "normal", title: t("t_connect_gsc"), desc: t("d_connect_gsc"), go: "index" });

    // ---- canonical host
    if (plan.canon && plan.canon.length) {
      const finals = new Set(plan.canon.filter((c) => !c.error && c.final_status < 400).map((c) => c.final_url.replace(/\/$/, "")));
      if (finals.size > 1)
        add({
          id: "canon", cat: "tech", pr: "critical", title: t("t_canonical", { n: finals.size }), desc: t("d_canonical"), where: [...finals],
          fix: `# .htaccess (Apache)\nRewriteEngine On\nRewriteCond %{HTTPS} off [OR]\nRewriteCond %{HTTP_HOST} ^www\\. [NC]\nRewriteRule ^ https://${p.domain}%{REQUEST_URI} [L,R=301]`,
          go: "tech",
        });
    }

    // ---- site intelligence
    if (intel) {
      for (const c of intel.checks) {
        if (c.status !== "bad" && c.status !== "warn") continue;
        const cat = ["https", "speed"].includes(c.group) ? "tech" : "security";
        let pr = c.status === "bad" ? (CRIT_INTEL.has(c.code) || c.group === "reputation" || c.group === "exposure" ? "critical" : "high") : "normal";
        if (c.status === "warn" && (c.code === "ssl" || c.code === "expiry" || c.code === "ttfb" || c.code === "mixed")) pr = "high";
        add({
          id: "intel-" + c.code, cat, pr, title: t("ic_" + c.code) + (c.value && c.value.length < 40 ? ` · ${c.value}` : ""),
          desc: t("icd_" + c.code), fix: c.fix, where: c.value && c.value.length >= 40 ? c.value.split("\n") : [], go: "intel",
        });
      }
    }

    // ---- audit
    if (audit) {
      const report = audit[1];
      const by = new Map();
      for (const i of report.issues) {
        if (!by.has(i.code)) by.set(i.code, { sev: i.severity, urls: [] });
        by.get(i.code).urls.push(i.url);
      }
      for (const [code, g] of by) {
        const pr = g.sev === "error" ? "critical" : g.sev === "warning" ? "high" : "normal";
        add({
          id: "audit-" + code, cat: CONTENT_CODES.has(code) ? "content" : "tech", pr,
          title: t("t_audit", { label: t("iss_" + code), n: g.urls.length }), desc: t("fx_" + code), where: g.urls, go: "audit",
        });
      }
    }

    // ---- rankings
    const engines = p.engines;
    const striking = [], top3 = [], gaps = [], cannibal = [];
    for (const r of rows) {
      for (const e of engines) {
        const cell = Object.fromEntries(r.engines)[e];
        if (!cell || cell.status !== "ok") continue;
        const m = bestOf(cell);
        const pos = m ? m.position : null;
        if (pos >= 11 && pos <= 20) striking.push({ r, e, pos, url: m.url });
        if (pos >= 4 && pos <= 10) top3.push({ r, e, pos, url: m.url });
        const winners = cell.competitors.filter(([, cp]) => cp != null && cp <= 10);
        if ((pos == null || pos > 10) && winners.length) gaps.push({ r, e, winners });
        const pages = new Map();
        for (const x of cell.matches) if (!pages.has(Insights.pageKey(x.url))) pages.set(Insights.pageKey(x.url), x.url);
        if (pages.size > 1) cannibal.push({ r, e, urls: [...pages.values()] });
      }
    }
    const once = (list) => {
      const seen = new Set();
      return list.filter((x) => (seen.has(x.r.id) ? false : seen.add(x.r.id)));
    };
    for (const x of once(striking.sort((a, b) => a.pos - b.pos)).slice(0, 15))
      add({ id: `strike-${x.r.id}`, cat: "rank", pr: "high", title: t("t_striking", { kw: x.r.keyword, pos: x.pos, e: ENGINE_NAMES[x.e] }), desc: t("d_striking"), where: [x.url], go: "onpage", kw: x.r.keyword, url: x.url });
    for (const x of once(top3.sort((a, b) => a.pos - b.pos)).slice(0, 15))
      add({ id: `top3-${x.r.id}`, cat: "rank", pr: "high", title: t("t_top3", { kw: x.r.keyword, pos: x.pos, e: ENGINE_NAMES[x.e] }), desc: t("d_top3"), where: [x.url], go: "onpage", kw: x.r.keyword, url: x.url });
    for (const x of once(cannibal).slice(0, 15))
      add({ id: `can-${x.r.id}`, cat: "content", pr: "high", title: t("t_cannibal", { kw: x.r.keyword, n: x.urls.length }), desc: t("d_cannibal"), where: x.urls, go: "comp" });
    for (const x of once(gaps).slice(0, 15))
      add({ id: `gap-${x.r.id}`, cat: "content", pr: "normal", title: t("t_gap", { kw: x.r.keyword, c: x.winners.map(([d]) => d).join(", ") }), desc: t("d_gap"), go: "comp" });

    tasks.sort((a, b) => PR[a.pr] - PR[b.pr] || CATS.indexOf(a.cat) - CATS.indexOf(b.cat));
    plan.tasks = tasks;
    plan.projectId = p.id;
    plan.built = new Date();
    updateBadge();
    return tasks;
  }

  function updateBadge() {
    const done = doneSet();
    const n = plan.tasks.filter((x) => !done.has(x.id) && x.pr !== "normal").length;
    $("#planBadge").hidden = !n;
    $("#planBadge").textContent = n;
  }

  const prPill = (pr) => `<span class="pr pr-${pr}">${t({ critical: "prCritical", high: "prHigh", normal: "prNormal" }[pr])}</span>`;

  function taskHtml(x, done) {
    const where = x.where.length
      ? `<div class="where small">${x.where.slice(0, 5).map((u) => (/^https?:/.test(u) ? `<a href="#" data-url="${esc(u)}">${esc(u)}</a>` : `<span class="mono">${esc(u)}</span>`)).join("<br>")}${
          x.where.length > 5 ? `<br><span class="muted">+${x.where.length - 5}</span>` : ""
        }</div>`
      : "";
    const fix = x.fix
      ? `<details class="fix"><summary>${t("planHow")}</summary><div class="fix-box"><pre class="mono">${esc(x.fix)}</pre><button class="btn small ghost copy" data-copy="${esc(x.fix)}">${t("planCopy")}</button></div></details>`
      : "";
    return `<div class="task ${done ? "is-done" : ""}" data-id="${esc(x.id)}">
      <label class="task-chk" title="${esc(t("planMarkDone"))}"><input type="checkbox" ${done ? "checked" : ""}></label>
      <div class="task-body">
        <div class="task-top">${prPill(x.pr)}<b>${esc(x.title)}</b>${x.go ? `<a href="#" class="go small" data-go="${x.go}">${esc(t(tabKey(x.go)))} →</a>` : ""}</div>
        <div class="muted small task-desc">${esc(x.desc).replace(/\n/g, "<br>")}</div>
        ${where}${fix}
      </div>
    </div>`;
  }
  const tabKey = (go) => ({ rank: "tabRank", audit: "tabAudit", intel: "tabIntel", index: "tabIndex", onpage: "tabOnpage", comp: "tabComp", tech: "tabTech" }[go] || "tabRank");

  function wireTasks(root) {
    root.querySelectorAll(".task input[type=checkbox]").forEach((cb) => (cb.onchange = () => {
      const id = cb.closest(".task").dataset.id;
      const s = doneSet();
      cb.checked ? s.add(id) : s.delete(id);
      saveDone(s);
      updateBadge();
      if (root.id === "planList") render();
      else cb.closest(".task").classList.toggle("is-done", cb.checked);
    }));
    root.querySelectorAll("a[data-url]").forEach((a) => (a.onclick = (ev) => {
      ev.preventDefault();
      T.opener.openUrl(a.dataset.url);
    }));
    root.querySelectorAll("a.go").forEach((a) => (a.onclick = (ev) => {
      ev.preventDefault();
      const task = plan.tasks.find((x) => x.id === a.closest(".task").dataset.id);
      document.querySelector(`.ptabs button[data-tab="${a.dataset.go}"]`).click();
      if (task && task.go === "onpage" && task.kw) {
        $("#opKeyword").value = task.kw;
        $("#opUrl").value = task.url || "";
      }
    }));
    root.querySelectorAll("button.copy").forEach((b) => (b.onclick = async () => {
      await navigator.clipboard.writeText(b.dataset.copy);
      toast(t("copied"));
    }));
  }

  function render() {
    const done = doneSet();
    const total = plan.tasks.length;
    const nDone = plan.tasks.filter((x) => done.has(x.id)).length;
    $("#planFill").style.width = total ? `${(nDone / total) * 100}%` : "0";
    $("#planCount").textContent = t("planCount", { d: nDone, n: total });
    const f = plan.filter;
    const list = plan.tasks.filter((x) => (f === "done" ? done.has(x.id) : !done.has(x.id) && (f === "all" || x.pr === f)));
    if (!list.length) {
      $("#planList").innerHTML = `<div class="empty small">${t("planEmpty")}</div>`;
      return;
    }
    let html = "";
    for (const c of CATS) {
      const g = list.filter((x) => x.cat === c);
      if (!g.length) continue;
      html += `<div class="task-group"><h3>${t("cat_" + c)} <span class="muted small">${g.length}</span></h3>${g.map((x) => taskHtml(x, done.has(x.id))).join("")}</div>`;
    }
    $("#planList").innerHTML = html;
    wireTasks($("#planList"));
  }

  async function refresh(network) {
    $("#planRefresh").disabled = true;
    try {
      if (await build({ network })) render();
    } finally {
      $("#planRefresh").disabled = false;
    }
  }

  $("#planFilter").querySelectorAll("button").forEach((b) => (b.onclick = () => {
    $("#planFilter").querySelectorAll("button").forEach((x) => x.classList.toggle("active", x === b));
    plan.filter = b.dataset.f;
    render();
  }));
  $("#planRefresh").onclick = () => refresh(true);
  $("#planExport").onclick = async () => {
    const p = state.current;
    const path = await T.dialog.save({ defaultPath: `${p.domain}-aksiyon-plani.md`, filters: [{ name: "Markdown", extensions: ["md", "txt"] }] });
    if (!path) return;
    const done = doneSet();
    let md = `# ${p.name} · ${t("tabPlan")}\n\n`;
    for (const c of CATS) {
      const g = plan.tasks.filter((x) => x.cat === c);
      if (!g.length) continue;
      md += `## ${t("cat_" + c)}\n\n`;
      for (const x of g) {
        md += `- [${done.has(x.id) ? "x" : " "}] **${x.title}** (${t({ critical: "prCritical", high: "prHigh", normal: "prNormal" }[x.pr])})\n  ${x.desc.replace(/\n/g, "\n  ")}\n`;
        for (const u of x.where.slice(0, 20)) md += `  - ${u}\n`;
        if (x.fix) md += "\n  ```\n  " + x.fix.replace(/\n/g, "\n  ") + "\n  ```\n";
      }
      md += "\n";
    }
    await call("write_text_file", { path, content: md });
    savedToast(path);
  };

  // ---------- AI review ----------
  async function aiContext() {
    const p = state.current;
    if (!plan.tasks.length || plan.projectId !== p.id) await build();
    const open = plan.projectId === p.id ? plan.tasks.filter((x) => !doneSet().has(x.id)) : [];
    const rows = await call("overview", { projectId: p.id, city: "" }).catch(() => []);
    const audit = await call("last_audit", { projectId: p.id }).catch(() => null);
    const intel = await Intel.last(p.domain).catch(() => null);
    const kw = rows.map((r) => {
      const o = { keyword: r.keyword };
      for (const [e, c] of r.engines) if (c.status === "ok") o[e] = c.matches.length ? c.matches[0].position : "not in top " + (state.settings.max_results > 100 ? 200 : 100);
      return o;
    });
    const data = {
      site: p.domain, country: p.country, city: p.city, language: p.language, competitors: p.competitors,
      keywords: kw.slice(0, 150),
      audit: audit ? { score: audit[1].score, pages: audit[1].pages.length, issues: Object.entries(audit[1].issues.reduce((a, i) => ((a[i.code] = (a[i.code] || 0) + 1), a), {})) } : "not run",
      site_intelligence: intel
        ? { score: intel.score, grade: intel.grade, tech: intel.tech, tranco: intel.tranco, domain_age_days: intel.whois && intel.whois.age_days, ssl_days_left: intel.ssl && intel.ssl.days_left, problems: intel.checks.filter((c) => c.status === "bad" || c.status === "warn").map((c) => `${c.code}: ${c.value}`.slice(0, 200)) }
        : "not run",
      open_tasks: open.map((x) => `[${x.pr}] ${x.title}`).slice(0, 60),
    };
    return JSON.stringify(data, null, 1);
  }

  function mdLite(s) {
    return esc(s)
      .replace(/\*\*(.+?)\*\*/g, "<b>$1</b>")
      .replace(/^\s*[-•*] (.*)$/gm, "<li>$1</li>")
      .replace(/(<li>.*<\/li>\n?)+/g, (m) => `<ul>${m}</ul>`)
      .replace(/\n{2,}/g, "</p><p>")
      .replace(/\n/g, "<br>");
  }

  $("#aiRun").onclick = async () => {
    if (!state.settings.anthropic_api_key) {
      $("#aiOut").innerHTML = `<p class="lenbad small">${t("aiNoKey")}</p>`;
      return;
    }
    const id = state.current.id;
    const here = () => state.current && state.current.id === id;
    $("#aiRun").disabled = true;
    $("#aiOut").innerHTML = `<p class="muted small">${t("aiWorking")}</p>`;
    try {
      const text = await call("ai_review", { context: await aiContext(), lang: state.lang });
      localStorage.setItem(`ai-${id}`, text);
      if (here()) $("#aiOut").innerHTML = `<p>${mdLite(text)}</p>`;
    } catch (e) {
      const msg = String(e);
      if (here()) $("#aiOut").innerHTML = `<p class="lenbad small">${esc(msg === "no_ai_key" ? t("aiNoKey") : msg === "refusal" ? t("aiRefusal") : msg)}</p>`;
    } finally {
      $("#aiRun").disabled = false;
    }
  };

  const prevShown = window.onTabShown;
  window.onTabShown = (name) => {
    if (prevShown) prevShown(name);
    if (name === "plan") {
      const saved = localStorage.getItem(`ai-${state.current.id}`);
      $("#aiOut").innerHTML = saved ? `<p>${mdLite(saved)}</p>` : "";
      refresh(false);
    }
  };
  const prevOpened = window.onProjectOpened;
  window.onProjectOpened = (p) => {
    plan.tasks = [];
    plan.canon = null;
    $("#planBadge").hidden = true;
    if (prevOpened) prevOpened(p);
  };

  window.Plan = { build, plan, taskHtml, wireTasks, doneSet, render };
})();
