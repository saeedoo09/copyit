// copyIT's pages: home, job (one window per copy), history and settings.
// The page is chosen by ?view=…; jobs also get &id=….

import { ICONS } from "./icons.js";
import { t, setLang, num, size, speed, duration, date, reason } from "./i18n.js";

const T = window.__TAURI__;
const invoke = (cmd, args) => T.core.invoke(cmd, args);
const W = T.window.getCurrentWindow();
const LogicalSize = (T.dpi || T.window).LogicalSize;
const params = new URLSearchParams(location.search);
const VIEW = params.get("view") || "home";
const ID = Number(params.get("id") || 0);
const REPO = "https://github.com/saeedoo09/copyit";

const $ = (s, root = document) => root.querySelector(s);
const main = $("#main"), foot = $("#foot"), veil = $("#veil");
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const ic = (name, cls = "") => `<svg class="ic ${cls}" aria-hidden="true"><use href="#${name}"/></svg>`;
const base = (p) => String(p).replace(/[\\/]+$/, "").split(/[\\/]/).pop() || String(p);
const dir = (p) => { const s = String(p).replace(/[\\/]+$/, ""); const i = Math.max(s.lastIndexOf("\\"), s.lastIndexOf("/")); return i > 0 ? s.slice(0, i + (s[i - 1] === ":" ? 1 : 0)) : s; };
const secs = (st) => (st && typeof st === "object" ? st.secs_since_epoch : st) || 0;
const now = () => Math.floor(Date.now() / 1000);
// Keeps a size or a path whole inside a sentence in the other direction.
const iso = (s) => `\u2068${s}\u2069`;

document.body.insertAdjacentHTML("afterbegin", `<svg width="0" height="0" style="position:absolute" aria-hidden="true">${ICONS}</svg>`);

const ACCENTS = {
  blue: ["#005fb8", "#60cdff"], violet: ["#744da9", "#c7a6f5"], teal: ["#00777a", "#4ce0d5"],
  rose: ["#bf0077", "#ff8ccf"], orange: ["#c34a00", "#ffaa6b"], green: ["#107c10", "#6ccb5f"],
};

function fileIcon(name) {
  const ext = (String(name).match(/\.([a-z0-9]+)$/i)?.[1] || "").toLowerCase();
  if (/^(png|jpe?g|gif|webp|bmp|svg|heic|ico|tiff?|raw)$/.test(ext)) return "file-image";
  if (/^(mp4|mkv|mov|avi|webm|wmv|m4v|mp3|wav|flac|m4a)$/.test(ext)) return "file-video";
  if (/^(zip|rar|7z|tar|gz|xz|bz2|iso|cab)$/.test(ext)) return "file-archive";
  if (/^(js|ts|rs|py|c|cpp|h|cs|java|go|html|css|json|xml|yml|yaml|toml|sh|ps1|bat)$/.test(ext)) return "file-code";
  if (/^(txt|md|docx?|pdf|rtf|odt|xlsx?|pptx?|csv|log)$/.test(ext)) return "file-text";
  return "file";
}

// --------------------------------------------------------------- appearance

let BOOT = null;
let S = null;

function applySettings() {
  setLang(S.lang);
  const root = document.documentElement;
  if (S.theme === "light" || S.theme === "dark") root.dataset.theme = S.theme;
  else delete root.dataset.theme;
  const pair = S.accent === "windows" ? BOOT.accent : ACCENTS[S.accent];
  if (pair) root.style.setProperty("--ac", `light-dark(${pair[0]},${pair[1]})`);
  else root.style.removeProperty("--ac");
  root.classList.toggle("solid", !S.transparent || BOOT.platform !== "windows");
  $("#bmin").title = t("minimize");
  $("#bclose").title = t("close_win");
  $("#bmin").setAttribute("aria-label", t("minimize"));
  $("#bclose").setAttribute("aria-label", t("close_win"));
}

function setTitle(text) {
  $("#wtitle").textContent = text;
  document.title = text;
  W.setTitle(text).catch(() => {});
}

// The window keeps its width; its height follows the content.
let lastFit = 0;
async function fit() {
  if (VIEW === "settings") return;
  await new Promise(requestAnimationFrame);
  document.body.classList.add("measuring");
  const h = 40 + main.offsetHeight + (foot.hidden ? 0 : foot.offsetHeight);
  document.body.classList.remove("measuring");
  const target = Math.round(Math.max(360, Math.min(h + 1, screen.availHeight * 0.9)));
  if (Math.abs(target - lastFit) < 4) return;
  lastFit = target;
  W.setSize(new LogicalSize(620, target)).catch(() => {});
}

// --------------------------------------------------------------- actions

const ACT = {};
document.addEventListener("click", (e) => {
  const el = e.target.closest("[data-act]");
  if (!el || el.disabled || el.tagName === "SELECT" || el.type === "checkbox" || el.type === "radio") return;
  ACT[el.dataset.act]?.(el, e);
});
document.addEventListener("change", (e) => {
  const el = e.target.closest("[data-act]");
  if (el && (el.tagName === "SELECT" || el.type === "checkbox" || el.type === "radio")) ACT[el.dataset.act]?.(el, e);
});
ACT.minimize = () => W.minimize();
ACT.close = () => W.close();
ACT.settings = () => invoke("open_page", { page: "settings" }).catch(() => {});
ACT.history = () => invoke("open_page", { page: "history" }).catch(() => {});
ACT.openDest = (el) => invoke("open_folder", { path: el.dataset.path });
ACT.url = (el) => invoke("open_url", { url: el.dataset.url });
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && !veil.hidden) $("[data-esc]", veil)?.click();
});

function showVeil(html) {
  veil.innerHTML = html;
  veil.hidden = false;
}
function hideVeil() {
  veil.hidden = true;
  veil.innerHTML = "";
}

const toggle = (act, on, label = "", extra = "") =>
  `<label class="toggle"><input type="checkbox" data-act="${act}" ${on ? "checked" : ""} ${extra}><span class="sw"></span>${label ? `<span>${label}</span>` : ""}</label>`;
const select = (act, value, options, label) =>
  `<div class="sel"><select data-act="${act}" aria-label="${esc(label)}">${options.map(([v, l]) => `<option value="${v}" ${v === value ? "selected" : ""}>${esc(l)}</option>`).join("")}</select>${ic("chevron-down")}</div>`;

// ------------------------------------------------------ the confirm step
// Used by the home window and by job windows opened with "Copy to…".

const C = { sources: [], mode: "copy", dest: "", stat: null, statKey: "" };

async function countSources() {
  const key = C.sources.join("\n");
  if (key === C.statKey) return;
  C.statKey = key;
  C.stat = null;
  try {
    const st = await invoke("stat_paths", { paths: C.sources });
    if (C.statKey === key) {
      C.stat = st;
      const el = $("#csum");
      if (el) el.innerHTML = confirmSummary();
    }
  } catch {
    if (C.statKey === key) C.statKey = "";
  }
}

function confirmSummary() {
  if (!C.stat) return esc(t("counting"));
  const plus = C.stat.partial ? "+" : "";
  return `<span class="n">${esc(t("files", C.stat.files))}${plus}</span> · <span class="n">${esc(size(C.stat.bytes))}${plus}</span>`;
}

