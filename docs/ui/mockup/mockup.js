// Mockup behaviour. Heap-derived text is always inserted with textContent (never innerHTML),
// as the real app must do. Only the constant icon markup below is parsed as SVG.
"use strict";

const D = window.MOCK;
const $ = (s, r = document) => r.querySelector(s);

/* ---------- tiny DOM helper: strings become text nodes ---------- */
function h(tag, attrs, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v == null || v === false) continue;
    if (k === "class") el.className = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const kid of kids.flat()) {
    if (kid == null || kid === false) continue;
    el.append(kid instanceof Node ? kid : document.createTextNode(String(kid)));
  }
  return el;
}
const ICONS = {
  chev: '<path d="m6 4 4 4-4 4"/>',
  crashed: '<path d="M8 1.8 15 14H1z"/><path d="M8 6.3v3.4M8 11.6v.2"/>',
  db: '<ellipse cx="8" cy="4" rx="5" ry="2"/><path d="M3 4v8c0 1.1 2.2 2 5 2s5-.9 5-2V4M3 8c0 1.1 2.2 2 5 2s5-.9 5-2"/>',
  sleep: '<path d="M12.5 10.5A5.5 5.5 0 0 1 5.5 3.5a5.5 5.5 0 1 0 7 7z"/>',
  idle: '<rect x="4" y="3.5" width="2.5" height="9" rx=".5"/><rect x="9.5" y="3.5" width="2.5" height="9" rx=".5"/>',
  jvm: '<circle cx="8" cy="8" r="2.2"/><path d="M8 1.5v2M8 12.5v2M1.5 8h2M12.5 8h2M3.4 3.4l1.4 1.4M11.2 11.2l1.4 1.4M3.4 12.6l1.4-1.4M11.2 4.8l1.4-1.4"/>',
  file: '<path d="M4 1.5h5.5L13 5v9.5H4z"/><path d="M9.5 1.5V5H13"/>',
  folder: '<path d="M1.5 4h5l1.5 1.5h6.5v8h-13z"/>',
  spark: '<path d="M8 2 9.3 6.7 14 8l-4.7 1.3L8 14l-1.3-4.7L2 8l4.7-1.3z"/>',
  code: '<path d="m5.5 4.5-3.5 3.5 3.5 3.5M10.5 4.5l3.5 3.5-3.5 3.5"/>',
  cmd: '<path d="M3 5h10M3 8h10M3 11h6"/>',
  thread: '<path d="M3 3v10M8 3v10M13 3v10"/>',
  search: '<circle cx="7" cy="7" r="4.5"/><path d="M10.5 10.5 14 14"/>',
  stack: '<path d="M2 5.5 8 2.5l6 3-6 3zM2 8.5l6 3 6-3M2 11.5l6 3 6-3"/>',
};
function icon(name, cls = "i") {
  const s = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  s.setAttribute("viewBox", "0 0 16 16");
  s.setAttribute("class", cls === "i" ? "i" : "i " + cls);
  s.setAttribute("aria-hidden", "true");
  s.innerHTML = ICONS[name]; // constant markup from this file, never heap data
  return s;
}
const ACT = {
  crashed: { label: "Crashed", icon: "crashed" },
  db: { label: "Waiting for the database", icon: "db" },
  sleep: { label: "Sleeping", icon: "sleep" },
  idle: { label: "Idle in a pool", icon: "idle" },
  jvm: { label: "JVM housekeeping", icon: "jvm" },
};
const say = (parts) => parts.map((p) => (typeof p === "string" ? p : h("b", null, p.b)));

/* ---------- frame model: origin + folding (deterministic rules) ---------- */
const isJdk = (c) => /^(java|javax|jdk|sun|com\.sun)\./.test(c);
const origin = (f) => (f.c.startsWith(D.appPrefix) ? "app" : isJdk(f.c) ? "jdk" : "fw");
const foldLabel = (c) => (D.foldRules.find(([re]) => re.test(c)) || [null, "Library code"])[1];
function rowsFor(t, entryFirst) {
  const frames = t.frames.map((f, i) => ({ ...f, idx: i, origin: origin(f) }));
  if (entryFirst) frames.reverse();
  const out = [];
  let run = [];
  const flush = () => {
    if (!run.length) return;
    const labels = [...new Set(run.map((f) => foldLabel(f.c)))];
    out.push({ fold: true, frames: run, label: labels.join(" + "), key: t.id + ":" + run[0].idx });
    run = [];
  };
  for (const f of frames) {
    if (f.origin === "app" || f.oom) { flush(); out.push(f); } else run.push(f);
  }
  flush();
  return out;
}
function splitSig(f) {
  const dot = f.c.lastIndexOf(".");
  return [h("span", { class: "pkg" }, f.c.slice(0, dot + 1)), f.c.slice(dot + 1) + ".", h("span", { class: "m" }, f.m)];
}
const where = (f) => (f.native ? "native" : f.file ? `${f.file}:${f.line}` : "unknown line");

