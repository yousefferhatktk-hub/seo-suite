/* Keyword research, backlink analysis and own-backlink monitor tabs. */
(function () {
  const kw = { ideas: [], selected: new Set() };
  const linkSel = new Set();
  const fmtNum = (n) => (n == null ? "—" : Number(n).toLocaleString(state.lang));

  // ---------- tabs ----------
  function showTab(name) {
    document.querySelectorAll(".ptabs button").forEach((b) => b.classList.toggle("active", b.dataset.tab === name));
    document.querySelectorAll(".tabpane").forEach((p) => (p.hidden = p.id !== "tab-" + name));
    $("#projectView").dataset.tab = name;
    const b = document.querySelector(`.ptabs button[data-tab="${name}"] span`);
    $("#tabTitle").textContent = b ? b.textContent : "";
    if (name === "links") loadLinks();
    if (window.onTabShown) window.onTabShown(name);
  }
  document.querySelectorAll(".ptabs button").forEach((b) => (b.onclick = () => showTab(b.dataset.tab)));

  window.onProjectOpened = (p) => {
    const sel = $("#blTarget");
    sel.innerHTML = [p.domain, ...p.competitors].map((d) => `<option>${esc(d)}</option>`).join("");
    $("#blResult").innerHTML = "";
    kw.ideas = [];
    kw.selected.clear();
    linkSel.clear(); // never delete links ticked in another project
    renderIdeas();
    const active = document.querySelector(".ptabs button.active");
    if (active && active.dataset.tab === "links") loadLinks();
    if (active && window.onTabShown) window.onTabShown(active.dataset.tab);
  };

  // ---------- keyword research ----------
  function sparkline(vals) {
    if (!vals || vals.length < 2) return "";
    const max = Math.max(...vals, 1), W = 80, H = 22;
    const pts = vals.map((v, i) => `${((i * W) / (vals.length - 1)).toFixed(1)},${(H - 2 - (v * (H - 4)) / max).toFixed(1)}`).join(" ");
    return `<svg class="spark" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}"><polyline points="${pts}"/></svg>`;
  }

  function renderIdeas() {
    const q = $("#kwFilter").value.trim().toLowerCase();
    const list = kw.ideas.filter((i) => !q || i.keyword.includes(q));
    $("#kwCount").textContent = kw.ideas.length ? `${list.length} ${t("results")}` : "";
    $("#kwResTable thead").innerHTML = kw.ideas.length
      ? `<tr><th class="cb"><input type="checkbox" id="kwSelAll"></th><th>${t("keyword")}</th><th>${t("volume")}</th><th>${t("cpc")}</th><th>${t("competition")}</th><th>${t("difficulty")}</th><th>${t("yandexVol")}</th><th>${t("trend")}</th><th>${t("sources")}</th></tr>`
      : "";
    $("#kwResTable tbody").innerHTML = list
      .map(
        (i) => `<tr><td class="cb"><input type="checkbox" data-k="${esc(i.keyword)}" ${kw.selected.has(i.keyword) ? "checked" : ""}></td>
        <td class="kw">${esc(i.keyword)}</td><td>${fmtNum(i.volume)}</td><td>${i.cpc == null ? "—" : i.cpc.toFixed(2)}</td>
        <td>${esc(i.competition || "—")}</td><td>${i.difficulty == null ? "—" : `<span class="kd" style="--kd:${i.difficulty}">${i.difficulty}</span>`}</td>
        <td>${fmtNum(i.yandex_count)}</td><td>${sparkline(i.trend)}</td><td class="muted small">${esc(i.sources.join(", "))}</td></tr>`
      )
      .join("");
    const all = $("#kwSelAll");
    if (all)
      all.onchange = () => {
        list.forEach((i) => (all.checked ? kw.selected.add(i.keyword) : kw.selected.delete(i.keyword)));
        renderIdeas();
      };
    document.querySelectorAll("#kwResTable tbody input").forEach(
      (cb) => (cb.onchange = () => (cb.checked ? kw.selected.add(cb.dataset.k) : kw.selected.delete(cb.dataset.k)))
    );
  }

  $("#kwRunBtn").onclick = async () => {
    const seed = $("#kwSeed").value.trim();
    if (!seed || !state.current) return;
    const p = state.current;
    const req = {
      seed,
      country: p.country,
      language: p.language,
      suggestEngines: [...document.querySelectorAll(".kwEng:checked")].map((c) => c.value),
      expand: $("#kwExpand").checked,
      dfsIdeas: $("#kwDfsIdeas").checked,
      dfsMetrics: $("#kwDfsMetrics").checked,
      wordstat: $("#kwWordstat").checked,
    };
    $("#kwRunBtn").disabled = true;
    $("#kwStatus").textContent = t("working");
    try {
      const r = await call("keyword_research", { req });
      if (!state.current || state.current.id !== p.id) {
        $("#kwStatus").textContent = "";
        return;
      }
      kw.ideas = r.ideas;
      kw.selected.clear();
      $("#kwStatus").textContent = r.warnings.join(" · ");
      renderIdeas();
    } catch {
      $("#kwStatus").textContent = "";
    } finally {
      $("#kwRunBtn").disabled = false;
    }
  };
  $("#kwSeed").onkeydown = (e) => e.key === "Enter" && $("#kwRunBtn").click();
  $("#kwFilter").oninput = renderIdeas;
  $("#kwCopyBtn").onclick = async () => {
    const rows = (kw.selected.size ? kw.ideas.filter((i) => kw.selected.has(i.keyword)) : kw.ideas).map((i) =>
      [i.keyword, i.volume ?? "", i.cpc ?? "", i.competition ?? "", i.difficulty ?? "", i.yandex_count ?? ""].join("\t")
    );
    await navigator.clipboard.writeText(["keyword\tvolume\tcpc\tcompetition\tdifficulty\tyandex", ...rows].join("\n"));
    toast(t("copied"));
  };
  $("#kwToProjectBtn").onclick = async () => {
    if (!kw.selected.size) return toast(t("selectFirst"));
    const n = await call("add_keywords", { projectId: state.current.id, text: [...kw.selected].join("\n") });
    toast(t("added", { n }));
    await refreshTable();
  };
  T.event.listen("kw-progress", (e) => {
    if (e.payload) $("#kwStatus").textContent = `${t("working")} ${e.payload}`;
  });

  // ---------- backlink analysis ----------
  $("#blKind").onchange = () => {
    const k = $("#blKind").value;
    $("#blStatus").hidden = k !== "backlinks";
    $("#blOnePerDomain").parentElement.hidden = k !== "backlinks";
    $("#blTarget").parentElement.hidden = k === "gap";
  };
  $("#blKind").onchange();

  const link = (u) => `<a href="#" data-url="${esc(u)}">${esc(u)}</a>`;
  const day = (s) => (s ? String(s).slice(0, 10) : "—");
  function table(cols, rows) {
    if (!rows.length) return `<p class="muted">${t("none")}</p>`;
    return `<div class="table-wrap"><table class="res"><thead><tr>${cols.map((c) => `<th>${c[0]}</th>`).join("")}</tr></thead><tbody>${rows
      .map((r) => `<tr>${cols.map((c) => `<td>${c[1](r)}</td>`).join("")}</tr>`)
      .join("")}</tbody></table></div>`;
  }

  $("#blRunBtn").onclick = async () => {
    const p = state.current;
    const kind = $("#blKind").value;
    const req = {
      kind,
      target: kind === "gap" ? p.domain : $("#blTarget").value,
      status: $("#blStatus").value,
      onePerDomain: $("#blOnePerDomain").checked,
      competitors: p.competitors,
      limit: 300,
    };
    $("#blRunBtn").disabled = true;
    $("#blStatusText").textContent = t("working");
    let r;
    try {
      r = await call("backlinks_query", { req });
    } catch {
      $("#blStatusText").textContent = "";
      $("#blRunBtn").disabled = false;
      return;
    }
    $("#blRunBtn").disabled = false;
    $("#blStatusText").textContent = r && r.total_count != null ? `${fmtNum(r.total_count)} ${t("results")}` : "";
    const items = (r && r.items) || [];
    let html = "";
    if (kind === "summary") {
      const tiles = [
        [t("rank"), r.rank], [t("backlinks"), r.backlinks], [t("refDomains"), r.referring_domains],
        [t("brokenBl"), r.broken_backlinks], [t("spam"), r.backlinks_spam_score], [t("firstSeen"), day(r.first_seen)],
      ];
      html = `<div class="tiles">${tiles.map(([k, v]) => `<div class="tile"><small>${k}</small><b>${typeof v === "number" ? fmtNum(v) : esc(v ?? "—")}</b></div>`).join("")}</div>`;
      const attrs = r.referring_links_attributes || {};
      if (Object.keys(attrs).length) html += `<p class="muted">rel: ${Object.entries(attrs).map(([k, v]) => `${esc(k)} ${fmtNum(v)}`).join(" · ")}</p>`;
    } else if (kind === "backlinks") {
      html = table(
        [
          [t("from"), (x) => link(x.url_from)],
          [t("anchor"), (x) => esc(x.anchor || (x.item_type !== "anchor" ? `[${x.item_type}]` : ""))],
          ["", (x) => (x.dofollow ? `<span class="tag ok">dofollow</span>` : `<span class="tag">nofollow</span>`)],
          [t("to"), (x) => link(x.url_to)],
          [t("rank"), (x) => fmtNum(x.domain_from_rank)],
          [t("firstSeen"), (x) => day(x.first_seen)],
        ],
        items
      );
    } else if (kind === "referring_domains") {
      html = table(
        [
          [t("site"), (x) => esc(x.domain)],
          [t("rank"), (x) => fmtNum(x.rank)],
          [t("backlinks"), (x) => fmtNum(x.backlinks)],
          [t("spam"), (x) => fmtNum(x.backlinks_spam_score)],
          [t("firstSeen"), (x) => day(x.first_seen)],
        ],
        items
      );
    } else if (kind === "anchors") {
      html = table(
        [
          [t("anchor"), (x) => esc(x.anchor || "—")],
          [t("backlinks"), (x) => fmtNum(x.backlinks)],
          [t("refDomains"), (x) => fmtNum(x.referring_domains)],
          [t("firstSeen"), (x) => day(x.first_seen)],
        ],
        items
      );
    } else {
      html = table(
        [
          [t("site"), (x) => esc(x.domain)],
          [t("linksTo"), (x) => x.linked.map((k) => esc(p.competitors[+k - 1] || k)).join(", ")],
          [t("rank"), (x) => fmtNum(x.rank)],
          [t("backlinks"), (x) => fmtNum(x.backlinks)],
        ],
        items
      );
    }
    $("#blResult").innerHTML = html;
    wireLinks($("#blResult"));
  };

  function wireLinks(root) {
    root.querySelectorAll("a[data-url]").forEach((a) => (a.onclick = (ev) => {
      ev.preventDefault();
      T.opener.openUrl(a.dataset.url);
    }));
  }

  // ---------- own backlink monitor ----------
  async function loadLinks() {
    if (!state.current) return;
    const id = state.current.id;
    const rows = await call("own_links_list", { projectId: id });
    if (!state.current || state.current.id !== id) return;
    const known = new Set(rows.map((r) => r.id));
    for (const x of [...linkSel]) if (!known.has(x)) linkSel.delete(x);
    $("#linksTable thead").innerHTML = rows.length
      ? `<tr><th class="cb"></th><th>${t("linkPage")}</th><th>${t("status")}</th><th></th><th>${t("anchor")}</th><th>HTTP</th><th>${t("lastCheck")}</th></tr>`
      : "";
    $("#linksTable tbody").innerHTML = rows
      .map((r) => {
        const c = r.last;
        let st = `<span class="muted">${t("notScanned")}</span>`, rel = "", anchor = "", http = "";
        if (c) {
          st = c.found ? `<span class="tag ok">${t("present")}</span>` : `<span class="tag bad">${r.lost_since_previous ? t("lostNow") : t("missing")}</span>`;
          rel = c.found ? (c.dofollow ? `<span class="tag ok">dofollow</span>` : `<span class="tag">${esc(c.rel || "nofollow")}</span>`) : "";
          anchor = esc(c.anchor);
          http = c.error ? `<span class="err" title="${esc(c.error)}">${esc(c.http_status ?? "!")}</span>` : esc(c.http_status ?? "");
        }
        return `<tr><td class="cb"><input type="checkbox" data-id="${r.id}" ${linkSel.has(r.id) ? "checked" : ""}></td><td>${link(r.source_url)}</td><td>${st}</td><td>${rel}</td><td>${anchor}</td><td>${http}</td><td class="muted">${r.checked_at ? fmtDate(r.checked_at) : "—"}</td></tr>`;
      })
      .join("");
    document.querySelectorAll("#linksTable tbody input").forEach(
      (cb) => (cb.onchange = () => (cb.checked ? linkSel.add(+cb.dataset.id) : linkSel.delete(+cb.dataset.id)))
    );
    wireLinks($("#linksTable"));
  }
  $("#linksAddBtn").onclick = async () => {
    const n = await call("own_links_add", { projectId: state.current.id, text: $("#linksText").value });
    $("#linksText").value = "";
    toast(t("added", { n }));
    loadLinks();
  };
  $("#linksDelBtn").onclick = async () => {
    if (!linkSel.size) return toast(t("selectFirst"));
    if (!(await T.dialog.confirm(`${linkSel.size} × ${t("confirmDelete")}`, { kind: "warning" }))) return;
    await call("own_links_delete", { ids: [...linkSel] });
    linkSel.clear();
    loadLinks();
  };
  $("#linksCheckBtn").onclick = async () => {
    $("#linksCheckBtn").disabled = true;
    try {
      const missing = await call("own_links_check", { projectId: state.current.id });
      $("#linksStatus").textContent = missing ? `${missing} × ${t("missing")}` : "";
    } finally {
      $("#linksCheckBtn").disabled = false;
      loadLinks();
    }
  };
  T.event.listen("links-progress", (e) => ($("#linksStatus").textContent = e.payload ? `${t("working")} ${e.payload}` : ""));
})();