function confirmHTML() {
  const one = C.sources.length === 1;
  const title = one ? base(C.sources[0]) : t("items", C.sources.length);
  const places = (S.recentPlaces || []).slice(0, 3);
  return `
  <div class="head"><div class="badge">${ic(C.mode === "move" ? "folder-input" : "copy", "ic20")}</div>
    <div style="flex:1"><h2 class="${one ? "path" : ""}" title="${esc(C.sources.join("\n"))}">${esc(title)}</h2>
      <div class="route" id="csum">${confirmSummary()}</div></div>
    <div class="seg" role="group">
      <button data-act="cmode" data-v="copy" aria-pressed="${C.mode === "copy"}">${ic("copy")}${esc(t("copy"))}</button>
      <button data-act="cmode" data-v="move" aria-pressed="${C.mode === "move"}">${ic("scissors")}${esc(t("move"))}</button>
    </div></div>
  <div class="lbl">${esc(t("to"))}</div>
  <div class="dest ${C.dest ? "" : "none"}">${ic(C.dest ? "folder" : "folder-open", "ic20")}
    <span class="fn ${C.dest ? "path" : ""}" title="${esc(C.dest)}">${esc(C.dest || t("choose_dest"))}</span>
    <button class="b sm" data-act="cpick">${ic("folder-open")}${esc(t("choose_dest"))}</button></div>
  ${places.length ? `<div class="lbl">${esc(t("recent_places"))}</div><div class="places">${places.map((p) =>
    `<button class="place" data-act="cplace" data-path="${esc(p)}" aria-pressed="${p === C.dest}">${ic("folder")}<span class="path">${esc(p)}</span></button>`).join("")}</div>` : ""}`;
}

function confirmFoot(startAct, cancelAct) {
  return `<span class="sp"></span><button class="b" data-act="${cancelAct}" data-esc>${esc(t("cancel"))}</button>
    <button class="b ac" data-act="${startAct}" ${C.dest ? "" : "disabled"}>${ic("play")}${esc(t("start"))}</button>`;
}

ACT.cmode = (el) => { C.mode = el.dataset.v; RENDER(); };
ACT.cplace = (el) => { C.dest = el.dataset.path; RENDER(); };
ACT.cpick = async () => {
  const picked = await T.dialog.open({ directory: true, defaultPath: C.dest || undefined, title: t("choose_dest") }).catch(() => null);
  if (picked) { C.dest = Array.isArray(picked) ? picked[0] : picked; RENDER(); }
};

let RENDER = () => {};

// ------------------------------------------------------------------ home

const H = { history: [], update: null, updateMsg: "", interrupted: [], over: false, picking: false };

function homeRender() {
  setTitle("copyIT");
  const notices = [];
  for (const it of H.interrupted) {
    const pct = it.filesTotal ? Math.floor((it.filesDone / it.filesTotal) * 100) : 0;
    const p = t(it.mode === "move" ? "resume_p_move" : "resume_p", it.filesTotal, iso(it.dest), pct);
    notices.push(`<div class="notice warn">${ic("triangle-alert", "ic20")}<b>${esc(t("resume_t"))}</b><small>${esc(p)}</small>
      <div class="acts"><button class="b sm" data-act="rdiscard" data-id="${it.id}">${esc(t("discard"))}</button>
      <button class="b sm ac" data-act="rstart" data-id="${it.id}">${ic("play")}${esc(t("resume"))}</button></div></div>`);
  }
  if (H.update) {
    const action = BOOT.portable
      ? `<button class="b sm ac" data-act="url" data-url="${REPO}/releases/latest">${ic("external-link")}${esc(t("download_new"))}</button>`
      : `<button class="b sm ac" data-act="install">${ic("download")}${esc(t("install_update"))}</button>`;
    notices.push(`<div class="notice">${ic("download", "ic20")}<b>${esc(t("update_ready", H.update.version))}</b>
      <small>${esc(H.updateMsg)}</small><div class="acts">${action}</div></div>`);
  }

  main.className = "scroll";
  if (C.sources.length) {
    main.innerHTML = `<div class="body">${notices.join("")}${confirmHTML()}</div>`;
    foot.innerHTML = confirmFoot("hstart", "hcancel");
    foot.hidden = false;
    countSources();
  } else {
    const recent = H.history.slice(0, 5);
    main.innerHTML = `<div class="body">${notices.join("")}
      <div class="drop ${H.over ? "over" : ""}" id="drop">
        <div class="big">${ic("upload", "ic20")}</div>
        <b>${esc(t(H.over ? "drop_here" : "drop"))}</b>
        <span class="or">${esc(t("or"))}</span>
        <div class="btns"><button class="b" data-act="pickFiles">${ic("files")}${esc(t("pick_files"))}</button>
          <button class="b" data-act="pickFolder">${ic("folder-open")}${esc(t("pick_folder"))}</button></div>
      </div>
      <div class="lh"><span class="t">${esc(t("recent"))}</span><span class="sp"></span>
        ${H.history.length ? `<button class="link" data-act="history">${esc(t("view_all"))}</button>` : ""}</div>
      <div class="list">${recent.length ? recent.map(historyRow).join("") : `<div class="row empty">${esc(t("nothing_yet"))}</div>`}</div>
    </div>`;
    foot.innerHTML = `<button class="b ghost" data-act="settings">${ic("settings")}${esc(t("settings"))}</button><span class="sp"></span>
      <button class="b ghost" data-act="history">${ic("history")}${esc(t("history"))}</button>`;
    foot.hidden = false;
  }
  fit();
}

function historyRow(h) {
  const st = { finished: ["ok", "circle-check"], errors: ["bad", "circle-alert"], cancelled: ["skip", "circle-x"] }[h.status] || ["", "circle-check"];
  const what = h.items.length === 1 ? base(h.items[0].src) : t("items", h.filesTotal || h.items.length);
  return `<button class="row hrow ${st[0]}" data-act="hopen" data-id="${h.id}">
    ${ic(h.mode === "move" ? "folder-input" : "copy", "mode")}
    <span class="fn"><span class="path">${esc(what)}</span> ${ic("arrow-right", "flip ft arrow")} <span class="path">${esc(base(h.dest))}</span>
      <small>${esc(date(h.finished))}</small></span>
    <span class="fs n">${esc(size(h.bytesDone))}</span><span class="st">${ic(st[1])}</span></button>`;
}

ACT.hopen = (el) => (VIEW === "home" ? invoke("open_page", { page: "history" }).catch(() => {}) : historyOpen(Number(el.dataset.id)));

function useSources(paths) {
  if (!paths?.length) return;
  C.sources = paths;
  C.mode = "copy";
  C.dest = "";
  C.statKey = "";
  RENDER();
}
ACT.pickFiles = async () => useSources(await T.dialog.open({ multiple: true, title: t("pick_files") }).catch(() => null));
ACT.pickFolder = async () => {
  const p = await T.dialog.open({ directory: true, multiple: true, title: t("pick_folder") }).catch(() => null);
  useSources(p && (Array.isArray(p) ? p : [p]));
};
ACT.hcancel = () => { C.sources = []; RENDER(); };
ACT.hstart = async () => {
  await invoke("job_new", { sources: C.sources, dest: C.dest, mode: C.mode });
  if (!S.recentPlaces.includes(C.dest)) S.recentPlaces = [C.dest, ...S.recentPlaces].slice(0, 3);
  C.sources = [];
  RENDER();
};
ACT.rstart = async (el) => {
  try {
    await invoke("resume_start", { id: Number(el.dataset.id) });
    H.interrupted = H.interrupted.filter((i) => i.id !== Number(el.dataset.id));
    RENDER();
  } catch { /* keep the notice so it can be tried again */ }
};
ACT.rdiscard = async (el) => {
  await invoke("resume_discard", { id: Number(el.dataset.id) });
  H.interrupted = H.interrupted.filter((i) => i.id !== Number(el.dataset.id));
  RENDER();
};
ACT.install = async (el) => {
  if (!(await invoke("update_begin"))) { H.updateMsg = t("update_busy"); RENDER(); return; }
  el.disabled = true;
  H.updateMsg = t("installing");
  RENDER();
  try {
    await H.update.downloadAndInstall();
    await T.process.relaunch();
  } catch {
    await invoke("update_release").catch(() => {});
    H.updateMsg = t("update_err");
    RENDER();
  }
};

