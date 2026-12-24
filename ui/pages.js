/* Rankings tab: "Pages" view — every internal page with its keywords and positions. */
(function () {
  let rows = [];
  let view = "kw";
  const ENG = { google: "G", bing: "B", yandex: "Y" };
  const link = (u, text) => `<a href="#" data-url="${esc(u)}">${esc(text || u)}</a>`;

  function setView(v) {
    view = v;
    document.querySelectorAll("#rankViewSeg button").forEach((b) => b.classList.toggle("active", b.dataset.view === v));
    $("#rankKwView").hidden = v !== "kw";
    $("#rankPagesView").hidden = v !== "pages";
    if (v === "pages") load(false);
  }
  document.querySelectorAll("#rankViewSeg button").forEach((b) => (b.onclick = () => setView(b.dataset.view)));

  async function load(recrawl) {
    if (!state.current) return;
    $("#pgStatus").textContent = t("working");
    $("#pgRecrawl").disabled = true;
    const id = state.current.id, city = state.city;
    try {
      const r = await call("page_rankings", { projectId: id, recrawl, city: city === "__compare" ? "" : city });
      if (!state.current || state.current.id !== id || state.city !== city) return;
      rows = r;
      render();
    } finally {
      $("#pgRecrawl").disabled = false;
    }
  }

  function rankCls(p) {
    return p <= 3 ? "top3" : p <= 10 ? "top10" : p <= 20 ? "top20" : "";
  }

  function render() {
    const q = $("#pgFilter").value.trim().toLowerCase();
    const show = $("#pgShow").value;
    const list = rows.filter((r) => {
      if (show === "ranking" && r.best == null) return false;
      if (show === "none" && r.best != null) return false;
      if (show === "untracked" && (r.suggested_tracked || !r.suggested)) return false;
      if (!q) return true;
      return (r.url + " " + r.title + " " + r.suggested + " " + r.ranks.map((k) => k.keyword).join(" ")).toLowerCase().includes(q);
    });
    $("#pgStatus").textContent = t("pgCount", { n: rows.length, r: rows.filter((r) => r.best != null).length });
    $("#pgTable thead").innerHTML = `<tr><th>${t("pgPage")}</th><th>${t("pgBest")}</th><th>${t("pgRanks")}</th><th>${t("pgSuggested")}</th></tr>`;
    $("#pgTable tbody").innerHTML = list
      .map((r) => {
        const ranks = r.ranks
          .map((k) => `<span class="rk ${rankCls(k.position)}" title="${esc(k.engine)}">${esc(k.keyword)} <b>${ENG[k.engine] || k.engine} #${k.position}</b></span>`)
          .join(" ");
        const sug = r.suggested
          ? `${esc(r.suggested)} ${r.suggested_tracked ? `<span class="tag ok">✓</span>` : `<button class="btn small pgAdd" data-kw="${esc(r.suggested)}">+ ${t("pgTrack")}</button>`}`
          : "";
        return `<tr class="${r.in_crawl ? "" : "orphan"}">
          <td class="url">${link(r.url, r.title || r.url)}<div class="muted small">${esc(r.url)}${r.in_crawl ? "" : ` · <span class="err">${t("pgOrphan")}</span>`}</div></td>
          <td>${r.best != null ? `<b class="${rankCls(r.best)}">#${r.best}</b>` : `<span class="muted">—</span>`}</td>
          <td class="small">${ranks || "—"}</td>
          <td class="small">${sug}</td></tr>`;
      })
      .join("");
    $("#pgTable").querySelectorAll("a[data-url]").forEach((a) => (a.onclick = (ev) => {
      ev.preventDefault();
      T.opener.openUrl(a.dataset.url);
    }));
    $("#pgTable").querySelectorAll(".pgAdd").forEach((b) => (b.onclick = () => track([b.dataset.kw])));
  }

  async function track(kws) {
    kws = [...new Set(kws.filter(Boolean))];
    if (!kws.length) return toast(t("pgNothing"));
    await call("add_keywords", { projectId: state.current.id, text: kws.join("\n") });
    await refreshTable();
    const want = new Set(kws.map((k) => k.toLocaleLowerCase(state.lang)));
    const ids = state.rows.filter((r) => want.has(r.keyword.toLocaleLowerCase(state.lang))).map((r) => r.id);
    if (ids.length) {
      try {
        await startScan(ids);
      } catch (_) {}
    }
    toast(t("pgAdded", { n: kws.length }), 6000);
    await load(false);
  }

  $("#pgFilter").oninput = render;
  $("#pgShow").onchange = render;
  $("#pgRecrawl").onclick = () => load(true);
  $("#pgTrackAll").onclick = () => track(rows.filter((r) => !r.suggested_tracked && r.suggested).map((r) => r.suggested).slice(0, 100));
  T.event.listen("pages-progress", (e) => ($("#pgStatus").textContent = e.payload ? `${t("working")} ${e.payload}` : ""));

  // Refresh the pages view whenever the keyword table refreshes (e.g. after a scan).
  const origRefresh = window.refreshTable;
  window.refreshTable = async function () {
    await origRefresh();
    if (view === "pages" && !$("#rankPagesView").hidden) load(false);
  };
  const prevOpened = window.onProjectOpened;
  window.onProjectOpened = (p) => {
    if (prevOpened) prevOpened(p);
    rows = [];
    if (view === "pages") load(false);
  };
})();
