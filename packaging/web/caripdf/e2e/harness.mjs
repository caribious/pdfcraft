// What the CaribiPDF web e2e tests share: the web build served here (or a site given on the command
// line), headless Chrome driven over the DevTools protocol, the app's control layer
// (`?control` → window.pdfcraft), and ✓/✗ bookkeeping. See run.mjs and afschrift.mjs.
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, mkdirSync, rmSync, readFileSync, existsSync, readdirSync, writeFileSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname, basename, extname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const HERE = dirname(fileURLToPath(import.meta.url));
export const REPO = resolve(HERE, "../../../..");
const CHROME = process.env.CHROME || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
export const CLI = process.env.PDFCRAFT_CLI || join(REPO, "target/release/pdfcraft-cli");
export const OUT = mkdtempSync(join(tmpdir(), "caripdf-e2e-"));
export const DOWNLOADS = join(OUT, "downloads");


// The editor's address: pdf.caribious.com serves it at /app (its / is the sign-in portal); the local
// build in dist/web has it at /.
export const APP = process.env.E2E_APP ?? (process.argv[2] ? "/app" : "/");

let failed = 0;
const results = [];
export function check(name, ok, detail = "") {
  results.push({ name, ok, detail });
  console.log(`${ok ? "✓" : "✗"} ${name}${detail ? ` — ${detail}` : ""}`);
  if (!ok) failed++;
  return ok;
}
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---- a static server for the local build ----
function serve(dir, fixture) {
  const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".onnx": "application/octet-stream" };
  return new Promise((ok) => {
    const s = createServer((req, res) => {
      let p = decodeURIComponent(new URL(req.url, "http://x").pathname);
      if (p === "/__e2e/proefscan.pdf") { res.writeHead(200, { "Content-Type": "application/pdf" }); return res.end(readFileSync(fixture)); }
      if (p.endsWith("/")) p += "index.html";
      // dist/web has no OCR models: package.sh adds them from assets/models.
      let f = join(dir, p);
      if (p.startsWith("/models/") && !existsSync(f)) f = join(REPO, "assets", p);
      if (!(f.startsWith(dir) || f.startsWith(join(REPO, "assets/models"))) || !existsSync(f) || statSync(f).isDirectory()) return res.writeHead(404).end();
      res.writeHead(200, { "Content-Type": types[extname(f)] || "application/octet-stream", "Cache-Control": "no-cache" });
      res.end(readFileSync(f));
    }).listen(0, "127.0.0.1", () => ok({ url: `http://127.0.0.1:${s.address().port}`, close: () => s.close() }));
  });
}

// ---- a minimal Chrome DevTools Protocol client ----
async function chrome() {
  const profile = join(OUT, "profile");
  const proc = spawn(CHROME, [
    "--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run", "--disable-component-update", "--disable-background-networking",
    "--no-default-browser-check", "--enable-unsafe-swiftshader", "--use-angle=swiftshader", "--window-size=1400,900", "about:blank",
  ], { stdio: "ignore" });
  const portFile = join(profile, "DevToolsActivePort");
  for (let i = 0; i < 100 && !existsSync(portFile); i++) await sleep(100);
  const [port, path] = readFileSync(portFile, "utf8").trim().split("\n");
  const ws = new WebSocket(`ws://127.0.0.1:${port}${path}`);
  await new Promise((r, e) => { ws.onopen = r; ws.onerror = e; });
  let id = 0;
  const waiting = new Map(), listeners = [];
  ws.onmessage = (m) => {
    const msg = JSON.parse(m.data);
    if (msg.id && waiting.has(msg.id)) {
      const { ok, err } = waiting.get(msg.id); waiting.delete(msg.id);
      msg.error ? err(new Error(msg.error.message)) : ok(msg.result);
    } else for (const l of listeners) l(msg);
  };
  const send = (method, params = {}, sessionId) =>
    new Promise((ok, err) => { const i = ++id; waiting.set(i, { ok, err }); ws.send(JSON.stringify({ id: i, method, params, sessionId })); });
  const on = (f) => listeners.push(f);
  return { send, on, close: () => { try { ws.close(); } catch {} proc.kill(); } };
}