async function checkUpdate() {
  try {
    const u = await T.updater.check();
    localStorage.setItem("lastUpdateCheck", String(Date.now()));
    return u;
  } catch { return undefined; }
}

function setDragOver(on) {
  if (H.over === on) return;
  H.over = on;
  const drop = $("#drop");
  if (!drop) return;
  drop.classList.toggle("over", on);
  const title = drop.querySelector("b");
  if (title) title.textContent = t(on ? "drop_here" : "drop");
}

async function homeStart() {
  RENDER = homeRender;
  H.interrupted = BOOT.interrupted || [];
  H.history = await invoke("history_list");
  homeRender();
  T.webview?.getCurrentWebview().onDragDropEvent((e) => {
    const type = e.payload.type;
    if (type === "enter" || type === "over") setDragOver(true);
    else if (type === "leave") setDragOver(false);
    else if (type === "drop") { setDragOver(false); useSources(e.payload.paths); }
  });
  W.onFocusChanged?.(async ({ payload }) => {
    if (payload) { H.history = await invoke("history_list"); if (!C.sources.length) homeRender(); }
  });
  const last = Number(localStorage.getItem("lastUpdateCheck") || 0);
  if (S.autoUpdate && Date.now() - last > 86400000) {
    const u = await checkUpdate();
    if (u) { H.update = u; homeRender(); }
  }
}

// ------------------------------------------------------------------- job

const J = {
  p: null, key: "", filter: "all", hist: [], lastSample: 0, stopAsk: false, closeAfter: false,
  qseq: null, prevStage: null, closing: false, reportCopied: false, polling: false, pollFails: 0,
};

const RUNNING = new Set(["waiting", "running"]);

async function jobTick() {
  if (J.polling || J.closing) return;
  J.polling = true;
  try {
    let p;
    try {
      p = await invoke("job_poll", { id: ID });
    } catch (e) {
      J.pollFails++;
      const msg = String(e?.message ?? e);
      if (msg.includes("no such job") || J.pollFails >= 8) return closeNow();
      return;
    }
    if (J.closing) return;
    J.pollFails = 0;
    const first = !J.p;
    J.p = p;
    if (p.stage === "confirm" || p.stage === "cut") {
      if (first) { C.mode = p.mode; C.dest = p.dest || ""; }
      if (p.sources.join("\n") !== C.sources.join("\n")) { C.sources = p.sources; countSources(); }
    }
    if (p.stage === "running" && p.snapshot && p.snapshot.phase !== "scanning" && (Date.now() - J.lastSample >= 1000)) {
      J.lastSample = Date.now();
      J.hist.push(p.snapshot && !p.snapshot.paused && !p.question ? p.snapshot.speed : 0);
      if (J.hist.length > 60) J.hist.shift();
    }
    if (J.prevStage !== "done" && p.stage === "done") {
      if (J.closeAfter || (p.whenDone === "close" && p.summary?.status === "finished")) return closeNow();
    }
    if (p.stage === "error" && J.closeAfter) return closeNow();
    J.prevStage = p.stage;
    const key = [p.stage, p.question?.[0] ?? "", J.filter, J.stopAsk, p.summary?.finished ?? "", !!p.shutdownAt, p.failed.length, S.lang, p.sources.length, J.reportCopied].join("|");
    if (key !== J.key) { J.key = key; jobRender(); } else jobUpdate();
    taskbar(p);
  } finally {
    J.polling = false;
  }
}

async function closeNow() {
  if (J.closing) return;
  J.closing = true;
  await invoke("job_forget", { id: ID }).catch(() => {});
  W.destroy();
}

function taskbar(p) {
  let status = "none", progress = 0;
  if (p.stage === "waiting" || (p.stage === "running" && (!p.snapshot || p.snapshot.phase === "scanning"))) status = "indeterminate";
  else if (p.stage === "running") {
    status = p.question || p.snapshot.paused ? "paused" : p.snapshot.failed ? "error" : "normal";
    progress = Math.floor(p.snapshot.fraction * 100);
  }
  const k = status + progress;
  if (k === J.taskbar) return;
  J.taskbar = k;
  W.setProgressBar({ status, progress }).catch(() => {});
}

function jobRender() {
  const p = J.p;
  main.className = "scroll";
  if (p.stage === "confirm") return jobConfirm();
  if (p.stage === "cut") return jobCut();
  if (p.stage === "error") return jobError();
  if (p.stage === "done") return jobDone();
  return jobRunning();
}

function jobConfirm() {
  setTitle(`copyIT · ${t(C.mode === "move" ? "move_t" : "copy_t")}`);
  main.innerHTML = `<div class="body">${confirmHTML()}</div>`;
  foot.innerHTML = confirmFoot("jstart", "close");
  foot.hidden = false;
  hideVeil();
  fit();
}
RENDER = () => (VIEW === "job" ? jobRender() : VIEW === "home" ? homeRender() : null);
ACT.jstart = async () => {
  try {
    await invoke("job_start", { id: ID, dest: C.dest, mode: C.mode, dontAsk: false });
    J.key = "";
  } catch { /* stay on the confirm page */ }
};

function jobCut() {
  setTitle("copyIT");
  const n = C.sources.length;
  main.innerHTML = `<div class="body">
    <div class="head"><div class="badge">${ic("scissors", "ic20")}</div><div><h2>${esc(t("cut_t"))}</h2>
      <div class="route">${esc(t("cut_p"))} · <span class="n">${esc(t("items", n))}</span></div>
      <div class="route">${esc(t("to"))} <span class="chip">${ic("folder")}<span>${esc(p_dest())}</span></span></div></div></div>
    <label class="opt"><input type="radio" name="cut" value="move" checked><b>${esc(t("move"))}</b><small>${esc(t("cut_move_s"))}</small></label>
    <label class="opt"><input type="radio" name="cut" value="copy"><b>${esc(t("copy"))}</b><small>${esc(t("cut_copy_s"))}</small></label>
    <div style="margin-top:14px">${toggle("noop", false, esc(t("dont_ask")), 'id="dontask"')}</div>
  </div>`;
  foot.innerHTML = `<span class="sp"></span><button class="b" data-act="close" data-esc>${esc(t("cancel"))}</button>
    <button class="b ac" data-act="cutgo">${esc(t("cont"))}</button>`;
  foot.hidden = false;
  hideVeil();
  fit();
}
const p_dest = () => J.p?.dest || "";
ACT.cutgo = async () => {
  const mode = $("input[name=cut]:checked").value;
  try {
    await invoke("job_start", { id: ID, dest: p_dest(), mode, dontAsk: $("#dontask").checked });
    J.key = "";
  } catch { /* stay on the cut page */ }
};

function jobError() {
  setTitle("copyIT");
  const e = J.p.startError || { kind: "empty" };
  const msg = e.kind === "dest_inside_source" ? t("se_inside") : e.kind === "bad_destination" ? `${t("se_dest")} (${e.code})` : t("se_empty");
  main.innerHTML = `<div class="body"><div class="errbox"><div class="badge">${ic("circle-x", "ic20")}</div>
    <div><h2>${esc(t("se_t"))}</h2><p>${esc(msg)}</p>
    ${e.source ? `<div class="route"><span class="chip">${ic("folder")}<span>${esc(e.source)}</span></span></div>` : ""}</div></div></div>`;
  foot.innerHTML = `<span class="sp"></span><button class="b ac" data-act="close" data-esc>${esc(t("close"))}</button>`;
  foot.hidden = false;
  hideVeil();
  fit();
}

