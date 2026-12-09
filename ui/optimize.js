/* On-page SEO optimisation and link prospect tabs. */
(function () {
  const prevShown = window.onTabShown;
  window.onTabShown = (name) => {
    if (prevShown) prevShown(name);
    if (name === "onpage") fillKeywords();
    if (name === "prospects") loadProspects();
  };
  const openLink = (root) =>
    root.querySelectorAll("a[data-url]").forEach((a) => (a.onclick = (ev) => {
      ev.preventDefault();
      T.opener.openUrl(a.dataset.url);
    }));
  const link = (u, text) => `<a href="#" data-url="${esc(u)}">${esc(text || u)}</a>`;

  // ---------- on-page ----------
  function fillKeywords() {
    $("#opKwList").innerHTML = (state.rows || []).map((r) => `<option value="${esc(r.keyword)}">`).join("");
  }

  const ICON = { pass: "✓", warn: "!", fail: "✗" };
  function renderAnalysis(a) {
    const scoreCls = a.score >= 80 ? "ok" : a.score >= 50 ? "mid" : "bad";
    const b = a.benchmark;
    let html = `<div class="tiles">
      <div class="tile score ${scoreCls}"><small>${t("opScore")}</small><b>${a.score}/100</b></div>
      <div class="tile"><small>${t("opWords")}</small><b>${a.page.words}</b>${b.pages ? `<small>${t("opMedian")}: ${b.words_median}</small>` : ""}</div>
      <div class="tile"><small>${t("opCompetitors")}</small><b>${b.pages}</b></div>
      <div class="tile"><small>${t("opDensity")}</small><b>${a.page.density.toFixed(1)}%</b></div>
      <div class="tile"><small>${t("opMs")}</small><b>${a.page.ms} ms</b></div>
    </div>
    <p class="muted small">${link(a.page.url)} · «${esc(a.keyword)}»</p>`;
    if (a.note) html += `<p class="warnbox">${a.note === "no_serp" ? t("opNoSerp") : esc(a.note)}</p>`;
    // Failures first, then warnings, then passes.
    const order = { fail: 0, warn: 1, pass: 2 };
    const checks = [...a.checks].sort((x, y) => order[x.status] - order[y.status]);
    html += `<div class="card"><h3>${t("opChecks")}</h3><table class="res checks"><tbody>${checks
      .map((c) => `<tr class="ck ${c.status}"><td class="ic">${ICON[c.status]}</td><td>${esc(t("ck_" + c.code))}</td><td class="muted small">${esc(c.value)}</td></tr>`)
      .join("")}</tbody></table></div>`;
    if (a.missing_terms.length) {
      html += `<div class="card"><h3>${t("opMissing")} <small class="muted">${t("opMissingHint")}</small></h3><div class="terms">${a.missing_terms
        .map(([term, n]) => `<span class="tag">${esc(term)} <b>${n}</b></span>`)
        .join(" ")}</div></div>`;
    }
    if (a.competitors.length) {
      const yn = (v) => (v ? `<span class="tag ok">✓</span>` : `<span class="tag bad">✗</span>`);
      html += `<div class="card"><h3>${t("opCompTable")}</h3><div class="table-wrap"><table class="res"><thead><tr>
        <th>#</th><th>URL</th><th>${t("opWords")}</th><th>H2</th><th>«kw»</th><th>${t("opTitle")}</th><th>H1</th><th>Schema</th><th>${t("opMs")}</th></tr></thead><tbody>`;
      const rows = [a.page, ...a.competitors];
      rows.forEach((c, i) => {
        const me = i === 0;
        html += `<tr class="${me ? "me" : ""}"><td>${me ? "★" : i}</td><td class="url">${link(c.url)}</td>`;
        if (c.error) html += `<td colspan="7" class="err small">${esc(c.error)}</td>`;
        else
          html += `<td>${c.words}</td><td>${c.h2.length}</td><td>${c.keyword_count}</td><td>${yn(c.kw_in_title)}</td><td>${yn(c.kw_in_h1)}</td>
            <td class="small">${esc(c.schema_types.join(", "))}</td><td>${c.ms}</td>`;
        html += `</tr>`;
      });
      html += `</tbody></table></div></div>`;
    }
    $("#opResult").innerHTML = html;
    openLink($("#opResult"));
  }

  $("#opRunBtn").onclick = async () => {
    const keyword = $("#opKeyword").value.trim();
    if (!keyword) return $("#opKeyword").focus();
    $("#opRunBtn").disabled = true;
    $("#opStatus").textContent = t("working");
    try {
      const a = await call("analyze_page", { projectId: state.current.id, keyword, url: $("#opUrl").value.trim() });
      renderAnalysis(a);
    } finally {
      $("#opRunBtn").disabled = false;
      $("#opStatus").textContent = "";
    }
  };
  T.event.listen("onpage-progress", (e) => ($("#opStatus").textContent = `${t("working")} ${e.payload}`));

  // ---------- prospects ----------
  let prospects = [];
  const STATUSES = ["new", "contacted", "won", "rejected"];

  async function loadProspects() {
    if (!state.current) return;
    prospects = await call("list_prospects", { projectId: state.current.id });
    renderProspects();
  }

  function renderProspects() {
    const q = $("#prFilter").value.trim().toLowerCase();
    const st = $("#prStatusFilter").value;
    const list = prospects.filter((p) => (!st || p.status === st) && (!q || (p.domain + " " + p.title + " " + p.topic).toLowerCase().includes(q)));
    $("#prTable thead").innerHTML = `<tr><th>${t("prSite")}</th><th>${t("prKinds")}</th><th>${t("prContact")}</th><th>${t("prSignals")}</th><th>${t("prStatusCol")}</th><th>${t("prNote")}</th><th></th></tr>`;
    if (!prospects.length) {
      $("#prTable tbody").innerHTML = `<tr><td colspan="7" class="muted">${t("prEmpty")}</td></tr>`;
      return;
    }
    $("#prTable tbody").innerHTML = list
      .map((p) => {
        const contact = [p.contact_url ? link(p.contact_url, "📄") : "", ...(p.emails || []).map((m) => link("mailto:" + m, m))].filter(Boolean).join(" ");
        const sig = [p.links_to_us ? `<span class="tag ok">${t("prLinksUs")}</span>` : "", ...(p.links_to_competitors || []).map((c) => `<span class="tag" title="${t("prLinksComp")}">→ ${esc(c)}</span>`)].join(" ");
        return `<tr data-id="${p.id}">
          <td><b>${esc(p.domain)}</b><br>${link(p.url, p.title || p.url)}<div class="muted small">${esc(p.topic)} · #${p.best_position}</div></td>
          <td class="small">${(p.kinds || []).map((k) => esc(t("pk_" + k))).join(", ")}</td>
          <td class="small">${contact || "—"}</td>
          <td class="small">${sig}</td>
          <td><select class="prSt">${STATUSES.map((s) => `<option value="${s}" ${s === p.status ? "selected" : ""}>${t("ps_" + s)}</option>`).join("")}</select></td>
          <td><input class="prNote" value="${esc(p.note || "")}" /></td>
          <td><button class="btn small danger-ghost prDel">✕</button></td></tr>`;
      })
      .join("");
    openLink($("#prTable"));
    $("#prTable tbody").querySelectorAll("tr[data-id]").forEach((tr) => {
      const id = Number(tr.dataset.id);
      const p = prospects.find((x) => x.id === id);
      const save = async () => {
        p.status = tr.querySelector(".prSt").value;
        p.note = tr.querySelector(".prNote").value;
        await call("update_prospect", { id, status: p.status, note: p.note });
        if (p.status === "won") toast(t("prWonHint"), 6000);
      };
      tr.querySelector(".prSt").onchange = save;
      tr.querySelector(".prNote").onchange = save;
      tr.querySelector(".prDel").onclick = async () => {
        await call("delete_prospect", { id });
        prospects = prospects.filter((x) => x.id !== id);
        renderProspects();
      };
    });
  }
  $("#prFilter").oninput = renderProspects;
  $("#prStatusFilter").onchange = renderProspects;

  $("#prRunBtn").onclick = async () => {
    const topic = $("#prTopic").value.trim();
    const kinds = [...document.querySelectorAll("input[name=prKind]:checked")].map((c) => c.value);
    if (!topic) return $("#prTopic").focus();
    $("#prRunBtn").disabled = true;
    $("#prStopBtn").hidden = false;
    try {
      const r = await call("find_prospects", { projectId: state.current.id, topic, kinds });
      toast(t("prDone", { n: r.found, a: r.added }) + (r.errors.length ? ` · ${t("error")}: ${r.errors[0]}` : ""), 8000);
      await loadProspects();
    } finally {
      $("#prRunBtn").disabled = false;
      $("#prStopBtn").hidden = true;
      $("#prStatus").textContent = "";
    }
  };
  $("#prStopBtn").onclick = () => call("cancel_scan");
  T.event.listen("prospect-progress", (e) => ($("#prStatus").textContent = e.payload ? `${t("working")} ${e.payload}` : ""));

  $("#prExportBtn").onclick = async () => {
    const path = await T.dialog.save({ defaultPath: `${state.current.domain}-link-firsatlari.csv`, filters: [{ name: "CSV", extensions: ["csv"] }] });
    if (!path) return;
    const cell = (v) => `"${String(v ?? "").replace(/"/g, '""')}"`;
    const rows = [["domain", "url", "title", "topic", "kinds", "contact", "emails", "status", "note"]].concat(
      prospects.map((p) => [p.domain, p.url, p.title, p.topic, (p.kinds || []).join(" "), p.contact_url, (p.emails || []).join(" "), p.status, p.note])
    );
    await call("write_text_file", { path, content: "﻿" + rows.map((r) => r.map(cell).join(";")).join("\r\n") });
    toast(t("exported", { p: path }), 6000);
  };
})();
