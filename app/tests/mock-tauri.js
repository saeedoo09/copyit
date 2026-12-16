// A stand-in for Tauri, so the pages can be opened in a plain browser for
// screenshots. The scene comes from the URL: ?mock=<scene>&lang=..&theme=..
(() => {
  const q = new URLSearchParams(location.search);
  const scene = q.get("mock") || "";
  const GB = 1024 ** 3, MB = 1024 ** 2;
  const now = Math.floor(Date.now() / 1000);
  const SRC = "D:\\Projects\\Graduation";
  const DEST = "E:\\Backup";
  const f = (name) => `${SRC}\\${name}`;
  const time = (s) => ({ secs_since_epoch: s, nanos_since_epoch: 0 });

  const settings = {
    lang: q.get("lang") || "en", theme: q.get("theme") || "light", accent: "windows", transparent: true,
    whenDone: "nothing", sound: true, notifications: true, queuePerDrive: true, onConflict: "ask", verify: true,
    keepMeta: true, onError: "retry", afterCut: "ask", contextMenu: true, autoUpdate: true,
    recentPlaces: ["E:\\Backup", "D:\\Work\\Clients", "\\\\nas\\share\\Photos"],
  };
  if (scene === "settings-accent") settings.accent = "violet";

  const history = [
    { id: 5, started: now - 3700, finished: now - 3600, mode: "copy", items: [{ src: SRC, dst: `${DEST}\\Graduation` }], dest: DEST, status: "finished", filesTotal: 1247, filesDone: 1247, bytesTotal: 12.4 * GB, bytesDone: 12.4 * GB, verified: 1247, skipped: 0, activeSecs: 76, avgSpeed: 196 * MB, failed: [] },
    { id: 4, started: now - 90000, finished: now - 89000, mode: "move", items: [{ src: "C:\\Users\\Sara\\Downloads\\Photos 2026", dst: "D:\\Pictures\\Photos 2026" }], dest: "D:\\Pictures", status: "errors", filesTotal: 342, filesDone: 340, bytesTotal: 2.1 * GB, bytesDone: 2.08 * GB, verified: 340, skipped: 0, activeSecs: 41, avgSpeed: 52 * MB, failed: [{ src: "C:\\Users\\Sara\\Downloads\\Photos 2026\\Thumbs.db", dst: "D:\\Pictures\\Photos 2026\\Thumbs.db", reason: { kind: "in_use" } }, { src: "C:\\Users\\Sara\\Downloads\\Photos 2026\\IMG_2210.HEIC", dst: "D:\\Pictures\\Photos 2026\\IMG_2210.HEIC", reason: { kind: "access_denied" } }] },
    { id: 3, started: now - 200000, finished: now - 199000, mode: "copy", items: [{ src: f("thesis.pdf"), dst: "F:\\thesis.pdf" }], dest: "F:\\", status: "cancelled", filesTotal: 1, filesDone: 0, bytesTotal: 48 * MB, bytesDone: 0, verified: 0, skipped: 0, activeSecs: 2, avgSpeed: 0, failed: [] },
    { id: 2, started: now - 400000, finished: now - 399000, mode: "copy", items: [{ src: f("slides.pptx"), dst: `${DEST}\\slides.pptx` }, { src: f("notes.docx"), dst: `${DEST}\\notes.docx` }], dest: DEST, status: "finished", filesTotal: 2, filesDone: 2, bytesTotal: 31 * MB, bytesDone: 31 * MB, verified: 2, skipped: 0, activeSecs: 1, avgSpeed: 31 * MB, failed: [] },
  ];
  const noHistory = scene === "home-empty";

  const ok = (name, size, verified = true) => ({ src: f(name), dst: `${DEST}\\${name}`, size, outcome: { kind: "copied", verified } });
  const recent = [
    ok("docs\\proposal.docx", 2.4 * MB), ok("docs\\report-final.docx", 2.4 * MB), ok("images\\diagram-01.png", 840 * 1024),
    { src: f("images\\Thumbs.db"), dst: `${DEST}\\images\\Thumbs.db`, size: 24 * 1024, outcome: { kind: "failed", reason: { kind: "in_use" } } },
    ok("images\\diagram-02.png", 910 * 1024), ok("src\\main.rs", 18 * 1024),
    { src: f("src\\old-notes.txt"), dst: `${DEST}\\src\\old-notes.txt`, size: 3 * 1024, outcome: { kind: "skipped", reason: { kind: "exists" } } },
    ok("data\\survey.xlsx", 5.2 * MB), ok("data\\results.csv", 1.1 * MB),
  ];
  let speedT = 0;
  const snapshot = (extra = {}) => ({
    phase: "copying", paused: false, files_total: 1247, files_done: 812, bytes_total: 12.4 * GB, bytes_copied: 7.7 * GB,
    fraction: 0.62, speed: Math.round((180 + 30 * Math.sin(speedT++ / 2) + 12 * Math.sin(speedT * 1.7)) * MB), eta_secs: 23, failed: 1,
    current: [{ index: 813, src: f("videos\\defense-recording.mp4"), size: 1.8 * GB, done: 0.93 * GB, stage: "copying" }], ...extra,
  });
  const failed = [
    { src: f("images\\Thumbs.db"), dst: `${DEST}\\images\\Thumbs.db`, reason: { kind: "in_use" } },
    { src: f("data\\~$survey.xlsx"), dst: `${DEST}\\data\\~$survey.xlsx`, reason: { kind: "in_use" } },
    { src: f("private\\keys.txt"), dst: `${DEST}\\private\\keys.txt`, reason: { kind: "access_denied" } },
  ];
  const summary = (extra) => ({ ...history[0], id: 9, ...extra });

  const poll = () => {
    const p = { id: 9, stage: "running", mode: "copy", sources: [SRC], dest: DEST, snapshot: snapshot(), recent, failed: [], question: null, summary: null, startError: null, whenDone: "nothing", verify: true, shutdownAt: null };
    switch (scene) {
      case "confirm": return { ...p, stage: "confirm", sources: [f("report-final.docx"), f("slides.pptx"), f("videos")], dest: null, snapshot: null, recent: [] };
      case "cut": return { ...p, stage: "cut", mode: "move", sources: [f("report-final.docx"), f("slides.pptx")], dest: DEST, snapshot: null, recent: [] };
      case "waiting": return { ...p, stage: "waiting", snapshot: null, recent: [] };
      case "scanning": return { ...p, snapshot: snapshot({ phase: "scanning", files_total: 734, files_done: 0, current: [], speed: 0, eta_secs: null, failed: 0 }), recent: [] };
      case "verifying": return { ...p, mode: "move", snapshot: snapshot({ current: [{ index: 813, src: f("videos\\defense-recording.mp4"), size: 1.8 * GB, done: 0.4 * GB, stage: "verifying" }] }) };
      case "paused": return { ...p, snapshot: snapshot({ paused: true, speed: 0 }) };
      case "conflict": return { ...p, question: [3, { type: "conflict", conflict: { src: { path: f("docs\\report-final.docx"), size: 2.4 * MB, modified: time(now - 600) }, dst: { path: `${DEST}\\docs\\report-final.docx`, size: 2.1 * MB, modified: time(now - 700000) }, total: 14 } }] };
      case "conflict-one": return { ...p, question: [3, { type: "conflict", conflict: { src: { path: f("docs\\report-final.docx"), size: 2.4 * MB, modified: time(now - 600) }, dst: { path: `${DEST}\\docs\\report-final.docx`, size: 2.1 * MB, modified: time(now - 700000) }, total: 1 } }] };
      case "error-q": return { ...p, question: [4, { type: "error", failure: failed[0] }] };
      case "space": return { ...p, snapshot: snapshot({ phase: "scanning", current: [], speed: 0 }), recent: [], question: [1, { type: "space", need: 12.4 * GB, free: 8.7 * GB, drive: "E:\\" }] };
      case "stop": return p;
      case "done": return { ...p, stage: "done", snapshot: null, summary: summary({}) };
      case "done-move": return { ...p, stage: "done", mode: "move", snapshot: null, summary: summary({ mode: "move" }) };
      case "done-errors": return { ...p, stage: "done", snapshot: null, failed, summary: summary({ status: "errors", filesDone: 1244, failed }) };
      case "done-stopped": return { ...p, stage: "done", snapshot: null, summary: summary({ status: "cancelled", filesDone: 512, bytesDone: 4.9 * GB, verified: 512, activeSecs: 31 }) };
      case "done-shutdown": return { ...p, stage: "done", snapshot: null, whenDone: "shutdown", shutdownAt: now + 42, summary: summary({}) };
      case "start-error": return { ...p, stage: "error", snapshot: null, recent: [], startError: { kind: "dest_inside_source", source: SRC } };
      default: return p;
    }
  };

  const handlers = {
    boot: () => ({
      settings, version: "0.1.0", win11: true, portable: scene === "portable", platform: "mock", accent: ["#005fb8", "#60cdff"],
      interrupted: scene === "home-full" ? [{ id: 7, started: now - 5000, dest: DEST, mode: "copy", filesTotal: 1247, filesDone: 512, bytesTotal: 12.4 * GB }] : [],
    }),
    history_list: () => (noHistory ? [] : history),
    stat_paths: () => ({ files: 1247, bytes: 12.4 * GB, partial: false }),
    job_poll: () => poll(),
    jobs_running: () => false,
  };
  const listeners = { close: null };
  const win = {
    setTitle: async () => {}, minimize: async () => {}, destroy: async () => {}, setProgressBar: async () => {},
    close: async () => { const e = { preventDefault() { this.stop = true; } }; await listeners.close?.(e); },
    setSize: async (s) => { window.__size = s; },
    onCloseRequested: async (cb) => { listeners.close = cb; return () => {}; },
    onFocusChanged: async () => () => {},
  };
  class LogicalSize { constructor(w, h) { this.width = w; this.height = h; } }
  window.__TAURI__ = {
    core: { invoke: async (cmd, args) => (handlers[cmd] ? handlers[cmd](args) : null) },
    window: { getCurrentWindow: () => win, LogicalSize },
    dpi: { LogicalSize },
    webview: { getCurrentWebview: () => ({ onDragDropEvent: async () => () => {} }) },
    event: { listen: async () => () => {} },
    dialog: { open: async (o) => (o.directory ? DEST : [f("report-final.docx"), f("slides.pptx"), f("videos")]) },
    updater: { check: async () => (scene === "home-full" || scene === "portable" ? { version: "0.2.0", downloadAndInstall: async () => {} } : null) },
    process: { relaunch: async () => {} },
  };
})();
