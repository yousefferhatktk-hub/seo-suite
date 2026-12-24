/* Google & indexing tab (IndexNow, Search Console) and speed / internal links / schema tab. */
(function () {
  const prevShown = window.onTabShown;
  window.onTabShown = (name) => {
    if (prevShown) prevShown(name);
    if (name === "index") loadIndexTab();
    if (name === "boost") initBoost();
  };
  const link = (u, text) => `<a href="#" data-url="${esc(u)}">${esc(text || u)}</a>`;
  const wire = (root) =>
    root.querySelectorAll("a[data-url]").forEach((a) => (a.onclick = (ev) => {
      ev.preventDefault();
      T.opener.openUrl(a.dataset.url);
    }));
  const lines = (s) => s.split("\n").map((x) => x.trim()).filter(Boolean);
  const site = () => `https://${state.current.domain}/`;
  async function busy(btn, fn) {
    btn.disabled = true;
    try {
      return await fn();
    } finally {
      btn.disabled = false;
    }
  }

  // Results belong to one project: drop them when another one is opened.
  let shownFor = "";
  const prevOpened = window.onProjectOpened;
  window.onProjectOpened = (p) => {
    const key = `${p.id} ${p.domain}`;
    if (shownFor !== key) {
      shownFor = key;
      inInfo = null;
      gscRows = [];
      gscShown = [];
      ["#gscResult", "#gscStatus", "#gscInspectResult", "#psResult", "#ilResult", "#inResult"].forEach((s) => ($(s).innerHTML = ""));
      $("#psUrl").value = $("#ilTarget").value = site();
    }
    if (prevOpened) prevOpened(p);
  };

  // ---------- IndexNow ----------
  let inInfo = null;
  async function loadIndexTab() {
    if (!state.current) return;
    $("#gscSitemap").placeholder = site() + "sitemap.xml";
    $("#inKeyInfo").textContent = t("working");
    inInfo = await call("indexnow_info", { projectId: state.current.id });
    $("#inKeyInfo").innerHTML = inInfo.key_ok
      ? `<span class="tag ok">${esc(t("inKeyOk", { f: "" }))}</span> ${link(inInfo.file_url)}`
      : `<span class="err">${esc(t("inKeyMissing", { f: "" }))}</span> <b>${esc(inInfo.file_name)}</b>`;
    wire($("#inKeyInfo"));
    loadGscAccount();
  }
  $("#inRecheck").onclick = () => busy($("#inRecheck"), loadIndexTab);
  $("#inSaveKey").onclick = async () => {
    if (!inInfo) inInfo = await call("indexnow_info", { projectId: state.current.id });
    const path = await T.dialog.save({ defaultPath: inInfo.file_name, filters: [{ name: "TXT", extensions: ["txt"] }] });
    if (!path) return;
    await call("indexnow_save_keyfile", { path });
    savedToast(path);
  };
  async function sendIndexNow(btn, mode) {
    const urls = mode === "manual" ? lines($("#inUrls").value) : [];
    if (mode === "manual" && !urls.length) return $("#inUrls").focus();
    $("#inResult").textContent = t("working");
    try {
      const r = await busy(btn, () => call("indexnow_submit", { projectId: state.current.id, mode, urls }));
      if (!r.result) $("#inResult").textContent = t("inNothing", { t: r.total });
      else {
        const ok = r.result.status < 300;
        $("#inResult").innerHTML = `<span class="tag ${ok ? "ok" : "bad"}">${esc(t("in_" + r.result.code))}</span> ${ok ? esc(t("inSent", { n: r.result.sent, t: r.total })) : ""}`;
      }
    } catch (e) {
      $("#inResult").textContent = String(e);
    }
  }
  $("#inSendManual").onclick = () => sendIndexNow($("#inSendManual"), "manual");
  $("#inSendChanged").onclick = () => sendIndexNow($("#inSendChanged"), "changed");
  $("#inSendAll").onclick = () => sendIndexNow($("#inSendAll"), "all");

  // ---------- Search Console ----------
  let gscRows = [];
  let gscShown = [];
  async function loadGscAccount() {
    if (!state.settings.gsc_service_account) {
      $("#gscAccount").textContent = t("gscNoSa");
      return;
    }
    try {
      const a = await invoke("gsc_sites", {});
      $("#gscAccount").innerHTML = `${esc(t("gscAccountLine", { e: a.email || "?" }))} · ${t("gscSitesLine")}: ${a.sites.map(esc).join(", ") || "—"}`;
    } catch (e) {
      $("#gscAccount").textContent = String(e);
    }
  }
  const pct = (x) => (x * 100).toFixed(1) + "%";
  const num = (n) => Number(n).toLocaleString(state.lang);
  function renderGsc() {
    const view = $("#gscView").value;
    let rows;
    let hint = "";
    if (view === "pages") {
      const by = {};
      for (const r of gscRows) {
        const p = (by[r.page] = by[r.page] || { page: r.page, clicks: 0, impressions: 0, posw: 0, queries: 0 });
        p.clicks += r.clicks;
        p.impressions += r.impressions;
        p.posw += r.position * r.impressions;
        p.queries++;
      }
      const pages = Object.values(by).sort((a, b) => b.clicks - a.clicks || b.impressions - a.impressions);
      gscShown = [];
      $("#gscResult").innerHTML = `<div class="table-wrap"><table class="res"><thead><tr><th>${t("gscPage")}</th><th>${t("gv_queries")}</th><th>${t("clicks")}</th><th>${t("impressions")}</th><th>${t("ctr")}</th><th>${t("avgPos")}</th></tr></thead><tbody>${pages
        .slice(0, 500)
        .map((p) => `<tr><td class="url">${link(p.page)}</td><td>${p.queries}</td><td>${num(p.clicks)}</td><td>${num(p.impressions)}</td><td>${pct(p.impressions ? p.clicks / p.impressions : 0)}</td><td>${(p.impressions ? p.posw / p.impressions : 0).toFixed(1)}</td></tr>`)
        .join("")}</tbody></table></div>`;
      wire($("#gscResult"));
      return;
    }
    if (view === "striking") {
      rows = gscRows.filter((r) => r.position >= 8 && r.position <= 20 && r.impressions >= 5).sort((a, b) => b.impressions - a.impressions);
      hint = t("gscStrikingHint");
    } else if (view === "ctr") {
      // Expected CTR at top positions is well above 3%; flag those clearly under.
      rows = gscRows.filter((r) => r.position <= 5 && r.impressions >= 20 && r.ctr < 0.03).sort((a, b) => b.impressions - a.impressions);
      hint = t("gscCtrHint");
    } else rows = [...gscRows].sort((a, b) => b.clicks - a.clicks || b.impressions - a.impressions);
    gscShown = rows;
    $("#gscResult").innerHTML = `${hint ? `<p class="muted small">${esc(hint)}</p>` : ""}<div class="table-wrap"><table class="res"><thead><tr><th>${t("gscQuery")}</th><th>${t("gscPage")}</th><th>${t("clicks")}</th><th>${t("impressions")}</th><th>${t("ctr")}</th><th>${t("avgPos")}</th></tr></thead><tbody>${rows
      .slice(0, 1000)
      .map((r) => `<tr><td><b>${esc(r.query)}</b></td><td class="url">${link(r.page)}</td><td>${num(r.clicks)}</td><td>${num(r.impressions)}</td><td>${pct(r.ctr)}</td><td>${r.position.toFixed(1)}</td></tr>`)
      .join("")}</tbody></table></div>`;
    wire($("#gscResult"));
  }
  $("#gscView").onchange = renderGsc;
  $("#gscRun").onclick = () =>
    busy($("#gscRun"), async () => {
      $("#gscStatus").textContent = t("working");
      try {
        const id = state.current.id;
        const r = await call("gsc_performance", { projectId: id, days: +$("#gscDays").value, countryOnly: $("#gscCountry").checked });
        if (!state.current || state.current.id !== id) return;
        gscRows = r;
        $("#gscStatus").textContent = `${gscRows.length} ${t("gv_queries").toLowerCase()}`;
        renderGsc();
      } catch (e) {
        $("#gscStatus").textContent = String(e);
      }
    });
  $("#gscAddKw").onclick = async () => {
    const qs = [...new Set(gscShown.map((r) => r.query))].slice(0, 200);
    if (!qs.length) return;
    const n = await call("add_keywords", { projectId: state.current.id, text: qs.join("\n") });
    toast(t("gscKwAdded", { n }));
  };
  $("#gscSitemapBtn").onclick = () =>
    busy($("#gscSitemapBtn"), async () => {
      const feed = $("#gscSitemap").value.trim() || site() + "sitemap.xml";
      await call("gsc_submit_sitemap", { projectId: state.current.id, feed });
      toast(t("gscSitemapOk"));
    });
  $("#gscInspectBtn").onclick = () =>
    busy($("#gscInspectBtn"), async () => {
      const urls = lines($("#gscInspectUrls").value);
      if (!urls.length) return $("#gscInspectUrls").focus();
      $("#gscInspectStatus").textContent = t("working");
      try {
        const r = await call("gsc_inspect", { projectId: state.current.id, urls });
        $("#gscInspectResult").innerHTML = `<table class="res"><thead><tr><th>URL</th><th>${t("verdict")}</th><th>${t("coverage")}</th><th>${t("lastCrawl")}</th></tr></thead><tbody>${r
          .map((i) => `<tr><td class="url">${link(i.url)}</td>${i.error ? `<td colspan="3" class="err small">${esc(i.error)}</td>` : `<td><span class="tag ${i.verdict === "PASS" ? "ok" : "bad"}">${esc(i.verdict)}</span></td><td class="small">${esc(i.coverage)}</td><td class="small">${i.last_crawl ? fmtDate(i.last_crawl) : "—"}</td>`}</tr>`)
          .join("")}</tbody></table>`;
        wire($("#gscInspectResult"));
      } finally {
        $("#gscInspectStatus").textContent = "";
      }
    });

  // ---------- PageSpeed ----------
  const METRIC = {
    "first-contentful-paint": "FCP", "largest-contentful-paint": "LCP", "total-blocking-time": "TBT", "cumulative-layout-shift": "CLS",
    "speed-index": "Speed Index", "server-response-time": "TTFB",
    LARGEST_CONTENTFUL_PAINT_MS: "LCP", INTERACTION_TO_NEXT_PAINT: "INP", CUMULATIVE_LAYOUT_SHIFT_SCORE: "CLS", FIRST_CONTENTFUL_PAINT_MS: "FCP", EXPERIMENTAL_TIME_TO_FIRST_BYTE: "TTFB",
  };
  const labCls = (s) => (s === "" ? "" : +s >= 0.9 ? "ok" : +s >= 0.5 ? "mid" : "bad");
  const fieldCls = (c) => ({ FAST: "ok", AVERAGE: "mid", SLOW: "bad" })[c] || "";
  function initBoost() {
    if (!state.current) return;
    if (!$("#psUrl").value) $("#psUrl").value = site();
    if (!$("#ilTarget").value) $("#ilTarget").value = site();
    renderSchemaForm();
  }
  $("#psRun").onclick = () =>
    busy($("#psRun"), async () => {
      $("#psStatus").textContent = t("working");
      try {
        const r = await call("pagespeed", { url: $("#psUrl").value, strategy: $("#psStrategy").value });
        const sc = r.score == null ? "—" : r.score;
        const cls = r.score >= 90 ? "ok" : r.score >= 50 ? "mid" : "bad";
        let html = `<div class="tiles"><div class="tile score ${cls}"><small>${t("psScore")}</small><b>${sc}/100</b></div>${r.lab
          .map((m) => `<div class="tile"><small>${METRIC[m.id] || m.id}</small><b class="ps ${labCls(m.rating)}">${esc(m.value)}</b></div>`)
          .join("")}</div><small class="muted">${t("psLab")}</small>`;
        html += `<h4>${t("psField")}</h4>`;
        html += r.field.length
          ? `<div class="tiles">${r.field.map((m) => `<div class="tile"><small>${METRIC[m.id] || m.id}</small><b class="ps ${fieldCls(m.rating)}">${esc(m.value)}</b><small>${esc(t("fc_" + m.rating))}</small></div>`).join("")}</div>`
          : `<p class="muted small">${t("psNoField")}</p>`;
        if (r.opportunities.length)
          html += `<h4>${t("psOpps")}</h4><ul class="opps">${r.opportunities.map(([ti, d]) => `<li>${esc(ti)} <span class="muted small">${esc(d)}</span></li>`).join("")}</ul>`;
        $("#psResult").innerHTML = html;
      } catch (e) {
        $("#psResult").innerHTML = `<p class="warnbox">${esc(String(e))}</p>`;
      } finally {
        $("#psStatus").textContent = "";
      }
    });

  // ---------- internal links ----------
  $("#ilRun").onclick = () =>
    busy($("#ilRun"), async () => {
      const keyword = $("#ilKeyword").value.trim();
      if (!keyword) return $("#ilKeyword").focus();
      $("#ilStatus").textContent = t("working");
      try {
        const r = await call("internal_links", { projectId: state.current.id, keyword, target: $("#ilTarget").value.trim() || site() });
        $("#ilResult").innerHTML = r.length
          ? `<table class="res"><thead><tr><th>${t("gscPage")}</th><th>${t("ilMentions")}</th><th>${t("ilSnippet")}</th></tr></thead><tbody>${r
              .map((s) => `<tr><td class="url">${link(s.url, s.title || s.url)}<div class="muted small">${esc(s.url)}</div></td><td>${s.mentions}</td><td class="small">${esc(s.snippet)}</td></tr>`)
              .join("")}</tbody></table>`
          : `<p class="muted">${t("ilNone")}</p>`;
        wire($("#ilResult"));
      } finally {
        $("#ilStatus").textContent = "";
      }
    });
  T.event.listen("internal-progress", (e) => ($("#ilStatus").textContent = e.payload ? `${t("working")} ${e.payload}` : ""));

  // ---------- schema generator ----------
  const FIELDS = {
    LocalBusiness: ["name", "url", "phone", "street", "city", "postal", "country", "image", "priceRange", "hours", "rating", "reviews"],
    FAQPage: ["faq"],
    Article: ["headline", "url", "author", "date", "image", "desc"],
    Product: ["name", "url", "image", "desc", "brand", "sku", "price", "currency", "rating", "reviews"],
    BreadcrumbList: ["crumbs"],
  };
  const MULTI = new Set(["faq", "crumbs"]);
  const vals = {};
  function defaults() {
    const p = state.current;
    return { name: p ? p.name : "", url: p ? site() : "", country: p ? p.country : "TR", currency: "TRY", city: p ? p.city : "", date: new Date().toISOString().slice(0, 10) };
  }
  function renderSchemaForm() {
    const type = $("#scType").value;
    const d = defaults();
    $("#scForm").innerHTML = FIELDS[type]
      .map((f) => {
        const v = esc(vals[f] ?? d[f] ?? "");
        return MULTI.has(f)
          ? `<label style="grid-column:1/-1"><span>${t("f_" + f)}</span><textarea data-f="${f}" rows="5">${v}</textarea></label>`
          : `<label><span>${t("f_" + f)}</span><input data-f="${f}" value="${v}" /></label>`;
      })
      .join("");
    $("#scForm").querySelectorAll("[data-f]").forEach((el) => (el.oninput = () => {
      vals[el.dataset.f] = el.value;
      buildSchema();
    }));
    buildSchema();
  }
  function rating(v) {
    return v.rating && v.reviews ? { "@type": "AggregateRating", ratingValue: v.rating, reviewCount: v.reviews } : undefined;
  }
  function buildSchema() {
    const type = $("#scType").value;
    const v = {};
    $("#scForm").querySelectorAll("[data-f]").forEach((el) => (v[el.dataset.f] = el.value.trim()));
    let o = { "@context": "https://schema.org", "@type": type };
    if (type === "LocalBusiness") {
      Object.assign(o, {
        name: v.name, url: v.url, telephone: v.phone, image: v.image, priceRange: v.priceRange,
        address: { "@type": "PostalAddress", streetAddress: v.street, addressLocality: v.city, postalCode: v.postal, addressCountry: v.country },
        openingHours: v.hours ? v.hours.split(",").map((s) => s.trim()) : undefined,
        aggregateRating: rating(v),
      });
    } else if (type === "FAQPage") {
      o.mainEntity = lines(v.faq || "").map((l) => {
        const [q, ...a] = l.split("|");
        return { "@type": "Question", name: q.trim(), acceptedAnswer: { "@type": "Answer", text: a.join("|").trim() } };
      });
    } else if (type === "Article") {
      Object.assign(o, { headline: v.headline, mainEntityOfPage: v.url, author: v.author ? { "@type": "Person", name: v.author } : undefined, datePublished: v.date, image: v.image, description: v.desc });
    } else if (type === "Product") {
      Object.assign(o, {
        name: v.name, url: v.url, image: v.image, description: v.desc, sku: v.sku,
        brand: v.brand ? { "@type": "Brand", name: v.brand } : undefined,
        offers: v.price ? { "@type": "Offer", price: v.price, priceCurrency: v.currency || "TRY", availability: "https://schema.org/InStock", url: v.url } : undefined,
        aggregateRating: rating(v),
      });
    } else if (type === "BreadcrumbList") {
      o.itemListElement = lines(v.crumbs || "").map((l, i) => {
        const [name, item] = l.split("|").map((s) => (s || "").trim());
        return { "@type": "ListItem", position: i + 1, name, item };
      });
    }
    // Drop empty values.
    const clean = (x) => {
      if (Array.isArray(x)) return x.map(clean);
      if (x && typeof x === "object") {
        const r = {};
        for (const [k, val] of Object.entries(x)) {
          const c = clean(val);
          if (c === undefined || c === "" || (typeof c === "object" && !Array.isArray(c) && Object.keys(c).length <= 1 && c["@type"])) continue;
          r[k] = c;
        }
        return r;
      }
      return x;
    };
    o = clean(o);
    $("#scOut").textContent = `<script type="application/ld+json">\n${JSON.stringify(o, null, 2)}\n</script>`;
  }
  $("#scType").onchange = renderSchemaForm;
  $("#scCopy").onclick = async () => {
    await navigator.clipboard.writeText($("#scOut").textContent);
    toast(t("copied"));
  };
})();