function routeHTML(p) {
  const from = p.sources.length ? dir(p.sources[0]) : "";
  return `<div class="route"><span>${esc(t("from"))}</span>
    <span class="chip" title="${esc(from)}">${ic("folder")}<span>${esc(from)}</span></span>
    ${ic("arrow-right", "flip")}
    <span class="chip" title="${esc(p.dest || "")}">${ic("hard-drive")}<span>${esc(p.dest || "")}</span></span></div>`;
}

function jobRunning() {
  const p = J.p;
  const move = p.mode === "move";
  setTitle(`copyIT · ${t(move ? "move_t" : "copy_t")}`);
  main.className = "scroll fill";
  main.innerHTML = `<div class="body" style="display:flex;flex-direction:column;flex:1;min-height:0">
    <div class="head"><div class="badge">${ic(move ? "folder-input" : "copy", "ic20")}</div>
      <div><h2 id="jt"></h2>${routeHTML(p)}</div></div>
    <div class="prog"><span class="pct n" id="pct">0%</span><span class="pstat" id="pst"></span></div>
    <div class="track" id="trk"><i></i></div>
    <div id="cur"></div>
    <div class="stats">
      <div class="stat">${ic("gauge", "ic20")}<b class="n" id="spd">—</b><span>${esc(t("speed"))}</span></div>
      <div class="stat">${ic("clock", "ic20")}<b class="n" id="eta">—</b><span>${esc(t("left"))}</span></div>
      <div class="stat">${ic("files", "ic20")}<b class="n" id="cnt">—</b><span>${esc(t("items_l"))}</span></div>
    </div>
    <div class="chart"><svg id="g"></svg></div>
    <div class="opts">
      ${toggle("jverify", move || p.verify, esc(t(move ? "verify_move" : "verify")), `id="vf" ${move ? "disabled" : ""}`)}
      ${select("jwhen", p.whenDone, [["nothing", t("w_nothing")], ["close", t("w_close")], ["shutdown", t("w_off")]], t("g_when"))}
    </div>
    <div class="lh"><span class="t">${esc(t("files_l"))}</span><span class="sp"></span>
      <div class="seg" role="group">
        <button data-act="flt" data-v="all" aria-pressed="${J.filter === "all"}">${esc(t("all"))}&nbsp;<span class="n" id="nall"></span></button>
        <button data-act="flt" data-v="bad" aria-pressed="${J.filter === "bad"}">${esc(t("errs"))}&nbsp;<span class="n" id="nbad"></span></button></div></div>
    <div class="list files" id="fl"></div>
  </div>`;
  foot.innerHTML = `<button class="b ghost" data-act="jskip" id="bsk">${ic("skip-forward", "flip")}${esc(t("skip"))}</button>
    <span class="sp"></span>
    <button class="b" data-act="jstop">${esc(t("cancel"))}</button>
    <button class="b ac" data-act="jpause" id="bpp"></button>`;
  foot.hidden = false;
  jobQuestion();
  jobUpdate();
  fit();
}

function jobUpdate() {
  const p = J.p;
  if (p.stage === "done") return doneCountdown();
  if (p.stage !== "running" && p.stage !== "waiting") return;
  const s = p.snapshot;
  const scanning = !s || s.phase === "scanning";
  const waiting = p.stage === "waiting";
  const paused = !!s?.paused;
  const files = s?.filesTotal ?? s?.files_total ?? 0;
  const snap = s ? {
    filesTotal: s.files_total, filesDone: s.files_done, bytesTotal: s.bytes_total, bytesCopied: s.bytes_copied,
    fraction: s.fraction, speed: s.speed, eta: s.eta_secs, failed: s.failed, current: s.current,
  } : null;
  $("#jt").textContent = t(p.mode === "move" ? "moving" : "copying", files || p.sources.length);
  $(".prog").style.visibility = waiting || scanning ? "hidden" : "";
  $("#win").classList.toggle("paused", paused);
  const pct = snap && !scanning ? Math.floor(snap.fraction * 100) : 0;
  $("#pct").textContent = `${pct}%`;
  $("#trk").classList.toggle("indet", waiting || scanning);
  $("#trk i").style.width = `${pct}%`;
  $("#pst").innerHTML = snap && !scanning
    ? `${t("of", num(snap.filesDone), esc(t("items", snap.filesTotal)))} · <span class="n">${esc(size(snap.bytesCopied))} / ${esc(size(snap.bytesTotal))}</span>`
    : "";

  let cur = "";
  if (waiting) cur = `<div class="status">${ic("clock")}${esc(t("waiting"))}</div>`;
  else if (scanning) cur = `<div class="status">${ic("layers")}${esc(t("preparing", files))}</div>`;
  else if (s.phase === "finishing") cur = `<div class="status">${ic("check")}${esc(t("finishing"))}</div>`;
  else if (snap.current.length) {
    const c = snap.current[0];
    const extra = snap.current.length > 1 ? ` <span class="ft n">+${snap.current.length - 1}</span>` : "";
    const stage = paused ? t("paused") : t(c.stage === "verifying" ? "stage_verify" : "stage_copy");
    cur = `<div class="cur">${ic(fileIcon(c.src))}<span class="nm" title="${esc(c.src)}">${esc(base(c.src))}${extra}</span>
      <span class="n">${esc(size(c.done))} / ${esc(size(c.size))}</span>
      <span class="stg ${c.stage === "verifying" && !paused ? "v" : ""}">${esc(stage)}</span></div>`;
  } else if (paused) cur = `<div class="status warn">${ic("pause")}${esc(t("paused"))}</div>`;
  if ($("#cur").innerHTML !== cur) $("#cur").innerHTML = cur;

  $("#spd").textContent = snap && !scanning && !paused ? speed(snap.speed) : "—";
  $("#eta").textContent = snap?.eta != null && !paused ? duration(snap.eta) : "—";
  $("#cnt").textContent = snap && !scanning ? `${num(snap.filesDone)} / ${num(snap.filesTotal)}` : num(files);
  drawChart();

  const vf = $("#vf");
  if (vf && document.activeElement !== vf && p.mode !== "move") vf.checked = p.verify;
  const sel = $("select[data-act=jwhen]");
  if (sel && document.activeElement !== sel) sel.value = p.whenDone;

  const bad = p.recent.filter((r) => r.outcome.kind === "failed");
  $("#nall").textContent = num(snap ? snap.filesDone : 0);
  $("#nbad").textContent = num(snap ? snap.failed : 0);
  const rows = [];
  if (J.filter === "all" && snap) for (const c of snap.current) rows.push(runRow(c, paused));
  const list = (J.filter === "bad" ? bad : p.recent).slice().reverse();
  for (const r of list) rows.push(doneRow(r));
  const html = rows.join("") || `<div class="row empty">${esc(t(J.filter === "bad" ? "errs" : "st_wait"))}</div>`;
  if ($("#fl").innerHTML !== html) $("#fl").innerHTML = html;

  $("#bsk").disabled = !snap?.current.length;
  const bpp = $("#bpp");
  bpp.innerHTML = paused ? `${ic("play")}${esc(t("resume_btn"))}` : `${ic("pause")}${esc(t("pause"))}`;
  bpp.disabled = waiting || scanning;
  bpp.dataset.paused = paused;
}

