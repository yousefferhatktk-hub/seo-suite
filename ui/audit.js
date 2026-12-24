/* Site audit tab. */
(function () {
  const SEV = { error: 0, warning: 1, notice: 2 };
  const issueLabel = (code) => t("iss_" + code);

  function render(at, r) {
    if (!r) {
      $("#auditResult").innerHTML = `<p class="muted">${t("noAudit")}</p>`;
      return;
    }
    const n = (s) => r.issues.filter((i) => i.severity === s).length;
    const scoreCls = r.score >= 80 ? "ok" : r.score >= 50 ? "mid" : "bad";
    let html = `<div class="tiles">
      <div class="tile score ${scoreCls}"><small>${t("healthScore")}</small><b>${r.score}/100</b></div>
      <div class="tile"><small>${t("pagesCrawled")}</small><b>${r.pages.length}</b></div>
      <div class="tile"><small>${t("errorsN")}</small><b class="err">${n("error")}</b></div>
      <div class="tile"><small>${t("warningsN")}</small><b style="color:var(--warn)">${n("warning")}</b></div>
      <div class="tile"><small>${t("noticesN")}</small><b>${n("notice")}</b></div>
    </div>
    <p class="muted small">${esc(r.start_url)} · ${fmtDate(at)}${r.truncated ? " · " + t("truncatedNote") : ""}</p>`;
    // Group by code.
    const groups = {};
    for (const i of r.issues) (groups[i.code] = groups[i.code] || { sev: i.severity, items: [] }).items.push(i);
    const codes = Object.keys(groups).sort((a, b) => SEV[groups[a].sev] - SEV[groups[b].sev] || groups[b].items.length - groups[a].items.length);
    html += codes
      .map((c) => {
        const g = groups[c];
        return `<details class="issue ${g.sev}"><summary><span class="dot"></span>${esc(issueLabel(c))} <span class="muted">(${g.items.length})</span></summary>
          <table class="res"><tbody>${g.items
            .slice(0, 500)
            .map((i) => `<tr><td><a href="#" data-url="${esc(i.url)}">${esc(i.url)}</a></td><td class="muted small">${esc(i.detail)}</td></tr>`)
            .join("")}</tbody></table></details>`;
      })
      .join("");
    $("#auditResult").innerHTML = html;
    $("#auditResult").querySelectorAll("a[data-url]").forEach((a) => (a.onclick = (ev) => {
      ev.preventDefault();
      T.opener.openUrl(a.dataset.url);
    }));
  }

  async function load() {
    if (!state.current) return;
    const id = state.current.id;
    const r = await call("last_audit", { projectId: id });
    if (!state.current || state.current.id !== id) return;
    render(r && r[0], r && r[1]);
  }
  window.onTabShown = (name) => name === "audit" && load();

  $("#auditRunBtn").onclick = async () => {
    $("#auditRunBtn").disabled = true;
    try {
      await call("run_audit", { projectId: state.current.id });
      await load();
    } finally {
      $("#auditRunBtn").disabled = false;
      $("#auditStatus").textContent = "";
    }
  };
  T.event.listen("audit-progress", (e) => ($("#auditStatus").textContent = e.payload ? `${t("working")} ${e.payload}` : ""));

  async function exportAudit(ext) {
    const p = state.current;
    const path = await T.dialog.save({ defaultPath: `${p.domain}-denetim.${ext}`, filters: [{ name: ext.toUpperCase(), extensions: [ext] }] });
    if (!path) return;
    const labels = {};
    for (const k of Object.keys(I18N.tr)) if (k.startsWith("iss_")) labels[k.slice(4)] = t(k);
    await call("export_audit", { projectId: p.id, path, labels, format: ext });
    savedToast(path);
  }
  $("#auditExportXlsx").onclick = () => exportAudit("xlsx");
  $("#auditExportPdf").onclick = () => exportAudit("pdf");
})();