/* ---------- state ---------- */
const params = new URLSearchParams(location.search);
const state = {
  view: "story",
  theme: params.get("theme") || (matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark"),
  mode: params.get("mode") || "expert",
  entryFirst: true,
  openThreads: new Set(),
  openFolds: new Set(),
  openLocals: new Set(),
  selectedThread: "dw3",
};
function applyChrome() {
  document.documentElement.dataset.theme = state.theme;
  document.body.classList.toggle("plain", state.mode === "plain");
  for (const b of document.querySelectorAll(".titlebar .seg button")) b.setAttribute("aria-checked", String(b.dataset.mode === state.mode));
}
$("#themeBtn").onclick = () => { state.theme = state.theme === "dark" ? "light" : "dark"; applyChrome(); };
for (const b of document.querySelectorAll(".titlebar .seg button")) b.onclick = () => { state.mode = b.dataset.mode; applyChrome(); render(); };

/* ---------- shared pieces ---------- */
function tabs(list) {
  return h("div", { class: "tabs", role: "tablist", "aria-label": "Open editors" },
    list.map(([label, sel, dot]) => h("div", { class: "tab", role: "tab", "aria-selected": String(!!sel), tabindex: sel ? "0" : "-1" },
      dot ? h("span", { class: "dot", style: `background:var(${dot})` }) : null, label, h("span", { class: "x", "aria-hidden": "true" }, "×"))));
}
function crumbs(parts) {
  const el = h("nav", { class: "breadcrumbs", "aria-label": "Breadcrumbs" });
  parts.forEach((p, i) => { if (i) el.append(h("span", { class: "sep", "aria-hidden": "true" }, "›")); el.append(i === parts.length - 1 ? h("b", null, p) : h("span", null, p)); });
  return el;
}
const cite = (text, go) => h("button", { class: "cite", title: "Open evidence", onclick: () => go && go() }, text);

/* ---------- side panels ---------- */
function sideAnalysis() {
  const item = (ic, label, count, view, sel) => h("div", { class: "tl-row", "aria-selected": String(!!sel), onclick: () => go(view) },
    icon(ic, "act-ico dim"), h("span", { class: "nm" }, label), h("span", { class: "mult num" }, count));
  return [
    h("div", { class: "side-head" }, "Analysis"),
    item("file", "Incident story", "", "story", state.view === "story"),
    item("thread", "Threads", "9", "threads"),
    item("code", "Code", "412 files", "code"),
    item("stack", "Memory by class", "9,120", "story"),
    h("div", { class: "group-h" }, "Coming with the next engine release"),
    h("div", { class: "tl-row faint" }, h("span"), h("span", null, "Findings, dominators, retention paths"), h("span")),
    h("div", { class: "group-h" }, "Dump"),
    h("div", { class: "tl-row" }, h("span"), h("span", { class: "why", style: "grid-column:2/4" },
      "shop-api-2026-10-27.hprof, 708 MB, HPROF 1.0.2, 64-bit compressed references. Indexed in 6.4 s.")),
  ];
}
function sideThreads() {
  const groups = [["crashed", ["dw3"]], ["db", ["http"]], ["sleep", ["sched"]], ["idle", ["dw"]], ["jvm", ["jvm"]]];
  const out = [
    h("div", { class: "side-head" }, "Threads", h("span", { class: "count num" }, "9 threads, 5 groups")),
    h("label", { class: "filter" }, icon("search"), h("input", { placeholder: "Filter by name, class or method", "aria-label": "Filter threads" })),
    h("div", { class: "chips", role: "group", "aria-label": "Filters" },
      h("button", { class: "chip", "aria-pressed": "true" }, "Runs your code"),
      h("button", { class: "chip", "aria-pressed": "false" }, "Has locals"),
      h("button", { class: "chip", "aria-pressed": "false" }, "Group identical stacks"),
      h("button", { class: "chip", "aria-pressed": "true" }, "Show JVM threads")),
  ];
  for (const [act, ids] of groups) {
    out.push(h("div", { class: "group-h" }, ACT[act].label));
    for (const id of ids) {
      const t = D.threads.find((x) => x.id === id);
      const n = 1 + (t.also ? t.also.length : 0);
      out.push(h("div", { class: "tl-row", role: "option", "aria-selected": String(state.selectedThread === id && state.view !== "story"), tabindex: "0",
        onclick: () => { state.selectedThread = id; state.openThreads.add(id); render(); } },
        icon(ACT[act].icon, `act-ico act-${act}`),
        h("span", { class: "nm" }, n > 1 ? t.poolLabel || t.pool : t.name),
        h("span", { class: "mult num" }, n > 1 ? `×${n}` : ""),
        h("span", { class: "why" }, say(t.say))));
    }
  }
  return out;
}
function sideExplorer() {
  const row = (depth, ic, label, heat, sel, heatCls) => h("div", { style: `padding-left:${10 + depth * 14}px`, "aria-selected": String(!!sel), role: "treeitem" },
    icon(ic, "fi dim"), h("span", null, label), heat ? h("span", { class: "heat " + (heatCls || "") }, heat) : null);
  return [
    h("div", { class: "side-head" }, "Explorer", h("span", { class: "count" }, "shop-api @ main")),
    h("div", { class: "chips" }, h("button", { class: "chip", "aria-pressed": "true" }, "Files on a stack or holding memory"), h("button", { class: "chip", "aria-pressed": "false" }, "All files")),
    h("div", { class: "tree-ex", role: "tree", "aria-label": "Source files" },
      row(0, "folder", "src/main/java/com/example/shop"),
      row(1, "folder", "files"),
      row(2, "file", "ArchiveDownloader.java", "512 MB", true),
      row(2, "file", "ExportJob.java", "on stack", false, "f"),
      row(1, "folder", "orders"),
      row(2, "file", "OrderRepository.java", "2 threads", false, "f"),
      row(2, "file", "OrderService.java", "2 threads", false, "f"),
      row(1, "folder", "catalog"),
      row(2, "file", "ProductView.java", "13 MB"),
      row(1, "folder", "jobs"),
      row(2, "file", "CacheWarmer.java", "on stack", false, "f"),
      row(1, "folder", "web"),
      row(2, "file", "OrderController.java", "2 threads", false, "f")),
    h("div", { class: "group-h" }, "Libraries without source"),
    h("div", { class: "tl-row" }, h("span"), h("span", { class: "why", style: "grid-column:2/4" }, "spring-webmvc, postgresql, tomcat-embed. Add their source jars to step into them; decompiling comes later.")),
  ];
}

/* ---------- AI panel ---------- */
function aiPanel() {
  const c = (kind, text, cites) => h("div", { class: "claim" }, h("span", { class: "k" + (kind === "Inferred" ? " inf" : "") }, kind), h("span", null, text, " ", cites));
  return [
    h("div", { class: "ai-h" }, icon("spark"), "AI assistant"),
    h("div", { class: "ai-conn" },
      h("span", null, h("b", null, "Local model"), " on this computer, answers once per question"),
      h("span", null, "Uses facts from the engine. Every claim links to its evidence.")),
    h("div", { class: "ai-body" },
      h("div", { class: "msg-user" }, "Why did this thread run out of memory?",
        h("div", { class: "ctx" }, h("span", { class: "chip" }, "download-worker-3"), h("span", { class: "chip" }, "ArchiveDownloader.java:88"))),
      h("div", { class: "msg-ai" },
        h("span", { class: "lbl" }, "AI answer, medium confidence"),
        c("Observed", "readFully copies the whole HTTP response into one ByteArrayOutputStream.", [cite("ArchiveDownloader.java:85-88", () => go("code"))]),
        c("Observed", "That buffer held a 512 MB byte array when the dump was written.", [cite("frame 5 local", () => go("threads-open")), h("span", { class: "expert-only" }, cite("0x7f01b8"))]),
        c("Inferred", "Any archive larger than the free heap fails the same way, because ExportJob downloads every archive in a request.", [cite("ExportJob.java:42", () => go("code"))]),
        c("Inferred", "downloadTo on line 69 already streams to disk and could replace readFully here.", [cite("ArchiveDownloader.java:69", () => go("code"))]),
        h("div", { class: "mind" }, "Would change my mind: an upstream cap on archive size. None was found in the connected sources."))),
    h("div", { class: "ai-input" },
      h("span", null, "Ask about this analysis"),
      h("div", { class: "row" }, h("span", null, "Context: download-worker-3"), h("span", null, h("kbd", null, "Enter"), " send"))),
  ];
}

/* ---------- views ---------- */
function viewStory() {
  const stepLi = (n, hot, text, cites) => h("li", { class: hot ? "hot" : "" }, h("span", { class: "n", "aria-hidden": "true" }, n), text, h("span", { class: "src" }, cites));
  const mem = (what, size, pct, note) => h("div", { class: "memrow" },
    h("code", { class: "what" }, what), h("span", { class: "sz num" }, size),
    h("span", { class: "bar", role: "img", "aria-label": `${pct}% of memory` }, h("i", { style: `width:${pct}%` })),
    note ? h("span", { class: "note" }, note) : null);
  const tg = (act, label, n, view) => h("div", { class: "tg", role: "link", tabindex: "0", onclick: () => go(view) }, icon(ACT[act].icon, `act-ico act-${act}`), h("span", null, label), h("span", { class: "dim num" }, n));
  return [
    tabs([["Incident story", true], ["download-worker-3", false, "--crash"], ["ArchiveDownloader.java", false]]),
    crumbs(["shop-api-2026-10-27.hprof", "Incident story"]),
    h("div", { class: "scroll" }, h("article", { class: "story" },
      h("div", { class: "verdict" },
        h("span", { class: "tag tag-crash" }, icon("crashed"), "Crash site: certain"),
        h("span", { class: "tag tag-fact" }, "Severity: high"),
        h("span", { class: "tag tag-ai" }, icon("spark"), "AI assessment: likely real, medium confidence")),
      h("h1", { class: "headline expert-only" }, "download-worker-3 ran out of memory while ArchiveDownloader.readFully was growing a 512 MB buffer."),
      h("h1", { class: "headline plain-only" }, "A download job ran out of memory while copying a whole archive into one 512 MB block of memory."),
      h("p", { class: "lede" }, "One byte array of 512 MB holds 76% of all memory in this dump. A local variable of ", h("code", null, "readFully"),
        " kept it alive at line 88, where the method reads an HTTP response into memory in full."),
      h("div", { class: "story-grid" },
        h("div", null,
          h("section", { class: "sec" }, h("h2", null, "What happened"),
            h("ol", { class: "steps" },
              stepLi(1, false, "ExportJob.run started an export on download-worker-3.", [cite("ExportJob.java:42", () => go("code"))]),
              stepLi(2, false, "ArchiveDownloader.download requested one archive over HTTP.", [cite("ArchiveDownloader.java:61", () => go("code"))]),
              stepLi(3, true, "readFully copied the response into an in-memory buffer.", [cite("ArchiveDownloader.java:88", () => go("code"))]),
              stepLi(4, true, "The buffer had reached 512 MB. Growing it again failed with OutOfMemoryError.", [cite("stack frame 0", () => go("threads-open"))]))),
          h("section", { class: "sec" }, h("h2", null, "Suggested next steps"),
            h("div", { class: "next" }, h("ul", null,
              h("li", null, h("span", { class: "kind" }, "Suggestion from the dump"), h("span", null, "Pause exports of large archives until this is fixed."), h("span", { class: "ev" }, "Evidence: crash site certain; ExportJob.run is on the crashed stack.")),
              h("li", null, h("span", { class: "kind" }, "Suggestion from the dump"), h("span", null, "Send this to the owners of com.example.shop.files."), h("span", { class: "ev" }, "Evidence: the last frame of your code is in that package.")),
              h("li", null, h("span", { class: "kind kind-ai" }, "AI suggestion"), h("span", null, "Stream archives to disk with downloadTo instead of reading them into memory."), h("span", { class: "ev" }, "Evidence: ", cite("ArchiveDownloader.java:69", () => go("code")))))))),
        h("div", null,
          h("section", { class: "sec" }, h("h2", null, "Memory at a glance"),
            mem("byte[]", "538 MB", 79, "512 MB of it is one array, held by readFully."),
            mem("java.lang.String", "28 MB", 4),
            mem("java.util.HashMap$Node", "19 MB", 3),
            mem("com.example.shop.catalog.ProductView", "13 MB", 2),
            mem("Everything else", "80 MB", 12),
            h("p", { class: "faint", style: "font-size:12px;margin:8px 0 0" }, "Shallow sizes. What keeps each object alive arrives with the next engine release.")),
          h("section", { class: "sec" }, h("h2", null, "Threads when the dump was written"),
            h("div", { class: "threads-glance" },
              tg("crashed", "Crashed", "1", "threads-open"), tg("db", "Waiting for the database", "2", "threads"),
              tg("sleep", "Sleeping", "1", "threads"), tg("idle", "Idle in a pool", "2", "threads"), tg("jvm", "JVM housekeeping", "3", "threads"))))))),
  ];
}

function threadCard(t) {
  const open = state.openThreads.has(t.id);
  const n = 1 + (t.also ? t.also.length : 0);
  const strip = h("span", { class: "strip", role: "img", "aria-label": `${t.frames.length} frames, ${t.frames.filter((f) => origin(f) === "app").length} in your code` },
    [...t.frames].reverse().map((f) => h("i", { class: f.oom ? "crash" : origin(f) })));
  const locals = t.frames.reduce((a, f) => a + (f.locals ? f.locals.length : 0), 0);
  const head = h("div", { class: "tcard-h", role: "button", tabindex: "0", "aria-expanded": String(open),
    onclick: () => { open ? state.openThreads.delete(t.id) : state.openThreads.add(t.id); state.selectedThread = t.id; render(); } },
    icon("chev", "i chev"), icon(ACT[t.activity].icon, `act-ico act-${t.activity}`),
    h("span", { class: "nm" }, n > 1 ? t.poolLabel || t.pool : t.name, n > 1 ? h("small", null, `${n} threads, same stack`) : null),
    h("span", { class: "why" }, say(t.say)), strip,
    h("span", { class: "meta num" }, `${t.frames.length} frames`, locals ? `, ${locals} locals` : ""));
  const card = h("section", { class: "tcard" + (t.activity === "crashed" ? " crashed" : ""), "aria-expanded": String(open), "aria-label": t.name }, head);
  if (open) card.append(threadBody(t));
  return card;
}

function threadBody(t) {
  const body = h("div", { class: "tbody" });
  body.append(h("div", { class: "tbody-sum" },
    h("span", { class: "say" }, t.activity === "crashed" ? "Read top to bottom: how the thread got to the line where memory ran out." : "Read top to bottom: from where the thread started to what it was doing."),
    h("span", null, "Activity inferred from the top frames by a fixed rule, not by AI.")));
  const tree = h("div", { class: "tree", role: "tree", "aria-label": `Call stack of ${t.name}` });
  for (const r of rowsFor(t, state.entryFirst)) {
    if (r.fold) {
      const open = state.openFolds.has(r.key);
      const wrap = h("div", { role: "group", "aria-expanded": String(open) },
        h("div", { class: "fold-h", role: "treeitem", tabindex: "-1", "aria-expanded": String(open), onclick: () => { open ? state.openFolds.delete(r.key) : state.openFolds.add(r.key); render(); } },
          h("span", { class: "node" }),
          h("span", { class: "ribbon" }, icon("chev", "i chev"), `${r.frames.length} ${r.frames.every((f) => f.origin === "jdk") ? "JDK" : "library"} frames: ${r.label}`),
          h("span")));
      if (open) wrap.append(h("div", { class: "fold-body", role: "group" }, r.frames.map(frameRow)));
      tree.append(wrap);
    } else {
      tree.append(frameRow(r));
      if (r.locals && state.openLocals.has(t.id + ":" + r.idx)) tree.append(localsTable(r));
    }
  }
  body.append(tree);
  requestAnimationFrame(() => drawCrashSpine(tree));
  return body;

  function frameRow(f) {
    const key = t.id + ":" + f.idx;
    const cls = ["fr", f.origin, f.culprit ? "culprit" : "", f.oom ? "oom" : "", f.culprit || f.oom || (t.activity === "crashed" && f.idx < 5) ? "crashpath" : ""].join(" ");
    return h("div", { class: cls, role: "treeitem", tabindex: "-1", "data-idx": f.idx },
      h("span", { class: "node" }),
      h("span", { class: "sig", title: `${f.c}.${f.m}` }, f.oom ? "Memory ran out here (OutOfMemoryError)" : splitSig(f),
        f.culprit ? h("span", { class: "yours" }, "Last line of your code") : null),
      h("span", { class: "side-note" }, f.locals ? h("button", { class: "locals-btn", "aria-expanded": String(state.openLocals.has(key)),
        onclick: (e) => { e.stopPropagation(); state.openLocals.has(key) ? state.openLocals.delete(key) : state.openLocals.add(key); render(); } },
        `${f.locals.length} local${f.locals.length > 1 ? "s" : ""}`, f.locals.some((l) => l.hot) ? h("b", { style: "color:var(--heat-2)" }, " 512 MB") : null) : null),
      h("span", { class: "loc", onclick: f.origin === "app" ? () => go("code") : null }, where(f)));
  }
}
function localsTable(f) {
  return h("div", { class: "locals" },
    h("table", null,
      h("thead", null, h("tr", null, h("th", null, "Object"), h("th", { class: "expert-only" }, "Id"), h("th", null, "Holds"), h("th", { class: "sz" }, "Own size"), h("th"))),
      h("tbody", null, f.locals.map((l) => h("tr", null,
        h("td", null, h("code", null, l.cls.split(".").pop()), l.value ? h("span", { class: "dim" }, "  ", l.value) : null,
          l.guess ? h("div", { class: "faint" }, `Probably the variable “${l.guess}”, matched by type in the source`) : null),
        h("td", { class: "expert-only" }, h("code", { class: "dim" }, l.id)),
        h("td", { class: l.hot ? "hot" : "dim" }, l.reach ? `${l.reach}` : "nothing large", l.reachSize ? h("b", null, `  ${l.reachSize}`) : null),
        h("td", { class: "sz num" }, l.shallow),
        h("td", { class: "acts" }, h("button", null, "Inspect"), h("button", { onclick: () => go("code") }, "Show in code")))))),
    h("div", { class: "honest" }, "A heap dump stores which objects a frame holds, not the variable names. Names are matched from your source by type and marked as a guess. Retained sizes arrive with the next engine release."));
}
function drawCrashSpine(tree) {
  const rows = [...tree.querySelectorAll(".fr.culprit, .fr.oom, .fold-h")];
  const cul = tree.querySelector(".fr.culprit .node"), oom = tree.querySelector(".fr.oom .node");
  if (!cul || !oom) return;
  const tb = tree.getBoundingClientRect();
  const a = cul.getBoundingClientRect(), b = oom.getBoundingClientRect();
  const top = Math.min(a.top, b.top) - tb.top + 6, bottom = Math.max(a.top, b.top) - tb.top + 6;
  tree.prepend(h("span", { class: "crash-spine", style: `top:${top}px;height:${bottom - top}px`, "aria-hidden": "true" }));
  return rows;
}

function threadsToolbar(mode) {
  const segBtn = (label, on, fn) => h("button", { role: "radio", "aria-checked": String(on), onclick: fn }, label);
  return h("div", { class: "th-toolbar" },
    h("span", { class: "title" }, "Threads"), h("span", { class: "dim" }, "9 threads, 4 run your code"),
    h("span", { class: "grow" }),
    h("span", { class: "dim" }, "Order"),
    h("div", { class: "seg small", role: "radiogroup", "aria-label": "Stack order" },
      segBtn("Entry point first", state.entryFirst, () => { state.entryFirst = true; render(); }),
      segBtn("Newest call first", !state.entryFirst, () => { state.entryFirst = false; render(); })),
    h("div", { class: "seg small", role: "radiogroup", "aria-label": "Layout" },
      segBtn("Tree", mode === "tree", () => go("threads-open")),
      segBtn("Flow map", mode === "flow", () => go("flow"))));
}
function viewThreads() {
  return [
    tabs([["Incident story", false], ["Threads", true, "--crash"], ["ArchiveDownloader.java", false]]),
    crumbs(["shop-api-2026-10-27.hprof", "Threads", "Grouped by activity"]),
    threadsToolbar("tree"),
    h("div", { class: "scroll" }, D.threads.map(threadCard)),
  ];
}

function viewFlow() {
  const W = 128, G = 22, RH = 96;
  const nodes = [
    // [id, col, row, kind, title, subtitle, loc, mem]
    ["start", 0, 0, "fold", "9 threads", "Thread.run", "", ""],
    ["pool", 1, 0, "fold", "6 JDK frames", "Thread pool", "", ""],
    ["job", 2, 0, "app", "ExportJob", "run", ":42", ""],
    ["dl", 3, 0, "app", "ArchiveDownloader", "download", ":61", ""],
    ["rf", 4, 0, "app culprit", "ArchiveDownloader", "readFully", ":88", "512 MB buffer"],
    ["copy", 5, 0, "fold", "4 JDK frames", "Stream copy", "", ""],
    ["oom", 6, 0, "oom", "Memory ran out", "OutOfMemory­Error", "", ""],
    ["idle", 2, 1, "fold", "5 JDK frames", "Waiting for work", "", ""],
    ["web", 1, 2, "fold", "3 library frames", "Spring MVC", "", ""],
    ["ctl", 2, 2, "app", "OrderController", "list", ":29", ""],
    ["svc", 3, 2, "app", "OrderService", "history", ":33", ""],
    ["repo", 4, 2, "app", "OrderRepository", "findByCustomer", ":57", ""],
    ["pg", 5, 2, "fold", "9 library frames", "PostgreSQL + socket read", "", ""],
    ["warm", 1, 3, "app", "CacheWarmer", "loop", ":25", ""],
    ["sleep", 2, 3, "fold", "2 JDK frames", "Thread.sleep", "", ""],
  ];
  const edges = [["start", "pool", "3", 1], ["pool", "job", "1", 1], ["job", "dl"], ["dl", "rf", "", 1], ["rf", "copy", "", 1], ["copy", "oom", "", 1], ["pool", "idle", "2"], ["start", "web", "2"], ["web", "ctl"], ["ctl", "svc"], ["svc", "repo"], ["repo", "pg"], ["start", "warm", "1"], ["warm", "sleep"]];
  const pos = Object.fromEntries(nodes.map(([id, c, r]) => [id, { x: c * (W + G), y: r * RH }]));
  const NH = 70;
  const flow = h("div", { class: "flow", style: `height:${4 * RH}px;width:${7 * (W + G) - G}px` });
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("class", "edges");
  svg.setAttribute("width", 7 * (W + G)); svg.setAttribute("height", 4 * RH);
  for (const [a, b, label, hot] of edges) {
    const p = pos[a], q = pos[b];
    const x1 = p.x + W, y1 = p.y + NH / 2, x2 = q.x, y2 = q.y + NH / 2, mx = (x1 + x2) / 2;
    const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
    path.setAttribute("d", `M${x1},${y1} C${mx},${y1} ${mx},${y2} ${x2},${y2}`);
    if (hot) path.setAttribute("class", "hot");
    svg.append(path);
    if (label) {
      const t = document.createElementNS("http://www.w3.org/2000/svg", "text");
      t.setAttribute("x", x2 - 12); t.setAttribute("y", y2 - 5); t.setAttribute("text-anchor", "end");
      t.setAttribute("style", "font-size:11px;fill:var(--fg-dim)");
      t.textContent = label + (label === "1" ? " thread" : " threads");
      svg.append(t);
    }
  }
  flow.append(svg);
  for (const [id, , , kind, title, sub, loc, mem] of nodes) {
    flow.append(h("div", { class: "fnode " + kind, tabindex: "0", role: "button", style: `left:${pos[id].x}px;top:${pos[id].y}px;width:${W}px;height:${NH}px`,
      onclick: kind.includes("app") ? () => go("code") : null, "aria-label": `${title} ${sub} ${loc}` },
      h("div", { class: "t" }, title), h("div", { class: "s" }, sub), loc ? h("span", { class: "l" }, loc) : null, mem ? h("div", { class: "mem" }, mem) : null));
  }
  return [
    tabs([["Incident story", false], ["Threads", true, "--crash"], ["ArchiveDownloader.java", false]]),
    crumbs(["shop-api-2026-10-27.hprof", "Threads", "Flow map"]),
    threadsToolbar("flow"),
    h("div", { class: "scroll" }, h("div", { class: "flow-wrap" },
      h("div", { class: "flow-legend" },
        h("span", null, h("i", { style: "background:var(--you)" }), "Your code (click to open the line)"),
        h("span", null, h("i", { style: "border:1px dashed var(--fg-faint)" }), "Folded library frames"),
        h("span", null, h("i", { style: "background:var(--crash)" }), "Path to the crash"),
        h("span", null, "3 JVM threads hidden")),
      flow,
      h("p", { class: "flow-note" }, "All threads merged by shared callers, entry point on the left. Threads with the same path share one line; the label on an edge says how many. Arrow keys move between nodes, Enter opens the code. A table of the same paths is one click away."),
      h("div", { class: "minimap", "aria-label": "Zoom" }, h("button", { "aria-label": "Zoom out" }, "−"), h("button", { "aria-label": "Fit" }, "⤢"), h("button", { "aria-label": "Zoom in" }, "+")))),
  ];
}

/* ---------- code view ---------- */
const SRC = [
  [56, "    /**"],
  [57, "     * Downloads one archive. ExportJob calls this for every archive in a request."],
  [58, "     */"],
  [59, "    public byte[] download(String archiveId) throws IOException, InterruptedException {"],
  [60, "        HttpRequest request = HttpRequest.newBuilder(archiveUri(archiveId)).build();"],
  [61, "        return readFully(client.send(request, BodyHandlers.ofInputStream()).body());", "frame"],
  [62, "    }"],
  [63, ""],
  [64, "    private URI archiveUri(String archiveId) {"],
  [65, "        return URI.create(config.baseUrl() + \"/archives/\" + archiveId);"],
  [66, "    }"],
  [67, ""],
  [68, "    /** Streams an archive straight to disk. */"],
  [69, "    public Path downloadTo(String archiveId, Path target) throws IOException, InterruptedException {"],
  [70, "        HttpRequest request = HttpRequest.newBuilder(archiveUri(archiveId)).build();"],
  [71, "        return client.send(request, BodyHandlers.ofFile(target)).body();"],
  [72, "    }"],
  [73, ""],
  [74, "    long sizeOf(String archiveId) throws IOException, InterruptedException {"],
  [75, "        HttpRequest head = HttpRequest.newBuilder(archiveUri(archiveId)).method(\"HEAD\", noBody()).build();"],
  [76, "        return client.send(head, BodyHandlers.discarding()).headers()"],
  [77, "                .firstValueAsLong(\"Content-Length\").orElse(-1);"],
  [78, "    }"],
  [79, ""],
  [80, "    /**"],
  [81, "     * Reads the whole response into memory."],
  [82, "     */"],
  [83, "    byte[] readFully(InputStream in) throws IOException {"],
  [84, "        long started = System.nanoTime();"],
  [85, "        ByteArrayOutputStream buffer = new ByteArrayOutputStream();", "heap"],
  [86, "        // TODO: cap the size?"],
  [87, ""],
  [88, "        in.transferTo(buffer);", "crash"],
  [89, "        metrics.record(\"archive.read\", System.nanoTime() - started);"],
  [90, "        return buffer.toByteArray();"],
  [91, "    }"],
  [92, "}"],
];
const KW = new Set("public private protected static final return new throws long byte int void class import package if else for while try catch".split(" "));
function highlight(text) {
  const out = [];
  if (/^\s*(\/\*\*|\*|\/\/)/.test(text)) return [h("span", { class: "com" }, text)];
  const re = /("(?:[^"\\]|\\.)*")|(\/\/.*$)|([A-Za-z_][\w]*)(\s*\()?|(\s+|[^\w\s"]+|\d+)/g;
  let m;
  while ((m = re.exec(text))) {
    if (m[1]) out.push(h("span", { class: "str" }, m[1]));
    else if (m[2]) out.push(h("span", { class: "com" }, m[2]));
    else if (m[3]) {
      const w = m[3];
      out.push(KW.has(w) ? h("span", { class: "kw" }, w) : m[4] ? h("span", { class: "fn" }, w) : /^[A-Z]/.test(w) ? h("span", { class: "ty" }, w) : w);
      if (m[4]) out.push(m[4]);
    } else out.push(m[0]);
  }
  return out;
}
function viewCode() {
  const body = h("div", { class: "ed-body", role: "region", "aria-label": "ArchiveDownloader.java, read only" });
  for (const [no, text, mark] of SRC) {
    if (mark === "crash") {
      body.append(h("div", { class: "ln" }, h("span", { class: "no" }), h("span", { class: "gut" }),
        h("span", { class: "lens" }, h("span", { class: "h" }, "Memory ran out inside this call"), " on download-worker-3. The buffer had reached 512 MB.",
          h("a", { onclick: () => go("threads-open") }, "Show thread"), h("a", null, "Peek buffer"), h("a", null, "Ask AI"))));
    }
    const gut = mark === "crash" ? h("span", { class: "gmark crash", role: "img", "aria-label": "Crash site" }, "!")
      : mark === "frame" ? h("span", { class: "gmark frame", role: "img", "aria-label": "On the crashed stack" }, "")
      : mark === "heap" ? h("span", { class: "gmark heap", role: "img", "aria-label": "Allocates 512 MB live" }, "") : "";
    const line = h("div", { class: "ln" + (mark === "crash" ? " crash" : mark === "frame" ? " frame" : "") },
      h("span", { class: "no num" }, no), h("span", { class: "gut" }, gut), h("span", { class: "tx" }, highlight(text),
        mark === "heap" ? h("span", { class: "inl guess", title: "Matched by type from the frame's locals" }, "buffer holds ", h("b", null, "512 MB"), " (matched by type)") : null,
        mark === "frame" ? h("span", { class: "inl" }, "request = HttpRequest GET /archives/arc-20931") : null,
        mark === "crash" ? h("span", { class: "inl" }, "buffer.count = ", h("b", null, "536,870,912")) : null));
    body.append(line);
    if (mark === "crash") body.append(peek());
  }
  const stack = h("div", { class: "stackpane", role: "complementary", "aria-label": "Call stack" },
    h("div", { class: "pane-h" }, "Call stack", h("span", { class: "dim" }, "download-worker-3")),
    sframe("crash", "OutOfMemoryError", "<init>", "Memory ran out", ""),
    h("div", { class: "sfold" }, "4 JDK frames: stream copy"),
    sframe("app culprit", "ArchiveDownloader", "readFully", "ArchiveDownloader.java:88", "2 locals, 512 MB", true),
    sframe("app", "ArchiveDownloader", "download", "ArchiveDownloader.java:61", "1 local"),
    sframe("app", "ExportJob", "run", "ExportJob.java:42", "3 locals"),
    h("div", { class: "sfold" }, "6 JDK frames: thread pool plumbing"),
    h("div", { class: "pane-h", style: "margin-top:8px;border-top:1px solid var(--line)" }, "Locals", h("span", { class: "dim" }, "readFully")),
    h("div", { class: "sframe" }, h("span", { class: "dotm", style: "background:var(--heat-2)" }), h("span", { class: "m" }, "ByteArrayOutputStream"),
      h("span", { class: "w" }, h("span", null, "buffer (guess)"), h("b", { style: "color:var(--heat-2)" }, "512 MB"))),
    h("div", { class: "sframe" }, h("span", { class: "dotm" }), h("span", { class: "m" }, "HttpResponseInputStream"),
      h("span", { class: "w" }, h("span", null, "in (guess)"), h("span", null, "56 B"))),
    h("div", { class: "pane-h", style: "margin-top:8px;border-top:1px solid var(--line)" }, "Other threads in this file"),
    h("div", { class: "sframe" }, h("span", { class: "dotm" }), h("span", { class: "m dim" }, "None"), h("span", { class: "w" }, "download-worker-1 and -2 are idle")));
  return [
    tabs([["Incident story", false], ["Threads", false, "--crash"], ["ArchiveDownloader.java", true], ["ExportJob.java", false]]),
    h("div", { class: "code-split" },
      h("div", { class: "editor" }, crumbs(["shop-api", "files", "ArchiveDownloader.java", "ArchiveDownloader", "readFully(InputStream)"]), body),
      h("div", { class: "splitter", role: "separator", "aria-orientation": "vertical", tabindex: "0", "aria-label": "Resize call stack" }),
      stack),
  ];
  function sframe(cls, c, m, w, extra, sel) {
    return h("div", { class: "sframe " + cls, role: "option", "aria-selected": String(!!sel), tabindex: sel ? "0" : "-1" },
      h("span", { class: "dotm" }), h("span", { class: "m" }, c + ".", h("b", null, m)), h("span", { class: "w" }, h("span", null, w), h("span", null, extra)));
  }
  function peek() {
    return h("div", { class: "peek", role: "region", "aria-label": "Peek: buffer" },
      h("div", { class: "peek-h" }, h("b", null, "buffer"), h("span", { class: "dim" }, "ByteArrayOutputStream"), h("code", { class: "dim expert-only" }, "0x7f01b8"),
        h("span", { class: "grow" }),
        h("div", { class: "peek-tabs", role: "tablist" }, h("button", { role: "tab", "aria-selected": "true" }, "Fields"), h("button", { role: "tab", "aria-selected": "false" }, "Kept alive by"), h("button", { role: "tab", "aria-selected": "false" }, "Similar objects"))),
      h("div", { class: "ptree" },
        h("div", null, h("span", { class: "ind" }, "▾"), h("span", { class: "f" }, "buf "), h("span", { class: "v" }, "byte[536,870,912]"), h("span", { class: "b" }, "512 MB")),
        h("div", null, h("span", { class: "ind" }), h("span", { class: "ind" }), h("span", { class: "f" }, "first bytes "), h("span", { class: "v" }, "50 4B 03 04 14 00 08 00"), h("span", { class: "dim", style: "font-family:var(--font-ui);font-size:12px;margin-left:8px" }, "looks like a ZIP file")),
        h("div", null, h("span", { class: "ind" }), h("span", { class: "f" }, "count "), h("span", { class: "v" }, "536,870,912")),
        h("div", null, h("span", { class: "ind" }), h("span", { class: "f" }, "closed "), h("span", { class: "v" }, "false"))),
      h("div", { class: "honest" }, "Values come from the dump and are shown as plain text. “Kept alive by” needs the retention data from the next engine release."));
  }
}