function runRow(c, paused) {
  return `<div class="row run">${ic(fileIcon(c.src))}<span class="fn" title="${esc(c.src)}">${esc(base(c.src))}</span>
    <span class="fs n">${esc(size(c.size))}</span><span class="st">${paused ? ic("pause") : "<i></i>"}</span></div>`;
}

function doneRow(r) {
  const o = r.outcome;
  let cls = "ok", st = ic("check"), fs = `<span class="n">${esc(size(r.size))}</span>`;
  if (o.kind === "failed") { cls = "bad"; st = ic("circle-x"); fs = esc(reason(o.reason)); }
  else if (o.kind === "skipped") { cls = "skip"; st = ic("skip-forward", "flip"); fs = esc(t("st_skip")); }
  else if (o.kind === "copied" && o.verified) st = ic("shield-check");
  return `<div class="row ${cls}">${ic(fileIcon(r.src))}<span class="fn" title="${esc(r.src)}">${esc(base(r.src))}</span>
    <span class="fs">${fs}</span><span class="st">${st}</span></div>`;
}

function drawChart() {
  const g = $("#g");
  if (!g) return;
  const Wd = g.clientWidth, Ht = g.clientHeight;
  if (!Wd) return;
  const n = 60, h = J.hist.slice(-n);
  const peak = Math.max(1, ...h);
  const step = niceStep(peak);
  const max = Math.max(step * 1.15, peak * 1.15);
  const x = (i) => Wd * (i + (n - h.length)) / (n - 1);
  const y = (v) => Ht - 4 - (Ht - 14) * v / max;
  if (!h.length) { g.innerHTML = ""; return; }
  const pts = h.map((v, i) => `${x(i).toFixed(1)},${y(v).toFixed(1)}`);
  g.innerHTML = `<defs><linearGradient id="gf" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="var(--ac)" stop-opacity=".28"/><stop offset="1" stop-color="var(--ac)" stop-opacity="0"/></linearGradient></defs>
    ${peak > 1 ? `<line x1="0" x2="${Wd}" y1="${y(step)}" y2="${y(step)}" stroke="var(--stroke2)" stroke-dasharray="2 4"/>
    <text x="6" y="${y(step) - 4}" font-size="11" fill="var(--ink3)">${esc(speed(step))}</text>` : ""}
    <path d="M${x(0)},${Ht}L${pts.join("L")}L${x(h.length - 1)},${Ht}Z" fill="url(#gf)"/>
    <polyline points="${pts.join(" ")}" fill="none" stroke="var(--ac)" stroke-width="1.6" stroke-linejoin="round"/>
    <circle cx="${x(h.length - 1)}" cy="${y(h.at(-1))}" r="3" fill="var(--ac)"/>`;
}

// A round speed (1, 2 or 5 × a power of 1024 or 10) below the peak, for the guide line.
function niceStep(peak) {
  const unit = 1024 ** Math.max(0, Math.floor(Math.log(peak) / Math.log(1024)));
  const v = peak / unit;
  const mag = 10 ** Math.floor(Math.log10(v));
  const f = v / mag;
  return (f >= 5 ? 5 : f >= 2 ? 2 : 1) * mag * unit;
}

new ResizeObserver(() => drawChart()).observe(document.body);

ACT.flt = (el) => { J.filter = el.dataset.v; J.key = ""; jobRender(); };
ACT.jverify = (el) => invoke("job_control", { id: ID, action: "verify", on: el.checked });
ACT.jwhen = (el) => invoke("job_control", { id: ID, action: "when_done", value: el.value });
ACT.jskip = () => {
  const c = J.p.snapshot?.current?.[0];
  if (c) invoke("job_control", { id: ID, action: "skip", index: c.index });
};
ACT.jpause = (el) => invoke("job_control", { id: ID, action: el.dataset.paused === "true" ? "resume" : "pause" });
ACT.jstop = () => { J.stopAsk = true; J.key = ""; jobRender(); };
ACT.stopNo = () => { J.stopAsk = false; J.closeAfter = false; J.key = ""; jobRender(); };
ACT.stopYes = async () => {
  J.stopAsk = false;
  J.key = "";
  await invoke("job_control", { id: ID, action: "cancel" });
};

// Questions from the copy, and the "Stop copying?" dialog.
function jobQuestion() {
  const q = J.p.question;
  if (J.stopAsk) return showVeil(stopDialog());
  if (!q) { J.qseq = null; return hideVeil(); }
  const [seq, ques] = q;
  J.qseq = seq;
  if (ques.type === "conflict") showVeil(conflictDialog(ques.conflict));
  else if (ques.type === "error") showVeil(errorDialog(ques.failure));
  else if (ques.type === "space") showVeil(spaceDialog(ques));
}

function dialog(body, buttons) {
  return `<div class="dlg" role="dialog" aria-modal="true" aria-labelledby="dlgt"><div class="body">${body}</div>
    <div class="foot"><span class="sp"></span>${buttons}</div></div>`;
}

function stopDialog() {
  return dialog(`<h3 id="dlgt">${esc(t("stop_t"))}</h3><p>${esc(t("stop_p"))}</p>`,
    `<button class="b" data-act="stopYes">${esc(t("stop"))}</button>
     <button class="b ac" data-act="stopNo" data-esc>${esc(t("keep_copying"))}</button>`);
}

function keepBothName(name) {
  const m = name.match(/^(.*?)(\.[^.]*)?$/);
  return `${m[1]} (2)${m[2] || ""}`;
}

function conflictDialog(c) {
  const sm = secs(c.src.modified), dm = secs(c.dst.modified);
  const name = base(c.dst.path);
  const info = (f, m) => `<div class="k"><span class="n">${esc(size(f.size))}</span>${m ? ` · ${esc(date(m))}` : ""}</div>`;
  return dialog(`<h3 id="dlgt">${esc(t("c_t"))}</h3><p>${esc(t("c_p", c.total))}</p>
    <div class="cmp">
      <div>${sm > dm ? `<span class="new">${esc(t("newer"))}</span>` : ""}<div class="k">${esc(t("c_src"))}</div>
        <div class="v" title="${esc(c.src.path)}">${esc(base(c.src.path))}</div>${info(c.src, sm)}</div>
      <div>${dm > sm ? `<span class="new">${esc(t("newer"))}</span>` : ""}<div class="k" title="${esc(dir(c.dst.path))}">${esc(t("c_dst", base(dir(c.dst.path))))}</div>
        <div class="v" title="${esc(c.dst.path)}">${esc(name)}</div>${info(c.dst, dm)}</div>
    </div>
    <label class="opt"><input type="radio" name="cf" value="replace_if_newer" checked><b>${esc(t("o_newer"))}</b><small>${esc(t("o_newer_s"))}</small></label>
    <label class="opt"><input type="radio" name="cf" value="replace"><b>${esc(t("o_replace"))}</b><small>${esc(t("o_replace_s"))}</small></label>
    <label class="opt"><input type="radio" name="cf" value="skip"><b>${esc(t("o_skip"))}</b><small>${esc(t("o_skip_s"))}</small></label>
    <label class="opt"><input type="radio" name="cf" value="keep_both"><b>${esc(t("o_both"))}</b><small class="path">${esc(keepBothName(name))}</small></label>
    ${c.total > 1 ? `<div style="margin-top:14px">${toggle("noop", true, esc(t("c_all", c.total)), 'id="cfall"')}</div>` : ""}`,
  `<button class="b" data-act="qcancel" data-esc>${esc(t("cancel"))}</button>
   <button class="b ac" data-act="qconflict">${esc(t("cont"))}</button>`);
}

