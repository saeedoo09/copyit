// Screenshots of every page with a fake backend: node app/tests/screens.cjs <outdir>
// Each scene is taken in Arabic and English, light and dark.
const { chromium } = require("playwright");
const http = require("http");
const fs = require("fs");
const path = require("path");

const UI = path.join(__dirname, "..", "ui");
const OUT = path.resolve(process.argv[2] || "screens");
const ONLY = process.argv[3] ? new RegExp(process.argv[3]) : null;
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".woff2": "font/woff2", ".svg": "image/svg+xml" };

const SCENES = [
  ["home-empty", "home"], ["home-full", "home"], ["home-confirm", "home", [["[data-act=pickFiles]"], [".place"]]],
  ["confirm", "job"], ["cut", "job"], ["waiting", "job"], ["scanning", "job"],
  ["running", "job", [], 6000], ["verifying", "job", [], 3000], ["paused", "job"],
  ["conflict", "job"], ["conflict-one", "job"], ["error-q", "job"], ["space", "job"], ["stop", "job", [["[data-act=jstop]"]], 3000],
  ["done", "job"], ["done-move", "job"], ["done-errors", "job"], ["done-stopped", "job"], ["done-shutdown", "job"], ["start-error", "job"],
  ["history", "history"], ["history-detail", "history", [["[data-act=hopen][data-id='4']"]]],
  ["settings-look", "settings"], ["settings-accent", "settings"], ["settings-gen", "settings", [["[data-v=gen]"]]],
  ["settings-cpy", "settings", [["[data-v=cpy]"]]], ["settings-win", "settings", [["[data-v=win]"]]], ["settings-abt", "settings", [["[data-v=abt]"]]],
];

const server = http.createServer((req, res) => {
  const u = new URL(req.url, "http://x");
  const file = path.join(UI, decodeURIComponent(u.pathname === "/" ? "/index.html" : u.pathname));
  if (!file.startsWith(UI) || !fs.existsSync(file)) { res.writeHead(404); return res.end(); }
  res.writeHead(200, { "content-type": TYPES[path.extname(file)] || "application/octet-stream" });
  fs.createReadStream(file).pipe(res);
});

(async () => {
  await new Promise((r) => server.listen(0, r));
  const port = server.address().port;
  fs.mkdirSync(OUT, { recursive: true });
  const browser = await chromium.launch();
  const variants = [["en", "light"], ["en", "dark"], ["ar", "light"], ["ar", "dark"]];
  const errors = [];
  await Promise.all(variants.map(async ([lang, theme]) => {
    const ctx = await browser.newContext({ viewport: { width: 620, height: 700 }, deviceScaleFactor: 1, colorScheme: theme });
    await ctx.addInitScript({ path: path.join(__dirname, "mock-tauri.js") });
    for (const [scene, view, clicks = [], wait = 400] of SCENES) {
      if (ONLY && !ONLY.test(scene)) continue;
      const page = await ctx.newPage();
      page.on("pageerror", (e) => errors.push(`${scene} ${lang}/${theme}: ${e.message}`));
      page.on("console", (m) => m.type() === "error" && errors.push(`${scene} ${lang}/${theme}: ${m.text()}`));
      const wide = view === "settings";
      await page.setViewportSize(wide ? { width: 860, height: 620 } : { width: 620, height: 700 });
      await page.goto(`http://localhost:${port}/index.html?view=${view}&id=9&mock=${scene}&lang=${lang}&theme=${theme}`);
      await page.waitForSelector("body[data-ready]");
      for (const [sel] of clicks) { await page.click(sel); await page.waitForTimeout(150); }
      await page.waitForTimeout(wait);
      if (!wide) {
        const size = await page.evaluate(() => window.__size);
        if (size) { await page.setViewportSize({ width: 620, height: Math.round(size.height) }); await page.waitForTimeout(250); }
      }
      await page.screenshot({ path: path.join(OUT, `${scene}.${lang}-${theme}.png`) });
      await page.close();
    }
    await ctx.close();
  }));
  await browser.close();
  server.close();
  if (errors.length) { console.error(errors.join("\n")); process.exit(1); }
  console.log("ok");
})();