/* ---------- palette ---------- */
function renderPalette() {
  const q = $("#palInput").value;
  const mark = (s) => {
    const i = s.toLowerCase().indexOf(q.toLowerCase());
    return i < 0 || !q ? [s] : [s.slice(0, i), h("mark", null, s.slice(i, i + q.length)), s.slice(i + q.length)];
  };
  const it = (ic, t, d, sel) => h("div", { class: "pal-it", role: "option", "aria-selected": String(!!sel) }, icon(ic, "i dim"), h("span", { class: "t" }, mark(t)), h("span", { class: "d" }, d));
  const list = $("#palList");
  list.replaceChildren(
    h("div", { class: "pal-g" }, "On the crashed stack"),
    it("crashed", "ArchiveDownloader.readFully", "download-worker-3, line 88", true),
    h("div", { class: "pal-g" }, "Code"),
    it("code", "readFully(InputStream in)", "ArchiveDownloader.java:83"),
    it("code", "readFully usages", "2 places, best effort"),
    h("div", { class: "pal-g" }, "Commands"),
    it("cmd", "Show crash site", "Ctrl Shift C"),
    it("spark", "Ask AI about readFully", "Ctrl I"),
    it("thread", "Threads: group by pool", ""),
  );
}
$("#openPalette").onclick = () => { $("#palette").hidden = false; renderPalette(); $("#palInput").focus(); };
$("#palInput").oninput = renderPalette;
$("#palette").onclick = (e) => { if (e.target.id === "palette") $("#palette").hidden = true; };
addEventListener("keydown", (e) => {
  if (e.ctrlKey && e.key.toLowerCase() === "k") { e.preventDefault(); $("#openPalette").click(); }
  if (e.key === "Escape") $("#palette").hidden = true;
  if (e.ctrlKey && ["1", "2", "3"].includes(e.key)) { e.preventDefault(); go(["story", "threads", "code"][+e.key - 1]); }
});

