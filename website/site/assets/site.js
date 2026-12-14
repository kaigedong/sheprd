document.addEventListener("DOMContentLoaded", function () {
  "use strict";
  var S = window.Sheprd;

  /* Share keyboard navigation across the tour, workflow, machine and install tabs. */
  function tablist(list) {
    var tabs = Array.prototype.slice.call(list.querySelectorAll('[role="tab"]'));
    function select(tab, focus) {
      tabs.forEach(function (t) {
        var on = t === tab;
        t.setAttribute("aria-selected", on ? "true" : "false");
        t.tabIndex = on ? 0 : -1;
        document.getElementById(t.getAttribute("aria-controls")).hidden = !on;
      });
      if (focus) tab.focus();
      if (tab.dataset.fragment && location.hash !== "#" + tab.dataset.fragment) {
        history.replaceState(null, "", "#" + tab.dataset.fragment);
      }
    }
    tabs.forEach(function (t, i) {
      t.addEventListener("click", function () { select(t, false); });
      t.addEventListener("keydown", function (e) {
        var n = null;
        if (e.key === "ArrowRight") n = tabs[(i + 1) % tabs.length];
        if (e.key === "ArrowLeft") n = tabs[(i - 1 + tabs.length) % tabs.length];
        if (e.key === "Home") n = tabs[0];
        if (e.key === "End") n = tabs[tabs.length - 1];
        if (n) { e.preventDefault(); select(n, true); }
      });
    });
    return select;
  }
  var ua = navigator.userAgent;
  var appleMobile = /iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1);
  var platform = /Android/.test(ua) ? "Android" : appleMobile ? "iOS" :
    /Windows/.test(ua) ? "Windows" : /Linux|X11/.test(ua) ? "Linux" : "macOS";
  var installer = { macOS: "mac", Linux: "linux", Windows: "win", Android: "phone", iOS: "phone" };
  document.querySelectorAll('[role="tablist"]').forEach(function (list) {
    var select = tablist(list);
    if (list.closest("#get")) select(document.getElementById("t-" + installer[platform]), false);
    if (list.closest("#tour")) {
      // Separate fragments from panel IDs so native fragment scrolling
      // cannot scroll the topic controls off screen after the page loads.
      function followLink() {
        var tab = Array.from(list.children).find(function (button) {
          return "#" + button.dataset.fragment === location.hash;
        });
        if (!tab) return;
        select(tab, false);
        document.getElementById("tour").scrollIntoView({ behavior: "instant" });
      }
      followLink();
      window.addEventListener("hashchange", followLink);
    }
  });

  // Opens a linked screenshot large in this page. Without this script, or with
  // a modifier key, the link opens the image itself.
  document.querySelectorAll("a.zoom").forEach(function (link) {
    if (!window.HTMLDialogElement) return;
    link.addEventListener("click", function (e) {
      if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
      e.preventDefault();
      var small = link.querySelector("img");
      var box = document.createElement("dialog");
      box.className = "lightbox";
      box.setAttribute("aria-label", "Screenshot, enlarged");
      var img = document.createElement("img");
      img.alt = small.alt;
      img.width = small.naturalWidth || small.width;
      img.height = small.naturalHeight || small.height;
      if (img.height > img.width) img.classList.add("portrait");
      img.style.setProperty("--ratio", img.width / img.height);
      // The small image is loaded already: it shows until the large one is in.
      img.src = small.currentSrc || small.src;
      var large = new Image();
      large.onload = function () { img.src = large.src; };
      large.src = link.href;
      var close = document.createElement("button");
      close.type = "button";
      close.setAttribute("aria-label", "Close");
      close.textContent = "\u00d7";
      box.appendChild(img);
      box.appendChild(close);
      box.addEventListener("click", function () { box.close(); });
      box.addEventListener("close", function () {
        document.documentElement.style.overflow = "";
        box.remove();
        link.focus({ preventScroll: true });
      });
      document.body.appendChild(box);
      document.documentElement.style.overflow = "hidden";
      box.showModal();
      // Where it is wider than the screen, start on the chat, not the sidebar.
      box.scrollLeft = (box.scrollWidth - box.clientWidth) / 2;
    });
  });

  // Copy buttons on the install commands.
  var status = document.getElementById("copy-status");
  document.querySelectorAll(".get-panel pre").forEach(function (pre) {
    var b = document.createElement("button");
    b.type = "button";
    b.className = "copy";
    b.textContent = "Copy";
    b.addEventListener("click", function () {
      var text = pre.querySelector("code").textContent;
      if (!navigator.clipboard) { status.textContent = "Clipboard unavailable; select the command instead."; return; }
      navigator.clipboard.writeText(text).then(function () {
        b.textContent = "Copied";
        status.textContent = "Copied: " + text;
        setTimeout(function () { b.textContent = "Copy"; }, 1600);
      }, function () { status.textContent = "Copy failed; select the command instead."; });
    });
    pre.appendChild(b);
  });

  /* Feature views: one set of controls drives the table and the directory. */
  function el(tag, cls, text) {
    var n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  }
  function features() {
    var body = document.getElementById("ft-body");
    var cards = document.getElementById("ft-cards");
    var tableWrap = document.getElementById("ft-table");
    var q = document.getElementById("ft-q");
    var area = document.getElementById("ft-area");
    var chips = document.getElementById("ft-chips");
    var count = document.getElementById("ft-count");
    var status = "all";
    var expanded = false;
    var limit = 10;
    var more = el("button", "btn expand-list");
    more.setAttribute("aria-controls", "ft-table ft-cards");
    cards.after(more);
    var entries = [];
    var groups = [];

    S.AREAS.forEach(function (a, ai) {
      var o = el("option", null, a.name);
      o.value = a.id;
      area.appendChild(o);
      var group = el("section", "fc-group");
      group.appendChild(el("h3", null, a.name));
      var ul = el("ul", "fc-list");
      group.appendChild(ul);
      cards.appendChild(group);
      groups.push(group);
      S.FEATURES.filter(function (f) { return f.area === a.id; }).forEach(function (f, fi) {
        var id = "F" + String(ai + 1).padStart(2, "0") + "." + String(fi + 1).padStart(2, "0");
        var tr = el("tr");
        [id, a.name, f.name, f.desc].forEach(function (t) { tr.appendChild(el("td", null, t)); });
        var st = el("td");
        st.appendChild(S.badge(f.status));
        tr.appendChild(st);
        tr.appendChild(el("td", null, f.where || (f.area === "phone" ? "—" : "All desktop platforms")));
        body.appendChild(tr);

        var li = el("li", "fc-item");
        var top = el("div", "fc-top");
        top.appendChild(el("strong", null, f.name));
        top.appendChild(S.badge(f.status));
        li.appendChild(top);
        li.appendChild(el("p", null, f.desc));
        if (f.where) li.appendChild(el("p", "fc-where", f.where));
        ul.appendChild(li);

        entries.push({ f: f, tr: tr, li: li, text: (id + " " + f.name + " " + f.desc + " " + f.where + " " + a.name).toLowerCase() });
      });
    });

    function apply() {
      var text = q.value.trim().toLowerCase();
      var shown = 0;
      var last = null;
      entries.forEach(function (e) {
        var ok = (status === "all" || e.f.status === status) && (area.value === "all" || e.f.area === area.value) && (!text || e.text.indexOf(text) !== -1);
        var visible = ok && (expanded || shown < limit);
        e.tr.hidden = !visible;
        e.li.hidden = !visible;
        e.tr.classList.remove("area-start");
        if (ok) {
          if (last !== null && e.f.area !== last) e.tr.classList.add("area-start");
          last = e.f.area;
          shown++;
        }
      });
      groups.forEach(function (g) { g.hidden = !g.querySelector(".fc-item:not([hidden])"); });
      var displayed = expanded ? shown : Math.min(limit, shown);
      count.textContent = displayed + " of " + shown + " matches · " + entries.length + " total";
      more.hidden = shown <= limit;
      more.setAttribute("aria-expanded", String(expanded));
      more.textContent = expanded ? "Show fewer features" : "Show all " + shown + " features ↓";
    }

    more.addEventListener("click", function () {
      expanded = !expanded;
      apply();
      if (!expanded) document.getElementById("features").scrollIntoView();
    });
    function filter() {
      expanded = false;
      apply();
    }
    function setStatus(k) {
      status = k;
      chips.querySelectorAll("button").forEach(function (b) {
        b.setAttribute("aria-pressed", String(b.dataset.status === k));
      });
      filter();
    }

    ["all"].concat(Object.keys(S.STATUS)).forEach(function (k) {
      if (k !== "all" && !entries.some(function (e) { return e.f.status === k; })) return;
      var b = el("button", null, k === "all" ? "All" : S.STATUS[k].label);
      b.type = "button";
      b.dataset.status = k;
      b.setAttribute("aria-pressed", String(k === "all"));
      b.addEventListener("click", function () { setStatus(k); });
      chips.appendChild(b);
    });
    q.addEventListener("input", filter);
    area.addEventListener("change", filter);
    document.querySelectorAll(".jump, .clear-filter").forEach(function (button) {
      button.addEventListener("click", function () {
        q.value = button.dataset.query || "";
        area.value = button.dataset.area || "all";
        setStatus("all");
        document.getElementById("features").scrollIntoView();
        if (button.classList.contains("clear-filter")) q.focus({ preventScroll: true });
        else count.focus({ preventScroll: true });
      });
    });

    var views = document.querySelectorAll(".ft-view button");
    function setView(v) {
      views.forEach(function (b) { b.setAttribute("aria-pressed", b.dataset.view === v ? "true" : "false"); });
      tableWrap.hidden = v !== "table";
      cards.hidden = v !== "cards";
    }
    views.forEach(function (b) { b.addEventListener("click", function () { setView(b.dataset.view); }); });
    // The table needs sideways scrolling on a phone, so phones start on the directory.
    setView(window.matchMedia("(max-width: 48rem)").matches ? "cards" : "table");
    apply();
  }
  if (S) features();

  /* Install at the top: the visitor's system, one line, one click to copy. */
  function heroInstall() {
    var root = document.getElementById("hero-install");
    if (!root) return;
    var OS = {
      macOS: { cmd: "brew install sheprd-labs/tap/sheprd", req: "macOS 14.2 or newer, Apple silicon or Intel." },
      Linux: { cmd: "curl -fsSL https://sheprd.org/install.sh | sh", req: "x86_64 and ARM64, with APT, DNF, zypper or pacman." },
      Windows: { cmd: "irm https://sheprd.org/install.ps1 | iex", req: "x86_64 and ARM64, in PowerShell. No admin rights needed." }
    };
    var current = platform;
    var os = root.querySelector(".ins-os");
    // The mobile links work directly without JavaScript. Reuse their targets in the picker.
    var mobile = {
      iOS: { cta: "Join the TestFlight beta ↗" },
      Android: { cta: "Join the Google Play closed beta ↗", req: "Android 10+ · Phones, tablets and foldables." }
    };
    os.querySelectorAll("a").forEach(function (link) {
      var name = link.textContent.trim();
      OS[name] = mobile[name];
      OS[name].href = link.href;
    });
    os.replaceChildren();
    var store = el("a", "btn store");
    root.appendChild(store);
    var cmd = el("div", "ins-cmd");
    var code = el("code");
    var copy = el("button", "ins-copy", "Copy");
    var req = el("p", "ins-req");
    var iosNote = root.querySelector(".ins-ios");
    copy.type = "button";
    cmd.appendChild(code);
    cmd.appendChild(copy);

    // Keep the command whole on one line: shrink it to its box, down to a readable floor.
    function fit() {
      if (cmd.hidden) return;
      code.style.fontSize = "";
      var style = getComputedStyle(code);
      var pad = parseFloat(style.paddingLeft) + parseFloat(style.paddingRight);
      var text = code.scrollWidth - pad;
      var room = code.clientWidth - pad;
      if (text > room) code.style.fontSize = Math.max(10.5, Math.floor(parseFloat(style.fontSize) * room / text * 10) / 10) + "px";
    }
    var buttons = Object.keys(OS).map(function (name) {
      var b = el("button", null, name);
      b.type = "button";
      b.addEventListener("click", function () { current = name; draw(); });
      os.appendChild(b);
      return b;
    });
    function draw() {
      var choice = OS[current];
      cmd.hidden = !choice.cmd;
      store.hidden = !choice.href;
      if (choice.href) {
        store.href = choice.href;
        store.textContent = choice.cta;
      }
      copy.textContent = "Copy";
      code.textContent = choice.cmd || "";
      iosNote.hidden = current !== "iOS";
      req.hidden = !choice.req;
      req.textContent = choice.req || "";
      buttons.forEach(function (b) { b.setAttribute("aria-pressed", b.textContent === current ? "true" : "false"); });
      fit();
    }
    copy.addEventListener("click", function () {
      var text = OS[current].cmd;
      if (!navigator.clipboard) { status.textContent = "Clipboard unavailable; select the command instead."; return; }
      navigator.clipboard.writeText(text).then(function () {
        copy.textContent = "Copied";
        status.textContent = "Copied: " + text;
        setTimeout(function () { copy.textContent = "Copy"; }, 1500);
      }, function () { status.textContent = "Copy failed; select the command instead."; });
    });
    root.querySelector(".ins-fallback").remove();
    root.appendChild(cmd);
    root.appendChild(req);
    root.appendChild(iosNote);
    draw();
    window.addEventListener("resize", fit);
  }
  heroInstall();

  // Each view pairs a desktop or tablet screenshot with a phone.
  function gallery() {
    var hero = document.querySelector(".hero-shot");
    var buttons = hero.querySelectorAll(".views button");
    var screens = hero.querySelectorAll(".spread .zoom");
    var slides = [
      ["chat-context", "iphone-home", "See who needs you across all your computers.", "Claude working on a login endpoint", "An agent requesting permission on iPhone"],
      ["worktrees", "android-workspaces", "Give each task its own branch and working directory.", "Three worktrees in the sidebar", "Workspaces on two computers on Android"],
      ["review", "android-github", "Leave notes on the diff, then follow the PR on your phone.", "Review with inline notes", "Pull requests on Android"],
      ["ipad-chat", "iphone-question", "Reply on iPad or approve a push from your iPhone.", "Chat in iPad split view", "Confirmation to push a branch on iPhone"]
    ];
    function show(i) {
      var slide = slides[i];
      var tablet = slide[0] === "ipad-chat";
      screens.forEach(function (link, j) {
        var path = "assets/shots/" + slide[j];
        var img = link.querySelector("img");
        img.src = path + ".webp";
        img.alt = slide[j + 3];
        link.href = path + (j === 0 && !tablet ? "-large.webp" : ".webp");
        link.setAttribute("aria-label", "Enlarge " + img.alt);
      });
      hero.classList.toggle("tablet", tablet);
      hero.querySelector(".float").hidden = i !== 0;
      hero.querySelector(".caption").textContent = slide[2];
      buttons.forEach(function (button, j) { button.setAttribute("aria-pressed", String(i === j)); });
    }
    buttons.forEach(function (button, i) { button.addEventListener("click", function () { show(i); }); });
    if (platform === "Android") show(1);
    if (platform === "iOS") show(3);
  }
  gallery();

  document.querySelectorAll(".story").forEach(function (story) {
    var buttons = story.querySelectorAll("figcaption button");
    var plates = story.querySelectorAll(".zoom");
    buttons.forEach(function (button, i) {
      button.addEventListener("click", function () {
        buttons.forEach(function (b, j) {
          b.setAttribute("aria-pressed", String(i === j));
          plates[j].hidden = i !== j;
        });
      });
    });
  });

  // Replay draws for three seconds, then holds the finished chart for three.
  var play = document.getElementById("play");
  var replayTimer;
  function stopReplay() {
    clearTimeout(replayTimer);
    replayTimer = null;
    document.querySelectorAll(".sample .trace").forEach(function (line) {
      line.getAnimations().forEach(function (animation) { animation.cancel(); });
    });
    play.textContent = "▷ Play again";
  }
  play.addEventListener("click", function () {
    if (replayTimer) return stopReplay();
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      play.textContent = "Chart shown";
      replayTimer = setTimeout(stopReplay, 900);
      return;
    }
    document.querySelectorAll(".sample .trace").forEach(function (line) {
      line.animate([{ strokeDasharray: "1 1", strokeDashoffset: 1 },
        { strokeDasharray: "1 1", strokeDashoffset: 0 }], { duration: 3000, easing: "ease-in-out" });
    });
    play.textContent = "■ Stop sample";
    replayTimer = setTimeout(stopReplay, 6000);
  });

  /* The loop: an explicit way forward under the panels. */
  function loopNav() {
    var steps = Array.prototype.slice.call(document.querySelectorAll('.rail [role="tab"]'));
    var panels = document.querySelector(".panels");
    if (!steps.length || !panels) return;
    var nav = el("div", "loop-nav");
    var count = el("span", "loop-count");
    var prev = el("button", "loop-prev");
    var next = el("button", "loop-next");
    count.setAttribute("aria-live", "polite");
    prev.type = next.type = "button";
    nav.appendChild(count);
    nav.appendChild(prev);
    nav.appendChild(next);
    panels.parentNode.insertBefore(nav, panels.nextSibling);
    function name(tab) { return tab.querySelector(".l").textContent; }
    function at() { return steps.findIndex(function (t) { return t.getAttribute("aria-selected") === "true"; }); }
    function sync() {
      var i = at();
      count.textContent = "Step " + (i + 1) + " of " + steps.length + ": " + name(steps[i]);
      prev.hidden = i === 0;
      next.hidden = i === steps.length - 1;
      if (i > 0) prev.textContent = "← " + name(steps[i - 1]);
      if (i < steps.length - 1) next.textContent = "Next: " + name(steps[i + 1]) + " →";
    }
    prev.addEventListener("click", function () { steps[at() - 1].click(); sync(); });
    next.addEventListener("click", function () { steps[at() + 1].click(); sync(); });
    steps.forEach(function (t) {
      t.addEventListener("click", function () { setTimeout(sync, 0); });
      t.addEventListener("keydown", function () { setTimeout(sync, 0); });
    });
    sync();
  }
  loopNav();

  // Cache public GitHub stars per tab; API failure leaves a plain GitHub link.
  (function () {
    var KEY = "sheprd-stars", TTL = 10 * 60 * 1000;
    var badge = document.getElementById("stars");
    function show(n) {
      if (typeof n !== "number" || !isFinite(n)) return;
      document.getElementById("stars-n").textContent = n >= 1000 ? (n / 1000).toFixed(1).replace(/\.0$/, "") + "k" : String(n);
      badge.hidden = false;
      badge.parentElement.setAttribute("aria-label", "GitHub, " + n + " stars");
    }
    try {
      var cached = JSON.parse(sessionStorage.getItem(KEY) || "null");
      if (cached && Date.now() - cached.t < TTL) return show(cached.n);
    } catch (e) {}
    fetch("https://api.github.com/repos/sheprd-labs/sheprd", { headers: { Accept: "application/vnd.github+json" } })
      .then(function (r) { return r.ok ? r.json() : null; })
      .then(function (d) {
        if (!d || typeof d.stargazers_count !== "number") return;
        show(d.stargazers_count);
        try { sessionStorage.setItem(KEY, JSON.stringify({ n: d.stargazers_count, t: Date.now() })); } catch (e) {}
      }).catch(function () {});
  })();

  /* Illustrative board: statuses loop. With reduced motion it stays still and says so. */
  var note = document.getElementById("motion-note");
  if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
    if (note) note.textContent = "Animation is off because your system prefers reduced motion.";
    return;
  }
  if (note) note.textContent = "Statuses change on a loop to show how the board updates.";
  var rows = Array.prototype.slice.call(document.querySelectorAll("#board-rows tr"));
  var log = document.getElementById("board-log");
  var next = { idle: "working", working: "done", blocked: "working", done: "idle" };
  var events = { working: "started a turn", done: "finished · review ready", blocked: "is asking a question", idle: "is idle" };
  var tick = 0;
  setInterval(function () {
    tick++;
    var i = (tick * 3) % rows.length;
    var s = tick % 5 === 0 ? "blocked" : next[rows[i].dataset.s];
    var c = rows[i].cells;
    rows[i].dataset.s = s;
    rows[i].querySelector(".sl").textContent = s;
    var li = el("li");
    li.appendChild(el("b", null, c[3].textContent));
    li.appendChild(document.createTextNode(" " + c[2].textContent + " " + events[s] + " · " + c[1].textContent));
    log.insertBefore(li, log.firstChild);
    while (log.children.length > 3) log.removeChild(log.lastChild);
  }, 2600);
});