/// Starts the server (unless a site is given), Chrome and a page, and returns what a test drives
/// them with. `fixture` is the PDF the local server hands out at /__e2e/proefscan.pdf.
export async function start(fixture) {
  const target = process.argv[2];
  let server;
  const dist = target ? null : resolve(process.env.E2E_DIST || join(REPO, "dist/web"));
  // The note of an earlier green run goes first: a run that breaks off halfway leaves none.
  proof(dist, false);
  if (dist) server = await serve(dist, fixture);
  const base = (target || server.url).replace(/\/$/, "");
  console.log(`CaribiPDF e2e against ${base}\n(output: ${OUT})\n`);

  const c = await chrome();
  const { targetId } = await c.send("Target.createTarget", { url: "about:blank" });
  const { sessionId } = await c.send("Target.attachToTarget", { targetId, flatten: true });
  const s = (m, p) => c.send(m, p, sessionId);
  const errors = [], logs = [];
  c.on((msg) => {
    if (msg.sessionId !== sessionId && !msg.method?.startsWith("Browser.")) return;
    if (msg.method === "Runtime.exceptionThrown") errors.push(msg.params.exceptionDetails.exception?.description || msg.params.exceptionDetails.text);
    if (msg.method === "Runtime.consoleAPICalled") logs.push(msg.params.type + ": " + msg.params.args.map((a) => a.value ?? a.description).join(" ").slice(0, 200));
    if (msg.method === "Runtime.consoleAPICalled" && msg.params.type === "error") errors.push(msg.params.args.map((a) => a.value ?? a.description).join(" "));
    if (msg.method === "Network.responseReceived") logs.push(`net ${msg.params.response.status} ${msg.params.response.url.slice(-60)}`);
    if (msg.method === "Network.loadingFailed") logs.push(`netfail ${msg.params.errorText}`);
  });
  await s("Runtime.enable"); await s("Page.enable"); await s("Network.enable");
  // A tab in the background gets no animation frames, and the app runs its per-frame work
  // (the automatic OCR in Edit among it) on them: keep the tab in front and focused.
  await s("Page.bringToFront");
  await s("Emulation.setFocusEmulationEnabled", { enabled: true });
  await c.send("Browser.setDownloadBehavior", { behavior: "allowAndName", downloadPath: DOWNLOADS, eventsEnabled: true });

  // `click`: as if the user just clicked, which a browser asks before it shows a file picker.
  const js = async (expr, click = false) => {
    const r = await s("Runtime.evaluate", { expression: `(async () => { ${expr} })()`, awaitPromise: true, returnByValue: true, userGesture: click });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    return r.result.value;
  };
  const api = (method, params = {}, click = false) => js(`return await pdfcraft.request(${JSON.stringify(method)}, ${JSON.stringify(params)});`, click);
  // Input can be cancelled while the app settles (focus moves when OCR ends): try again.
  const input = async (method, params = {}) => {
    for (let i = 0; ; i++) {
      try { return await api(method, params); } catch (e) { if (i >= 4 || !/cancelled/.test(e.message)) throw e; await sleep(500); }
    }
  };
  const state = () => api("ui.state");
  const until = async (what, test, ms = 30000) => {
    const end = Date.now() + ms;
    while (Date.now() < end) { const v = await test().catch(() => null); if (v) return v; await sleep(250); }
    throw new Error(`timed out waiting for ${what}`);
  };
  const shot = async (name) => {
    const { data } = await s("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(OUT, `${name}.png`), Buffer.from(data, "base64"));
  };
  const step = async (name, f) => {
    try { await f(); } catch (e) { check(name, false, e.message.split("\n")[0]); await shot(name.replace(/\W+/g, "-")).catch(() => {}); }
  };
  const ready = () => until("the app", () => js(`return typeof window.pdfcraft?.request === "function";`), 60000);

  /// Opens `fixture` in the editor: dropped on the page as a user would (a script can't open the
  /// file picker), or through ?file= with E2E_OPEN=url (local build only).
  const open = async (file = fixture) => {
    if (process.env.E2E_OPEN === "url") {
      await s("Page.navigate", { url: `${base}${APP}?control&file=/__e2e/proefscan.pdf` });
      await ready();
    } else {
      // A test that didn't visit the home screen first starts here.
      if (!(await js(`return typeof window.pdfcraft?.request === "function";`).catch(() => false))) {
        await s("Page.navigate", { url: `${base}${APP}?control` });
        await ready();
        await sleep(1500);
      }
      const data = { items: [], files: [file], dragOperationsMask: 1 };
      for (const type of ["dragEnter", "dragOver", "drop"]) {
        await s("Input.dispatchDragEvent", { type, x: 700, y: 450, data });
        await sleep(100);
      }
    }
    return until("the document", async () => { const st = await state(); return st.documents.length === 1 && st.active?.pages_on_screen?.length && st; });
  };
  /// The download a command (`file.save`, `file.save_as`), or what `act` does, gives: its path once
  /// it is whole.
  const download = async (cmd, label = cmd, act = () => api("ui.command", { id: cmd })) => {
    // Watch the download folder itself: Chrome's progress events don't always come.
    const seen = new Set(existsSync(DOWNLOADS) ? readdirSync(DOWNLOADS) : []);
    await act();
    // Chrome writes to a temporary file (a dot name, or .crdownload) and renames it when the
    // download is whole: only a file that is still there, the same size, a moment later is it.
    const guid = await until(`${label}'s download`, async () => {
      const fresh = (existsSync(DOWNLOADS) ? readdirSync(DOWNLOADS) : []).filter((f) => !seen.has(f) && !f.startsWith(".") && !f.endsWith(".crdownload") && !chromes(join(DOWNLOADS, f)));
      if (!fresh.length) return false;
      const size = statSync(join(DOWNLOADS, fresh[0])).size;
      await sleep(300);
      return size > 0 && existsSync(join(DOWNLOADS, fresh[0])) && statSync(join(DOWNLOADS, fresh[0])).size === size && fresh[0];
    }, 30000);
    return join(DOWNLOADS, guid);
  };
  /// Ends the run: the console check, the tally, and the exit code.
  const finish = () => {
    check("no errors in the console", errors.length === 0, errors.slice(0, 3).join(" | "));
    c.close();
    server?.close();
    console.log(`\n${results.length - failed} passed, ${failed} failed${failed ? ` (screenshots in ${OUT})` : ""}`);
    proof(dist, failed === 0 && results.length > 0);
    process.exit(failed ? 1 : 0);
  };
  return { s, c, js, api, input, state, until, shot, step, ready, open, download, finish, base, address: `${base}${APP}?control`, errors, logs };
}

/// An extension or component Chrome fetched for itself: it lands in the same folder.
function chromes(file) {
  try { return readFileSync(file).subarray(0, 4).toString("latin1") === "Cr24"; } catch { return true; }
}

/// Which build a folder holds: the name of its app's .wasm, which carries a hash of its contents.
export function buildOf(dir) {
  try { return readFileSync(join(dir, "index.html"), "utf8").match(/pdfcraft-web-[0-9a-f]+_bg\.wasm/)?.[0] ?? null; } catch { return null; }
}

/// Notes in dist/e2e-groen/<test>.json that this test passed on the local build `dir`, or takes
/// the note away when it failed. upload.sh puts a build live only with a note for it from every
/// test. A run against a site (no `dir`) proves nothing about a local build and leaves no note.
export function proof(dir, green) {
  // Some of the steps prove nothing about the rest.
  if (!dir || process.env.ONLY || process.env.PART) return;
  const test = basename(process.argv[1], ".mjs");
  const file = join(REPO, "dist/e2e-groen", `${test}.json`);
  mkdirSync(dirname(file), { recursive: true });
  if (green) writeFileSync(file, JSON.stringify({ test, build: buildOf(dir), at: new Date().toISOString() }) + "\n");
  else rmSync(file, { force: true });
}

/// Runs the steps `script` gives through `pdfcraft-cli run` and returns the report.
export function cli(script, root = OUT) {
  const file = join(OUT, `cli-${Date.now()}.json`);
  writeFileSync(file, JSON.stringify(script));
  return JSON.parse(execFileSync(CLI, ["run", "--script", file, "--root", root, "--report"], { encoding: "utf8" }));
}

export function readPam(file) {
  const buf = readFileSync(file);
  const end = buf.indexOf("ENDHDR\n") + 7;
  const head = buf.subarray(0, end).toString();
  const num = (k) => Number(head.match(new RegExp(`${k} (\\d+)`))[1]);
  return { w: num("WIDTH"), h: num("HEIGHT"), d: num("DEPTH"), px: buf.subarray(end) };
}
// Dark pixels in a box given in page units (y up from the bottom).
export function dark(img, [x0, y0, x1, y1]) {
  let n = 0;
  const top = Math.max(0, Math.floor(img.h - y1)), bottom = Math.min(img.h, Math.ceil(img.h - y0));
  for (let y = top; y < bottom; y++)
    for (let x = Math.max(0, Math.floor(x0)); x < Math.min(img.w, Math.ceil(x1)); x++) {
      const i = (y * img.w + x) * img.d;
      if ((img.px[i] + img.px[i + 1] + img.px[i + 2]) / 3 < 110) n++;
    }
  return n;
}

// How many pixels of a box are dark in one of `a` and, moved `by` page units, `b`, but not in both.
export function unlike(a, b, [x0, y0, x1, y1], by) {
  const lit = (img, x, y) => {
    if (x < 0 || y < 0 || x >= img.w || y >= img.h) return false;
    const i = (y * img.w + x) * img.d;
    return (img.px[i] + img.px[i + 1] + img.px[i + 2]) / 3 < 110;
  };
  let n = 0;
  for (let y = Math.floor(a.h - y1); y < Math.ceil(a.h - y0); y++)
    for (let x = Math.floor(x0); x < Math.ceil(x1); x++) if (lit(a, x, y) !== lit(b, x + by[0], y - by[1])) n++;
  return n;
}