/* ---------- tree keyboard: roving focus over visible rows ---------- */
document.addEventListener("keydown", (e) => {
  const cur = document.activeElement;
  if (!cur || !cur.closest(".tree")) return;
  const rows = [...cur.closest(".tree").querySelectorAll(".fr, .fold-h")];
  const i = rows.indexOf(cur.closest(".fr, .fold-h"));
  if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); const n = rows[Math.max(0, Math.min(rows.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))]; n.tabIndex = 0; n.focus(); }
  if ((e.key === "ArrowRight" || e.key === "ArrowLeft" || e.key === "Enter") && cur.classList.contains("fold-h")) cur.click();
});

/* ---------- routing ---------- */
function go(v) { location.hash = v; }
function render() {
  const v = (location.hash || "#story").slice(1);
  state.view = v === "palette" ? "story" : v;
  const shell = $("#shell");
  const base = state.view.startsWith("threads") || state.view === "flow" ? "threads" : state.view === "code" ? "code" : "story";
  shell.classList.toggle("no-ai", base !== "story");
  for (const a of document.querySelectorAll(".activity a")) a.toggleAttribute("aria-current", a.dataset.view === base), a.dataset.view === base && a.setAttribute("aria-current", "page");
  $("#side").replaceChildren(...(base === "threads" ? sideThreads() : base === "code" ? sideExplorer() : sideAnalysis()));
  $("#main").replaceChildren(...(state.view === "flow" ? viewFlow() : base === "threads" ? viewThreads() : base === "code" ? viewCode() : viewStory()));
  $("#ai").replaceChildren(...aiPanel());
  $("#stCursor").textContent = base === "code" ? "Ln 88, read only" : "";
  $("#palette").hidden = v !== "palette";
  if (v === "palette") renderPalette();
  const ed = document.querySelector(".ed-body");
  if (ed) ed.scrollTop = 20 * 22; // open at the crash line with its peek visible, as "Show in code" would
  const first = document.querySelector(".tree .fr, .tree .fold-h");
  if (first) first.tabIndex = 0;
}
let lastHash = null;
addEventListener("hashchange", () => {
  const v = location.hash.slice(1);
  if (v === "threads-open" && lastHash !== v) {
    state.openThreads = new Set(["dw3"]);
    state.openFolds = new Set(["dw3:4"]);
    state.openLocals = new Set(["dw3:5"]);
  }
  if (v === "threads" && lastHash !== v) { state.openThreads.clear(); state.openFolds.clear(); state.openLocals.clear(); }
  lastHash = v;
  render();
});
applyChrome();
if (location.hash === "#threads-open") dispatchEvent(new HashChangeEvent("hashchange")); else render();
