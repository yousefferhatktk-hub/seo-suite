// Runs inside the search result page. Returns a JSON string:
// { url, ready, mark, captcha, consent, results: [{url,title}], hasNext }
// ENGINE is replaced by the Rust side.
(function () {
  try {
    var engine = "__ENGINE__";
    var host = location.hostname;
    var path = location.pathname;
    var out = { url: location.href, captcha: false, consent: false, results: [], hasNext: false };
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
      out.hasNext = !!document.querySelector("#pnnext, a[aria-label='Next page'], a[id='pnnext']");
    } else if (engine === "bing") {
      out.captcha = !!document.querySelector("#b_captcha, .b_captcha, #challenge-form, iframe[src*='challenge']") || path.indexOf("/challenge") >= 0;
      var items = document.querySelectorAll("#b_results > li.b_algo");
      for (var j = 0; j < items.length; j++) {
        var link = items[j].querySelector("h2 a[href]");
        push(link, link && link.innerText);
      }
      out.hasNext = !!document.querySelector("a.sb_pagN, a[title='Next page'], a[aria-label='Next page']");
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
      out.hasNext = !!document.querySelector(".Pager-Item_type_next, a[aria-label='Next page'], a[aria-label='Следующая страница'], a[aria-label='Sonraki sayfa']");
    }
    window.__seoMark = 1;
    return JSON.stringify(out);
  } catch (e) {
    return JSON.stringify({ error: String(e) });
  }
})()
