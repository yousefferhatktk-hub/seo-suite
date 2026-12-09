// Runs inside the search result page. Returns a JSON string:
// { url, ready, mark, captcha, consent, results: [{url,title}], hasNext }
// ENGINE is replaced by the Rust side.
(function () {
  try {
    var engine = "__ENGINE__";
    var host = location.hostname;
    var path = location.pathname;
    var out = { url: location.href, captcha: false, consent: false, results: [], hasNext: false, nextUrl: "", local: [], ads: [] };
    function absHref(a) {
      return a && a.href && a.href.indexOf("http") === 0 ? a.href : "";
    }
    function extra(list, a, title) {
      if (!a || !a.href || a.href.indexOf("http") !== 0) return;
      for (var q = 0; q < list.length; q++) if (list[q].url === a.href) return;
      list.push({ url: a.href, title: (title || a.innerText || "").trim().slice(0, 300) });
    }
    var seen = {};
    function push(a, title) {
      if (!a) return;
      var u = a.href;
      if (!u || u.indexOf("http") !== 0 || seen[u]) return;
      seen[u] = 1;
      out.results.push({ url: u, title: (title || a.innerText || "").trim().slice(0, 300) });
    }
    if (engine === "google") {
      out.captcha = path.indexOf("/sorry") === 0 || !!document.querySelector("#captcha-form, form[action*='sorry'], iframe[src*='recaptcha']");
      out.consent = host.indexOf("consent.") === 0;
      var hs = document.querySelectorAll("#rso a[href] h3, #search a[href] h3, #botstuff a[href] h3");
      for (var i = 0; i < hs.length; i++) {
        var a = hs[i].closest("a");
        if (!a || a.closest("#tads, #tadsb, #bottomads, [data-text-ad]")) continue;
        var h = (a.hostname || "");
        if (/(^|\.)google\./.test(h) && a.pathname !== "/url") continue;
        push(a, hs[i].innerText);
      }
      var gn = document.querySelector("a#pnnext, a[aria-label='Next page'], a[aria-label='Sonraki sayfa']");
      out.hasNext = !!gn;
      out.nextUrl = absHref(gn);
      // Local pack (map results): the business "Website" buttons, in pack order.
      var lp = document.querySelectorAll("#rso a[href]");
      for (var x = 0; x < lp.length; x++) {
        var la = lp[x];
        var txt = (la.innerText || la.getAttribute("aria-label") || "").trim();
        if (!/^(Web sitesi|Website|Веб-сайт|Сайт)$/i.test(txt)) continue;
        if (/(^|\.)google\./.test(la.hostname)) continue;
        var nm = "";
        for (var up = la.parentElement, d = 0; up && d < 10 && !nm; up = up.parentElement, d++) {
          var hh = up.querySelector("[role='heading'], .OSrXXb, .dbg0pd");
          if (hh) nm = hh.innerText;
        }
        extra(out.local, la, nm || la.hostname);
      }
      // Ads at the top and bottom.
      var ad = document.querySelectorAll("#tads a[href], #tadsb a[href], #bottomads a[href]");
      for (var y = 0; y < ad.length; y++) {
        var aa = ad[y];
        if (/(^|\.)google\./.test(aa.hostname)) continue;
        var hd = aa.querySelector("[role='heading'], h3");
        if (!hd) continue;
        extra(out.ads, aa, hd.innerText);
      }
    } else if (engine === "bing") {
      out.captcha = !!document.querySelector("#b_captcha, .b_captcha, #challenge-form, iframe[src*='challenge']") || path.indexOf("/challenge") >= 0;
      var items = document.querySelectorAll("#b_results > li.b_algo");
      for (var j = 0; j < items.length; j++) {
        var link = items[j].querySelector("h2 a[href]");
        push(link, link && link.innerText);
      }
      var bn = document.querySelector("a.sb_pagN, a[title='Next page'], a[aria-label='Next page'], a[aria-label='Sonraki sayfa'], a[title='Sonraki sayfa']");
      out.hasNext = !!bn;
      out.nextUrl = absHref(bn);
    } else {
      out.captcha = path.indexOf("showcaptcha") >= 0 || !!document.querySelector(".CheckboxCaptcha, .AdvancedCaptcha, form[action*='checkcaptcha']");
      var lis = document.querySelectorAll("#search-result > li.serp-item, ul#search-result li[data-cid]");
      for (var k = 0; k < lis.length; k++) {
        var li = lis[k];
        if (li.querySelector("[data-fast-name='direct'], .label_theme_direct, .Organic-Label_type_advertisement, [class*='AdvLabel']")) continue;
        if (/(^|\s)(Реклама|Reklam|Ad|Advertisement)(\s|$)/.test((li.querySelector(".Organic-Subtitle, .organic__subtitle") || {}).innerText || "")) continue;
        var l = li.querySelector("a.OrganicTitle-Link, a.organic__url, h2 a[href]");
        if (!l) continue;
        if (/(^|\.)yabs\.yandex\./.test(l.hostname)) continue;
        var t = li.querySelector(".OrganicTitle-LinkText, h2");
        push(l, t ? t.innerText : l.innerText);
      }
      var yn = document.querySelector("a.Pager-Item_type_next, .Pager-Item_type_next a, a[aria-label='Next page'], a[aria-label='Следующая страница'], a[aria-label='Sonraki sayfa']");
      out.hasNext = !!(yn || document.querySelector(".Pager-Item_type_next"));
      out.nextUrl = absHref(yn);
    }
    window.__seoMark = 1;
    return JSON.stringify(out);
  } catch (e) {
    return JSON.stringify({ error: String(e) });
  }
})()