function errorDialog(f) {
  return dialog(`<h3 id="dlgt">${esc(t("e_t"))}</h3><p>${esc(reason(f.reason))}</p>
    <div class="fileline">${ic(fileIcon(f.src))}<span class="path" title="${esc(f.src)}">${esc(f.src)}</span></div>`,
  `<button class="b" data-act="qcancel" data-esc>${esc(t("stop_copy"))}</button>
   <button class="b" data-act="qanswer" data-v="skip">${esc(t("skip"))}</button>
   <button class="b ac" data-act="qanswer" data-v="retry">${ic("rotate-cw")}${esc(t("retry"))}</button>`);
}

function spaceDialog(q) {
  return dialog(`<h3 id="dlgt">${esc(t("s_t"))}</h3><p>${esc(t("s_p", iso(size(q.need)), iso(q.drive), iso(size(q.free))))}</p>`,
    `<button class="b" data-act="qcancel" data-esc>${esc(t("cancel"))}</button>
     <button class="b" data-act="qanswer" data-v="start_anyway">${esc(t("start_anyway"))}</button>
     <button class="b ac" data-act="qanswer" data-v="retry">${ic("rotate-cw")}${esc(t("retry"))}</button>`);
}

async function answer(value) {
  const seq = J.qseq;
  try {
    await invoke("job_answer", { id: ID, seq, answer: value });
    hideVeil();
  } catch { /* keep the prompt visible for another try */ }
}
ACT.qanswer = (el) => answer(el.dataset.v);
ACT.qcancel = () => answer(J.p.question?.[1].type === "conflict" ? { answer: "cancel" } : "cancel");
ACT.qconflict = () => answer({ answer: "choose", choice: $("input[name=cf]:checked", veil).value, apply_all: $("#cfall", veil)?.checked ?? false });

// The finished job.
function doneHTML(h, live) {
  const move = h.mode === "move";
  const kind = h.status === "cancelled" ? "stop" : h.status === "errors" ? "err" : "ok";
  const title = kind === "stop" ? t(move ? "d_stop_move" : "d_stop") : kind === "err" ? t(move ? "d_err_move" : "d_err") : t(move ? "d_move" : "d_copy");
  const body = t(move ? "d_p_move" : "d_p", h.filesDone, h.filesTotal, iso(size(h.bytesDone)), iso(h.dest));
  const icon = kind === "stop" ? "circle-x" : kind === "err" ? "triangle-alert" : "check";
  const groups = new Map();
  for (const f of h.failed) {
    const k = reason(f.reason);
    if (!groups.has(k)) groups.set(k, []);
    groups.get(k).push(f);
  }
  return `
    <div class="done ${kind === "ok" ? "" : kind}"><div class="badge">${ic(icon)}</div>
      <div><h2>${esc(title)}</h2><p class="sel-text">${esc(body)}</p></div></div>
    <div id="sd"></div>
    <div class="stats">
      <div class="stat">${ic("gauge", "ic20")}<b class="n">${h.avgSpeed ? esc(speed(h.avgSpeed)) : "—"}</b><span>${esc(t("avg"))}</span></div>
      <div class="stat">${ic("shield-check", "ic20")}<b class="n">${h.verified ? num(h.verified) : "—"}</b><span>${esc(t("verified"))}</span></div>
      <div class="stat">${ic("clock", "ic20")}<b class="n">${esc(duration(h.activeSecs))}</b><span>${esc(t("took"))}</span></div>
    </div>
    ${h.failed.length ? `<div class="lh"><span class="t">${esc(t("failed_t", h.failed.length))}</span><span class="sp"></span>
      ${live ? `<button class="b sm" data-act="retryAll">${ic("rotate-cw")}${esc(t("retry_all"))}</button>` : ""}</div>
      ${[...groups].map(([r, fs]) => `<div class="grp"><div class="gh">${ic("circle-alert")}<span>${esc(r)}</span> <span class="n">(${num(fs.length)})</span></div>
        ${fs.map((f) => `<div class="prob">${ic(fileIcon(f.src), "ic20")}<b title="${esc(f.src)}">${esc(base(f.src))}</b><small title="${esc(f.src)}">${esc(dir(f.src))}</small>
          ${live ? `<button class="b sm" data-act="retryOne" data-src="${esc(f.src)}">${ic("rotate-cw")}${esc(t("retry"))}</button>` : ""}</div>`).join("")}</div>`).join("")}` : ""}`;
}

function report(h) {
  const move = h.mode === "move";
  const kind = h.status === "cancelled" ? (move ? "d_stop_move" : "d_stop") : h.status === "errors" ? (move ? "d_err_move" : "d_err") : (move ? "d_move" : "d_copy");
  const lines = [
    `copyIT: ${t(kind)}`,
    t(move ? "d_p_move" : "d_p", h.filesDone, h.filesTotal, size(h.bytesDone), h.dest),
    `${t("avg")}: ${h.avgSpeed ? speed(h.avgSpeed) : "—"} · ${t("verified")}: ${num(h.verified)} · ${t("took")}: ${duration(h.activeSecs)}`,
  ];
  if (h.failed.length) {
    lines.push("", `${t("failed_t", h.failed.length)}:`);
    const groups = new Map();
    for (const f of h.failed) {
      const k = reason(f.reason);
      if (!groups.has(k)) groups.set(k, []);
      groups.get(k).push(f.src);
    }
    for (const [r, fs] of groups) { lines.push(`${r}:`); for (const f of fs) lines.push(`  ${f}`); }
  }
  return lines.join("\r\n");
}

function jobDone() {
  const h = J.p.summary;
  setTitle(`copyIT · ${t(h.mode === "move" ? "move_t" : "copy_t")}`);
  main.innerHTML = `<div class="body">${doneHTML({ ...h, failed: J.p.failed }, true)}</div>`;
  foot.innerHTML = `<button class="b ghost" data-act="report">${ic(J.reportCopied ? "check" : "clipboard-copy")}${esc(t(J.reportCopied ? "report_done" : "report"))}</button>
    <span class="sp"></span><button class="b" data-act="close">${esc(t("close"))}</button>
    <button class="b ac" data-act="openDest" data-path="${esc(h.dest)}">${ic("folder-open")}${esc(t("open_dest"))}</button>`;
  foot.hidden = false;
  hideVeil();
  doneCountdown();
  fit();
}

function doneCountdown() {
  const el = $("#sd");
  if (!el) return;
  const at = J.p.shutdownAt;
  if (!at) { el.innerHTML = ""; return; }
  const left = Math.max(0, at - now());
  el.innerHTML = `<div class="notice warn">${ic("power", "ic20")}<b>${esc(t("shutdown_in", left))}</b><small></small>
    <div class="acts"><button class="b sm ac" data-act="noShutdown">${esc(t("cancel_shutdown"))}</button></div></div>`;
}

ACT.noShutdown = async () => {
  try {
    await invoke("shutdown_abort", { id: ID });
    if (J.p) { J.p.shutdownAt = null; J.key = ""; jobRender(); }
  } catch { /* the next poll shows the state */ }
};
ACT.retryAll = () => { J.hist = []; invoke("job_retry", { id: ID, src: null }); };
ACT.retryOne = (el) => { J.hist = []; invoke("job_retry", { id: ID, src: el.dataset.src }); };
ACT.report = async () => {
  try {
    await navigator.clipboard.writeText(report({ ...J.p.summary, failed: J.p.failed }));
    J.reportCopied = true;
    jobRender();
    setTimeout(() => { J.reportCopied = false; J.key = ""; }, 2500);
  } catch { /* the clipboard is busy: nothing to do */ }
};

