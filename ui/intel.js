/* Site intelligence tab: one report per domain (own site or competitors) and a comparison table. */
(function () {
  const GROUPS = ["reputation", "exposure", "https", "headers", "speed", "dns", "domain", "subdomains", "tech"];
  const ORDER = { bad: 0, warn: 1, info: 2, skip: 3, ok: 4 };
  const cache = {}; // domain -> report

  const dot = (st) => `<span class="st st-${st}" title="${esc(t("st_" + st))}"></span>`;
  const gradeCls = (g) => (g === "A" || g === "B" ? "g-good" : g === "C" ? "g-mid" : "g-bad");
  const copyBtn = (text) => `<button class="btn small ghost copy" data-copy="${esc(text)}">${t("planCopy")}</button>`;
  function wireCopy(root) {
    root.querySelectorAll("button.copy").forEach((b) => (b.onclick = async () => {
      await navigator.clipboard.writeText(b.dataset.copy);
      toast(t("copied"));
    }));
    root.querySelectorAll("a[data-url]").forEach((a) => (a.onclick = (ev) => {
      ev.preventDefault();
      T.opener.openUrl(a.dataset.url);
    }));
  }

  function domains() {
    const p = state.current;
    return p ? [p.domain, ...p.competitors] : [];
  }

  async function scan(domain) {
    const r = await call("intel_scan", { projectId: state.current.id, domain });
    cache[r.domain] = r;
    return r;
  }

  async function last(domain) {
    if (cache[domain]) return cache[domain];
    const r = await call("intel_last", { domain });
    if (r) cache[domain] = r;
    return r;
  }

  function checkRow(c) {
    const fix = c.fix
      ? `<details class="fix"><summary>${t("inFix")}</summary><div class="fix-box"><pre class="mono">${esc(c.fix)}</pre>${copyBtn(c.fix)}</div></details>`
      : "";
    return `<div class="chk-row st-row-${c.status}">
      ${dot(c.status)}
      <div class="chk-main"><b>${esc(t("ic_" + c.code))}</b><div class="muted small">${esc(t("icd_" + c.code))}</div>${fix}</div>
      <div class="chk-val mono">${esc(c.value).replace(/\n/g, "<br>")}</div>
    </div>`;
  }

  function sparkline(points) {
    if (points.length < 2) return "";
    const w = 160, h = 34, n = points.length;
    const xs = (i) => (i / (n - 1)) * (w - 8) + 4;
    const ys = (v) => h - 4 - (v / 100) * (h - 8);
    const d = points.map((p, i) => `${i ? "L" : "M"}${xs(i).toFixed(1)},${ys(p[1]).toFixed(1)}`).join("");
    const lastP = points[n - 1];
    return `<svg class="spark" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" role="img" aria-label="${esc(t("inHistory"))}">
      <path d="${d}" fill="none" stroke="var(--primary)" stroke-width="2" stroke-linejoin="round"/>
      <circle cx="${xs(n - 1)}" cy="${ys(lastP[1])}" r="4" fill="var(--primary)" stroke="var(--panel)" stroke-width="2"><title>${esc(lastP[0])}: ${lastP[1]}</title></circle>
    </svg>`;
  }

  async function render(r) {
    const box = $("#inResult");
    if (!r) {
      box.innerHTML = `<div class="empty small">${t("inNever")}</div>`;
      return;
    }
    const hist = await call("intel_history", { domain: r.domain }).catch(() => []);
    const ssl = r.ssl || {};
    const w = r.whois || {};
    const counts = { bad: 0, warn: 0, ok: 0 };
    r.checks.forEach((c) => (counts[c.status] = (counts[c.status] || 0) + 1));
    const facts = [
      [t("inIP"), esc(r.ip || "—")],
      [t("inServer"), esc(r.http.server || "—")],
      [t("inTranco"), r.tranco ? `#${r.tranco.toLocaleString()}${r.tranco_change ? ` <span class="${r.tranco_change < 0 ? "lenok" : "lenbad"}">${r.tranco_change < 0 ? "▲" : "▼"}${Math.abs(r.tranco_change)}</span>` : ""}` : "—"],
      [t("inAge"), w.age_days != null ? `${(w.age_days / 365.25).toFixed(1)} ${t("years")}` : "—"],
      [t("inRegistrar"), esc(w.registrar || "—")],
      [t("inExpires"), w.expires ? `${esc(w.expires.slice(0, 10))} <span class="muted">(${w.expires_in_days} ${t("daysLeft")})</span>` : "—"],
      [t("inSsl"), ssl.valid ? `${esc(ssl.not_after)} <span class="muted">(${ssl.days_left} ${t("daysLeft")})</span>` : `<span class="lenbad">✕</span>`],
      [t("inArchive"), esc(r.first_archived || "—")],
    ];
    let html = `<div class="intel-head card">
      <div class="grade ${gradeCls(r.grade)}"><b>${r.grade}</b><span>${r.score}/100</span></div>
      <div class="intel-facts">
        <div class="intel-title"><h2>${esc(r.domain)}</h2><span class="muted small">${esc(r.at)}</span>
          <span class="pill bad">${counts.bad} ${t("st_bad")}</span><span class="pill warn">${counts.warn || 0} ${t("st_warn")}</span><span class="pill ok">${counts.ok || 0} ${t("st_ok")}</span></div>
        <div class="facts">${facts.map(([k, v]) => `<div><small>${k}</small><span>${v}</span></div>`).join("")}</div>
        ${r.tech.length ? `<div class="chips"><small class="muted">${t("inTech")}:</small> ${r.tech.map((x) => `<span class="chip">${esc(x)}</span>`).join("")}</div>` : ""}
      </div>
      <div class="intel-hist">${hist.length > 1 ? `<small class="muted">${t("inHistory")}</small>${sparkline(hist)}` : ""}</div>
    </div>`;

    for (const g of GROUPS) {
      const list = r.checks.filter((c) => c.group === g).sort((a, b) => ORDER[a.status] - ORDER[b.status]);
      if (!list.length) continue;
      const worst = list[0].status;
      html += `<details class="card grp" ${worst === "bad" || worst === "warn" ? "open" : ""}>
        <summary>${dot(worst)}<h3>${t("grp_" + g)}</h3><span class="muted small">${list.length}</span></summary>
        ${list.map(checkRow).join("")}
        ${g === "subdomains" && r.subdomains.length ? subsTable(r.subdomains) : ""}
        ${g === "dns" ? dnsTable(r.dns) : ""}
      </details>`;
    }
    if (r.notes.length) html += `<div class="muted small notes"><b>${t("inNotes")}:</b> ${r.notes.map(esc).join(" · ")}</div>`;
    box.innerHTML = html;
    wireCopy(box);
  }

  function subsTable(subs) {
    return `<details class="sub-list"><summary class="small">${t("inSubs")} (${subs.length})</summary><table class="res"><tbody>${subs
      .map((s) => `<tr class="${s.dangling ? "row-bad" : ""}"><td><a href="#" data-url="https://${esc(s.name)}">${esc(s.name)}</a></td><td class="mono muted">${esc(s.cname)}</td><td>${s.dangling ? dot("bad") : ""}</td></tr>`)
      .join("")}</tbody></table></details>`;
  }

  function dnsTable(d) {
    const rows = [["A", d.a], ["AAAA", d.aaaa], ["NS", d.ns], ["MX", d.mx], ["TXT", d.txt], ["CAA", d.caa], ["DMARC", d.dmarc ? [d.dmarc] : []]].filter((x) => x[1].length);
    if (!rows.length) return "";
    return `<details class="sub-list"><summary class="small">${t("inDnsRecords")}</summary><table class="res"><tbody>${rows
      .map(([k, v]) => `<tr><td class="small"><b>${k}</b></td><td class="mono">${v.map(esc).join("<br>")}</td></tr>`)
      .join("")}</tbody></table></details>`;
  }

  async function compare() {
    const ds = domains();
    $("#inStatus").textContent = t("inWorking");
    $("#inCompare").disabled = true;
    try {
      const reps = await Promise.all(ds.map((d) => last(d).then((r) => r || scan(d))));
      const rows = [
        [t("inScore"), (r) => r.score, "max"],
        [t("inTranco"), (r) => r.tranco || null, "min"],
        [t("inAge"), (r) => (r.whois && r.whois.age_days != null ? +(r.whois.age_days / 365.25).toFixed(1) : null), "max"],
        [t("inSsl"), (r) => (r.ssl && r.ssl.valid ? r.ssl.days_left : null), "max"],
        [t("ic_ttfb"), (r) => (r.http.error ? null : r.http.ms), "min"],
        [t("ic_hsts"), (r) => st(r, "hsts"), null],
        [t("ic_spf"), (r) => st(r, "spf") || st(r, "spf_open"), null],
        [t("ic_dmarc"), (r) => st(r, "dmarc") || st(r, "dmarc_none"), null],
        [t("ic_compression"), (r) => st(r, "compression"), null],
        [t("ic_safebrowsing"), (r) => st(r, "safebrowsing"), null],
        [t("inSubs"), (r) => r.subdomains.length, null],
        [t("inTech"), (r) => r.tech.slice(0, 6).join(", "), null],
      ];
      let html = `<div class="card"><h3>${t("inCompareTitle")}</h3><div class="tbl-wrap"><table class="res cmp"><thead><tr><th></th>${reps
        .map((r, i) => `<th>${esc(r.domain)}${i === 0 ? ` <span class="muted small">(${t("compYou")})</span>` : ""}</th>`)
        .join("")}</tr></thead><tbody>`;
      for (const [label, f, best] of rows) {
        const vals = reps.map(f);
        const nums = vals.filter((v) => typeof v === "number");
        const target = best && nums.length > 1 ? (best === "max" ? Math.max(...nums) : Math.min(...nums)) : null;
        html += `<tr><td>${esc(label)}</td>${vals
          .map((v) => {
            if (v == null) return "<td class='muted'>—</td>";
            if (typeof v === "string" && ORDER[v] != null) return `<td>${dot(v)} ${t("st_" + v)}</td>`;
            return `<td class="${v === target ? "best" : ""}">${esc(String(v))}</td>`;
          })
          .join("")}</tr>`;
      }
      html += "</tbody></table></div></div>";
      $("#inResult").innerHTML = html;
      $("#inStatus").textContent = "";
    } catch (e) {
      $("#inStatus").textContent = String(e);
    } finally {
      $("#inCompare").disabled = false;
    }
  }
  const st = (r, code) => {
    const c = r.checks.find((x) => x.code === code);
    return c ? c.status : null;
  };

  function selected() {
    return $("#inCustom").value.trim() || $("#inDomain").value;
  }

  async function run() {
    const d = selected();
    $("#inRun").disabled = true;
    $("#inStatus").textContent = t("inWorking");
    try {
      const r = await scan(d);
      await render(r);
      $("#inStatus").textContent = "";
      if (window.onIntelUpdated) window.onIntelUpdated(r);
    } catch (e) {
      $("#inStatus").textContent = String(e);
    } finally {
      $("#inRun").disabled = false;
    }
  }

  async function show() {
    const d = selected();
    render(await last(d).catch(() => null));
  }

  $("#inRun").onclick = run;
  $("#inCompare").onclick = compare;
  $("#inDomain").onchange = () => {
    $("#inCustom").value = "";
    show();
  };
  $("#inCustom").onkeydown = (e) => e.key === "Enter" && run();

  const prevOpened = window.onProjectOpened;
  window.onProjectOpened = (p) => {
    $("#inDomain").innerHTML = domains().map((d) => `<option>${esc(d)}</option>`).join("");
    $("#inCustom").value = "";
    $("#inResult").innerHTML = "";
    if (prevOpened) prevOpened(p);
  };
  const prevShown = window.onTabShown;
  window.onTabShown = (name) => {
    if (prevShown) prevShown(name);
    if (name === "intel") show();
  };

  window.Intel = { scan, last, cache, dot };
})();