async function jobStart() {
  await W.onCloseRequested(async (e) => {
    if (J.closing) return;
    if (J.p && RUNNING.has(J.p.stage)) {
      e.preventDefault();
      J.stopAsk = true;
      J.closeAfter = true;
      J.key = "";
      jobRender();
      return;
    }
    J.closing = true;
    await invoke("job_forget", { id: ID }).catch(() => {});
  });
  await jobTick();
  setInterval(jobTick, 250);
}

// ---------------------------------------------------------------- history

const HI = { list: [], open: null };

function historyRender(keepScroll = false) {
  const top = main.scrollTop;
  setTitle(`copyIT · ${t("history")}`);
  main.className = "scroll";
  if (HI.open) {
    const h = HI.open;
    main.innerHTML = `<div class="body">${doneHTML(h, false)}
      <div class="lh"><span class="t">${esc(t("items_l"))}</span></div>
      <div class="list">${h.items.slice(0, 50).map((i) => `<div class="row" style="grid-template-columns:20px minmax(0,1fr)">${ic(fileIcon(i.src))}<span class="fn" title="${esc(i.src)}">${esc(i.src)}</span></div>`).join("")}</div>
      <p class="route">${esc(date(h.started))}</p></div>`;
    foot.innerHTML = `<button class="b ghost" data-act="hback">${ic("arrow-right", "back")}${esc(t("back"))}</button><span class="sp"></span>
      <button class="b" data-act="hrepeat" data-id="${h.id}">${ic("rotate-cw")}${esc(t("run_again"))}</button>
      <button class="b ac" data-act="openDest" data-path="${esc(h.dest)}">${ic("folder-open")}${esc(t("open_dest"))}</button>`;
  } else {
    main.innerHTML = `<div class="body"><div class="head"><div class="badge">${ic("history", "ic20")}</div><div><h2>${esc(t("history"))}</h2>
      <div class="route">${esc(t("g_hs"))}</div></div></div>
      <div class="list">${HI.list.length ? HI.list.map(historyRow).join("") : `<div class="row empty">${esc(t("h_empty"))}</div>`}</div></div>`;
    foot.innerHTML = `<button class="b ghost" data-act="hclear" ${HI.list.length ? "" : "disabled"}>${ic("trash-2")}${esc(t("clear_history"))}</button>
      <span class="sp"></span><button class="b" data-act="close">${esc(t("close"))}</button>`;
  }
  foot.hidden = false;
  main.scrollTop = keepScroll ? top : 0;
  fit();
}

function historyOpen(id) {
  HI.open = HI.list.find((h) => h.id === id) || null;
  historyRender();
}
ACT.hback = () => { HI.open = null; historyRender(); };
ACT.hrepeat = (el) => invoke("history_repeat", { id: Number(el.dataset.id) }).catch(() => {});
ACT.hclear = async () => {
  try {
    await invoke("history_clear");
    HI.list = [];
    historyRender();
  } catch { /* keep the list so it can be cleared again */ }
};

async function historyStart() {
  RENDER = historyRender;
  HI.list = await invoke("history_list");
  historyRender();
  W.onFocusChanged?.(async ({ payload }) => {
    if (payload && !HI.open) { HI.list = await invoke("history_list"); historyRender(true); }
  });
}

// --------------------------------------------------------------- settings

const SET = { pane: "look", updateMsg: "", update: null, err: "" };

function settingsRender(keep = false) {
  setTitle(t("set_t"));
  foot.hidden = true;
  main.className = "set";
  const pane = $(".pane", main);
  const scroll = keep && pane ? pane.scrollTop : 0;
  const active = keep && main.contains(document.activeElement) ? document.activeElement : null;
  const focus = active ? { act: active.dataset.act, k: active.dataset.k, v: active.dataset.v } : null;
  const nav = [["look", "palette", "p_look"], ["gen", "sliders-horizontal", "p_gen"], ["cpy", "copy", "p_cpy"], ["win", "app-window", "p_win"], ["abt", "info", "p_abt"]];
  main.innerHTML = `<nav class="nav">${nav.map(([k, i, l]) => `<button data-act="pane" data-v="${k}" aria-pressed="${SET.pane === k}">${ic(i)}<span>${esc(t(l))}</span></button>`).join("")}</nav>
    <div class="pane scroll"><p class="msg err" role="alert" id="seterr"${SET.err ? "" : " hidden"}>${esc(SET.err)}</p>${PANES[SET.pane]()}</div>`;
  const newPane = $(".pane", main);
  if (newPane) newPane.scrollTop = scroll;
  if (focus?.act) {
    const el = [...main.querySelectorAll("[data-act]")].find((x) =>
      x.dataset.act === focus.act && x.dataset.k === focus.k && x.dataset.v === focus.v);
    if (el) el.focus({ preventScroll: true });
  }
}

function syncSettingsDom() {
  for (const el of main.querySelectorAll('[data-act="set"][data-k]')) {
    el.setAttribute("aria-pressed", String(S[el.dataset.k] === el.dataset.v));
  }
  for (const el of main.querySelectorAll('input[data-act="setb"][data-k]')) {
    el.checked = !!S[el.dataset.k];
  }
  for (const el of main.querySelectorAll('select[data-act="sets"][data-k]')) {
    el.value = S[el.dataset.k];
  }
  const accw = main.querySelector('input[data-act="accw"]');
  if (accw) accw.checked = S.accent === "windows";
  const swatches = $("#swatches");
  if (swatches) swatches.hidden = S.accent === "windows";
}

function setSettingsError(msg) {
  SET.err = msg;
  const el = $("#seterr");
  if (el) { el.textContent = msg; el.hidden = !msg; }
}

const srow = (icon, title, sub, control, cls = "") =>
  `<div class="srow ${cls}">${ic(icon, "ic20")}<b>${title}</b><small>${sub}</small>${control}</div>`;
const seg = (key, options) =>
  `<div class="seg" role="group">${options.map(([v, l]) => `<button data-act="set" data-k="${key}" data-v="${v}" aria-pressed="${S[key] === v}">${esc(l)}</button>`).join("")}</div>`;
const sToggle = (key, label, extra = "") => toggle("setb", S[key], "", `data-k="${key}" aria-label="${esc(label)}" ${extra}`);
const sSelect = (key, options, label) => select("sets", S[key], options, label).replace('data-act="sets"', `data-act="sets" data-k="${key}"`);

const PANES = {
  look: () => `<h2>${esc(t("p_look"))}</h2>
    ${srow("languages", esc(t("lang")), esc(t("lang_s")), seg("lang", [["auto", t("like_windows")], ["ar", "العربية"], ["en", "English"]]))}
    <h3>${esc(t("theme"))}</h3>
    <div class="thm">${[["auto", "a", t("like_windows")], ["light", "l", t("light")], ["dark", "d", t("dark")]].map(([v, c, l]) =>
      `<button data-act="set" data-k="theme" data-v="${v}" aria-pressed="${S.theme === v}"><span class="mini ${c}"><i></i></span><span>${esc(l)}</span></button>`).join("")}</div>
    <h3>${esc(t("accent"))}</h3>
    ${srow("palette", esc(t("acc_w")), esc(t("acc_ws")), toggle("accw", S.accent === "windows", "", `aria-label="${esc(t("acc_w"))}"`))}
    <div class="sws" id="swatches"${S.accent === "windows" ? " hidden" : ""}>${Object.entries(ACCENTS).map(([k, [l, d]]) =>
      `<button class="sw2" data-act="set" data-k="accent" data-v="${k}" aria-pressed="${S.accent === k}" aria-label="${k}"><span style="background:light-dark(${l},${d})"></span></button>`).join("")}</div>
    <div style="height:8px"></div>
    ${srow("blend", esc(t("transparent")), esc(t("transparent_s")), sToggle("transparent", t("transparent")))}`,
  gen: () => `<h2>${esc(t("p_gen"))}</h2>
    ${srow("power", esc(t("g_when")), esc(t("g_whens")), sSelect("whenDone", [["nothing", t("wd_nothing")], ["close", t("wd_close")], ["shutdown", t("wd_off")]], t("g_when")))}
    ${srow("volume-2", esc(t("g_snd")), esc(t("g_snds")), sToggle("sound", t("g_snd")))}
    ${srow("bell", esc(t("g_ntf")), esc(t("g_ntfs")), sToggle("notifications", t("g_ntf")))}
    ${srow("layers", esc(t("g_q")), esc(t("g_qs")), sToggle("queuePerDrive", t("g_q")))}
    ${srow("history", esc(t("g_h")), esc(t("g_hs")), `<button class="b" data-act="sclear">${ic("trash-2")}${esc(t("clear_history"))}</button>`)}`,
  cpy: () => `<h2>${esc(t("p_cpy"))}</h2>
    ${srow("replace", esc(t("k_conf")), esc(t("k_confs")), sSelect("onConflict", [["ask", t("ask")], ["replace_if_newer", t("o_newer")], ["skip", t("o_skip")], ["keep_both", t("o_both")]], t("k_conf")))}
    ${srow("shield-check", esc(t("verify")), esc(t("k_vs")), sToggle("verify", t("verify")))}
    ${srow("clock", esc(t("k_keep")), esc(t("k_keeps")), sToggle("keepMeta", t("k_keep")))}
    ${srow("triangle-alert", esc(t("k_err")), esc(t("k_errs")), sSelect("onError", [["retry", t("k_err_retry")], ["skip", t("k_err_skip")], ["ask", t("ask")]], t("k_err")))}
    ${srow("scissors", esc(t("k_cut")), esc(t("k_cuts")), sSelect("afterCut", [["ask", t("ask")], ["move", t("k_cut_move")], ["copy", t("k_cut_copy")]], t("k_cut")))}`,
  win: () => `<h2>${esc(t("p_win"))}</h2>
    ${srow("mouse-pointer-click", esc(t("i_menu")), esc(BOOT.portable ? t("i_portable") : t("i_menus")), sToggle("contextMenu", t("i_menu"), BOOT.portable ? "disabled" : ""), BOOT.portable ? "off" : "")}
    ${srow("clipboard-paste", `${esc(t("i_ctrl"))}<span class="soon">${esc(t("soon"))}</span>`, esc(t("i_ctrls")), toggle("noop", false, "", `disabled aria-label="${esc(t("i_ctrl"))}"`), "off")}`,
  abt: () => `<h2>${esc(t("p_abt"))}</h2>
    <div class="about"><svg width="64" height="64" aria-hidden="true"><use href="#logo"/></svg>
      <div><b>copyIT</b><div class="v n">${esc(BOOT.version)} · MIT${BOOT.portable ? ` · ${esc(t("portable_ed"))}` : ""}</div></div></div>
    ${BOOT.portable ? "" : srow("download", esc(t("a_upd")), esc(t("a_upds")), sToggle("autoUpdate", t("a_upd")))}
    ${srow("rotate-cw", esc(SET.update ? t("update_ready", SET.update.version) : t("check_now")), esc(SET.updateMsg), SET.update
      ? (BOOT.portable
        ? `<button class="b ac" data-act="url" data-url="${REPO}/releases/latest">${ic("external-link")}${esc(t("download_new"))}</button>`
        : `<button class="b ac" data-act="sinstall">${ic("download")}${esc(t("install_update"))}</button>`)
      : `<button class="b" data-act="scheck">${esc(t("check_now"))}</button>`)}
    ${srow("github", esc(t("a_src")), esc(t("a_srcs")), `<button class="b" data-act="url" data-url="${REPO}">${ic("external-link")}${esc(t("open"))}</button>`)}
    ${srow("scale", esc(t("a_lic")), esc(t("a_lics")), `<button class="b" data-act="url" data-url="${REPO}/blob/main/LICENSE">${ic("external-link")}${esc(t("open"))}</button>`)}`,
};

let savedS = null;
let saveSeq = 0;
let saveQueue = Promise.resolve();
let pendingSaves = 0;

async function saveSettings() {
  const seq = ++saveSeq;
  const next = { ...S };
  applySettings();
  pendingSaves++;
  saveQueue = saveQueue.then(async () => {
    try {
      await invoke("settings_set", { settings: next });
      savedS = next;
      if (seq === saveSeq) setSettingsError("");
    } catch (e) {
      if (seq !== saveSeq) return;
      S = { ...savedS };
      applySettings();
      SET.err = String(e?.message ?? e);
      settingsRender(true);
    } finally {
      pendingSaves--;
    }
  });
  return saveQueue;
}
ACT.pane = (el) => { SET.pane = el.dataset.v; settingsRender(); };
ACT.set = (el) => {
  const key = el.dataset.k;
  S[key] = el.dataset.v;
  saveSettings();
  if (key === "lang") settingsRender(true);
  else syncSettingsDom();
};
ACT.setb = (el) => { S[el.dataset.k] = el.checked; saveSettings(); };
ACT.sets = (el) => { S[el.dataset.k] = el.value; saveSettings(); };
ACT.accw = (el) => { S.accent = el.checked ? "windows" : "blue"; syncSettingsDom(); saveSettings(); };
ACT.sclear = async (el) => {
  try {
    await invoke("history_clear");
    el.disabled = true;
  } catch { /* leave the button enabled for another try */ }
};
ACT.noop = () => {};
ACT.scheck = async () => {
  SET.updateMsg = t("checking");
  settingsRender(true);
  const u = await checkUpdate();
  SET.update = u || null;
  SET.updateMsg = u === undefined ? t("update_err") : u ? "" : t("up_to_date");
  settingsRender(true);
};
ACT.sinstall = async () => {
  if (!(await invoke("update_begin"))) { SET.updateMsg = t("update_busy"); settingsRender(true); return; }
  SET.updateMsg = t("installing");
  settingsRender(true);
  try { await SET.update.downloadAndInstall(); await T.process.relaunch(); } catch {
    await invoke("update_release").catch(() => {});
    SET.updateMsg = t("update_err"); settingsRender(true);
  }
};

// ------------------------------------------------------------------- boot

(async () => {
  BOOT = await invoke("boot");
  S = BOOT.settings;
  savedS = { ...S };
  applySettings();
  T.event.listen("settings", (e) => {
    if (VIEW === "settings" && pendingSaves > 0) { savedS = { ...e.payload }; return; }
    const oldLang = S?.lang;
    S = e.payload;
    savedS = { ...S };
    applySettings();
    if (VIEW === "settings") {
      if (oldLang !== S.lang) settingsRender(true);
      else syncSettingsDom();
    } else if (VIEW === "job") { J.key = ""; jobRender(); }
    else RENDER();
  });
  if (VIEW === "job") await jobStart();
  else if (VIEW === "history") await historyStart();
  else if (VIEW === "settings") { RENDER = settingsRender; settingsRender(); }
  else await homeStart();
  document.body.dataset.ready = "1";
})();
