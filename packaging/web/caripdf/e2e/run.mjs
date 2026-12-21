#!/usr/bin/env node
// CaribiPDF web e2e: drives the real web build in headless Chrome through its control layer
// (`?control` → window.pdfcraft) and checks the saved PDF with pdfcraft-cli.
//
//   node run.mjs                         against the local build in dist/web (served here)
//   node run.mjs https://pdf.caribious.com
//
// The test file proefscan.pdf is synthetic: a 300 dpi scan of a made-up form (no OCR layer),
// written by `crates/engine/tests/it/ocr_scan_edit.rs` (zz_write_proefscan, PROEF_DIR=…).
// Each step prints ✓ or ✗; a failure saves a screenshot in the output folder. Exit 1 on any ✗.
//
// Options (environment): E2E_DEBUG=1 prints the app's state where a step waits in vain;
// E2E_OPEN=url opens the scan through ?file= (local build only) instead of dropping it;
// E2E_SKIP_NAME=1 leaves the name alone; E2E_MOUSE=1 (experimental) drags and clicks beside the
// page with Chrome's own mouse events instead of the app's control layer.
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, readFileSync, existsSync, readdirSync, writeFileSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname, extname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = resolve(HERE, "../../../..");
const FIXTURE = join(HERE, "proefscan.pdf");
const CHROME = process.env.CHROME || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const CLI = process.env.PDFCRAFT_CLI || join(REPO, "target/release/pdfcraft-cli");
const OUT = mkdtempSync(join(tmpdir(), "caripdf-e2e-"));
const DOWNLOADS = join(OUT, "downloads");

// The synthetic form, in points (see ocr_scan_edit.rs): 420 × 160, scanned at 300 dpi.
const FORM = { w: 420, h: 160, scale: 300 / 72 };
const NAME_AT = [180, 116]; // inside "NORTHWIND TRADING COMPANY B.V."
const HOLDER = [20.9, 110.5, 52.1, 122]; // the word "Holder" (above the rule at 108.5)
const MOVE_DOWN = 50; // points

// The editor's address: pdf.caribious.com serves it at /app (its / is the sign-in portal); the local
// build in dist/web has it at /.
const APP = process.env.E2E_APP ?? (process.argv[2] ? "/app" : "/");

let failed = 0;
const results = [];
function check(name, ok, detail = "") {
  results.push({ name, ok, detail });
  console.log(`${ok ? "✓" : "✗"} ${name}${detail ? ` — ${detail}` : ""}`);
  if (!ok) failed++;
  return ok;
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---- a static server for the local build ----
function serve(dir) {
  const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".onnx": "application/octet-stream" };
  return new Promise((ok) => {
    const s = createServer((req, res) => {
      let p = decodeURIComponent(new URL(req.url, "http://x").pathname);
      if (p === "/__e2e/proefscan.pdf") { res.writeHead(200, { "Content-Type": "application/pdf" }); return res.end(readFileSync(FIXTURE)); }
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
    "--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run",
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

async function main() {
  const target = process.argv[2];
  let server;
  if (!target) server = await serve(join(REPO, "dist/web"));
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

  const js = async (expr) => {
    const r = await s("Runtime.evaluate", { expression: `(async () => { ${expr} })()`, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    return r.result.value;
  };
  const api = (method, params = {}) => js(`return await pdfcraft.request(${JSON.stringify(method)}, ${JSON.stringify(params)});`);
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

  // 1. Home screen
  await step("home screen", async () => {
    await s("Page.navigate", { url: `${base}${APP}?control` });
    await ready();
    const title = await js("return document.title;");
    check("title is CaribiPDF", title === "CaribiPDF", title);
    const welcome = await until("the welcome text", async () => (await api("ui.inspect", { query: "Welcome to CaribiPDF" })).count > 0);
    check("welcome says CaribiPDF", !!welcome);
    check("no ArtCraft community card", (await api("ui.inspect", { query: "ArtCraft community" })).count === 0);
  });

  // 2. Open the synthetic scan by dropping it on the page, as a user would (a script can't open
  //    the file picker: browsers want a real click for that).
  await step("open the scan", async () => {
    if (process.env.E2E_OPEN === "url") {
      await s("Page.navigate", { url: `${base}${APP}?control&file=/__e2e/proefscan.pdf` });
      await ready();
    } else {
    const data = { items: [], files: [FIXTURE], dragOperationsMask: 1 };
    for (const type of ["dragEnter", "dragOver", "drop"]) {
      await s("Input.dispatchDragEvent", { type, x: 700, y: 450, data });
      await sleep(100);
    }
    }
    const st = await until("the document", async () => { const st = await state(); return st.documents.length === 1 && st.active?.pages_on_screen?.length && st; });
    check("scan opens", st.documents[0].name === "proefscan.pdf", st.documents[0].name);
  });

  // Where a form point is on screen, from the page's place now.
  const at = async ([x, y]) => {
    const r = (await state()).active.pages_on_screen[0].rect;
    return { x: r[0] + (x / FORM.w) * (r[2] - r[0]), y: r[1] + (1 - y / FORM.h) * (r[3] - r[1]) };
  };
  // Beside the page on the canvas, right of it: under the page the app stacks its notices, and a
  // click on a notice is no click beside the field.
  const offPage = async () => { const r = (await state()).active.pages_on_screen[0].rect; return { x: r[2] + 30, y: (r[1] + r[3]) / 2 }; };

  // 3. Edit mode runs OCR on the scan in the web worker
  await step("OCR in edit mode", async () => {
    await api("ui.command", { id: "edit.edit_text" });
    const st = await until("recognition", async () => { const st = await state(); return /Recognized \d+ words/.test(st.notice || "") && st; }, 90000).catch(async (e) => {
      if (process.env.E2E_DEBUG) {
        const st = await state();
        console.log("DEBUG", JSON.stringify({ notice: st.notice, dialog: st.dialog, mode: st.mode, ocr: st.ocr ?? null }).slice(0, 1500));
        console.log("DEBUG inspect", JSON.stringify(await api("ui.inspect", { query: "ecogni" })).slice(0, 1500));
        console.log("DEBUG panels", JSON.stringify({ left: st.left_panel, quick: st.quick_tool, mode: st.mode, active: st.active, docs: st.documents, win: st.window, pw: st.password_prompt, close: st.close_prompt, pal: st.palette_open }).slice(0, 600));
        console.log("DEBUG raf", await js("return document.visibilityState + ' ' + document.hasFocus();").catch(e => e.message), await js("let n=0; const f=()=>{n++; if(n<1000) requestAnimationFrame(f)}; requestAnimationFrame(f); await new Promise(r=>setTimeout(r,1000)); return n + ' frames/s, visible=' + document.visibilityState + ', focus=' + document.hasFocus();").catch(e => "raf: " + e.message));
        console.log("DEBUG console", JSON.stringify(logs.slice(-40)));
      }
      throw e;
    });
    check("OCR reads the scan", true, st.notice);
    await sleep(2000); // let the page settle after the text layer lands
  });

  const openField = async () => (await api("ui.inspect", { focused: true })).widgets.find((w) => w.role === "MultilineTextInput");

  // 4. Replace the bold name
  if (!process.env.E2E_SKIP_NAME) await step("replace the name", async () => {
    await input("ui.click", await at(NAME_AT)); await sleep(600);
    await input("ui.key", { key: "A", modifiers: { command: true } });
    await input("ui.type", { text: "CONTOSO" }); await sleep(300);
    check("the name's field is open while typing", (await openField())?.value === "CONTOSO");
    // A click beside the open field applies and closes it (it does not open another word).
    if (process.env.E2E_MOUSE) {
      const p = await offPage();
      for (const [type, extra] of [["mouseMoved", { button: "none" }], ["mousePressed", { buttons: 1, clickCount: 1 }], ["mouseReleased", { buttons: 0, clickCount: 1 }]]) {
        await s("Input.dispatchMouseEvent", { type, x: p.x, y: p.y, button: "left", ...extra }); await sleep(80);
      }
    } else await input("ui.click", await offPage());
    const closed = await until("the field to close", async () => !(await openField()), 5000).catch(() => false);
    check("a click beside the field closes it", !!closed);
    check("the edit is made", (await state()).documents[0].dirty === true);
  });

  // 4b. From field to field in one click, with and without a change; the blank beside closes.
  await step("go from field to field", async () => {
    const holder = [(HOLDER[0] + HOLDER[2]) / 2, (HOLDER[1] + HOLDER[3]) / 2];
    const name = [150, NAME_AT[1]]; // well inside the shorter name put there
    await input("ui.click", await at(name)); await sleep(600);
    const first = (await openField())?.value;
    await input("ui.click", await at(holder));
    const second = await until("the other field", async () => { const v = (await openField())?.value; return v && v !== first && v; }, 5000).catch(() => null);
    check("one click goes to another field", second === "Holder", `${first} → ${second}`);
    await input("ui.key", { key: "A", modifiers: { command: true } });
    await input("ui.type", { text: "Owner" }); await sleep(300);
    await shot("typing");
    await input("ui.click", await at(name));
    const back = await until("the first field", async () => { const v = (await openField())?.value; return v && v !== "Owner" && v; }, 5000).catch(() => null);
    check("one click goes on after a change too", back === first, String(back));
    await input("ui.key", { key: "Escape" }); await sleep(400);
    await input("ui.click", await at(name)); await sleep(600);
    check("one click opens the field again after Esc", (await openField())?.value === first);
    // Shift+Tab goes back to the label, Tab on to the name again; no tab is typed.
    await input("ui.key", { key: "Tab", modifiers: { shift: true } });
    const before = await until("the field before", async () => { const v = (await openField())?.value; return v && v !== first && v; }, 5000).catch(() => null);
    check("Shift+Tab goes to the field before", before === "Owner", String(before));
    await input("ui.key", { key: "Tab" });
    const after = await until("the field after", async () => { const v = (await openField())?.value; return v && v !== "Owner" && v; }, 5000).catch(() => null);
    check("Tab goes to the next field", after === first, String(after));
    await input("ui.click", await offPage());
    await until("the field to close", async () => !(await openField()), 5000);
    // Back to the word the next steps look for.
    await input("ui.click", await at([(HOLDER[0] + HOLDER[2]) / 2 - 5, holder[1]])); await sleep(600);
    check("the change was kept", (await openField())?.value === "Owner", String((await openField())?.value));
    await input("ui.key", { key: "A", modifiers: { command: true } });
    await input("ui.type", { text: "Holder" }); await sleep(300);
    await input("ui.click", await offPage());
    await until("the field to close", async () => !(await openField()), 5000);
    await sleep(800);
  });
  await shot("switched");

  // 5. Drag "Holder" down
  await step("move a word", async () => {
    const a = await at([(HOLDER[0] + HOLDER[2]) / 2, (HOLDER[1] + HOLDER[3]) / 2]);
    const b = await at([(HOLDER[0] + HOLDER[2]) / 2, (HOLDER[1] + HOLDER[3]) / 2 - MOVE_DOWN]);
    // A word moves by dragging it while no field is open (a drag inside an open field selects text).
    if (await openField()) throw new Error("a text field is still open");
    // The pointer comes to the word first, as a real mouse does, then presses and drags.
    await input("ui.move", a); await sleep(400);
    if (process.env.E2E_MOUSE) {
      const m = (type, p, extra = {}) => s("Input.dispatchMouseEvent", { type, x: p.x, y: p.y, button: "left", ...extra });
      await m("mouseMoved", a, { button: "none" }); await sleep(200);
      await m("mousePressed", a, { buttons: 1, clickCount: 1 }); await sleep(100);
      for (let i = 1; i <= 12; i++) { await m("mouseMoved", { x: a.x, y: a.y + ((b.y - a.y) * i) / 12 }, { buttons: 1 }); await sleep(40); }
      await m("mouseReleased", b, { buttons: 0, clickCount: 1 }); await sleep(1500);
    } else
    await input("ui.drag", { from: a, to: b, steps: 20 }); await sleep(1500);
    check("the drag opens no field", !(await openField()));
  });
  await shot("after-edits");

  // 6. Save and Save as
  const saved = {};
  for (const [cmd, label] of [["file.save", "Save"], ["file.save_as", "Save as"]]) {
    await step(label, async () => {
      // Watch the download folder itself: Chrome's progress events don't always come.
      const seen = new Set(existsSync(DOWNLOADS) ? readdirSync(DOWNLOADS) : []);
      await api("ui.command", { id: cmd });
      const guid = await until(`${label}'s download`, async () => {
        const fresh = (existsSync(DOWNLOADS) ? readdirSync(DOWNLOADS) : []).filter((f) => !seen.has(f) && !f.endsWith(".crdownload"));
        return fresh.length && statSync(join(DOWNLOADS, fresh[0])).size > 0 && fresh[0];
      }, 30000);
      await sleep(300);
      const file = join(DOWNLOADS, guid);
      const head = readFileSync(file).subarray(0, 5).toString();
      check(`${label} gives a PDF`, head === "%PDF-", `${statSync(file).size} bytes`);
      saved[label] = file;
    });
  }

  // 7. The saved PDF holds the edits
  if (saved.Save) await step("saved PDF", async () => {
    const pdf = saved.Save + ".pdf";
    writeFileSync(pdf, readFileSync(saved.Save));
    const text = execFileSync(CLI, ["text", pdf], { encoding: "utf8" });
    check("saved text has the new name", text.includes("CONTOSO"));
    check("saved text has no old name", !text.includes("NORTHWIND"), JSON.stringify(text.replace(/\s+/g, " ").trim()).slice(0, 120));
    check("saved text still has Holder", text.includes("Holder"));
    const script = join(OUT, "styles.json");
    writeFileSync(script, JSON.stringify([{ tool: "doc_open", args: { path: pdf } }, { tool: "text_styles", args: { doc: 1 } }]));
    const report = JSON.parse(execFileSync(CLI, ["run", "--script", script, "--report"], { encoding: "utf8" }));
    const styles = report.steps[1].result[0].styles;
    const contoso = styles.filter((st) => /CONTOSO/.test(st.sample));
    check("new name is bold", contoso.length > 0 ? contoso.every((st) => st.bold) : !styles.some((st) => !st.bold && /CONTOSO/.test(st.sample)),
      contoso.map((st) => st.font).join(", ") || "not a sample of its own");
    const held = styles.filter((st) => /Holder/.test(st.sample));
    check("a sans word stays sans when edited", held.length > 0 && held.every((st) => /Helvetica/.test(st.font)), held.map((st) => st.font).join(", "));
    // Rendered at 72 dpi a unit of the scan's page is a pixel; form points × scale.
    const pam = join(OUT, "saved.pam");
    execFileSync(CLI, ["render", pdf, "--page", "1", "--dpi", "72", "--out", pam]);
    const img = readPam(pam);
    const ink = ([x0, y0, x1, y1]) => dark(img, [x0, y0, x1, y1].map((v) => v * FORM.scale));
    const moved = [HOLDER[0], HOLDER[1] - MOVE_DOWN, HOLDER[2], HOLDER[3] - MOVE_DOWN];
    check("nothing of Holder left where it was", ink(HOLDER) === 0, `${ink(HOLDER)} dark pixels`);
    check("Holder shows where it went", ink(moved) > 200, `${ink(moved)} dark pixels`);
    check("nothing of the old name after the new one", ink([215, 110.5, 340, 122]) === 0, `${ink([215, 110.5, 340, 122])} dark pixels`);
    check("the table rule is whole", ink([10, 107.5, 410, 109.5]) > 1500, `${ink([10, 107.5, 410, 109.5])} dark pixels`);
  });

  check("no errors in the console", errors.length === 0, errors.slice(0, 3).join(" | "));
  c.close();
  server?.close();
  console.log(`\n${results.length - failed} passed, ${failed} failed${failed ? ` (screenshots in ${OUT})` : ""}`);
  process.exit(failed ? 1 : 0);
}

function readPam(file) {
  const buf = readFileSync(file);
  const end = buf.indexOf("ENDHDR\n") + 7;
  const head = buf.subarray(0, end).toString();
  const num = (k) => Number(head.match(new RegExp(`${k} (\\d+)`))[1]);
  return { w: num("WIDTH"), h: num("HEIGHT"), d: num("DEPTH"), px: buf.subarray(end) };
}
// Dark pixels in a box given in page units (y up from the bottom).
function dark(img, [x0, y0, x1, y1]) {
  let n = 0;
  const top = Math.max(0, Math.floor(img.h - y1)), bottom = Math.min(img.h, Math.ceil(img.h - y0));
  for (let y = top; y < bottom; y++)
    for (let x = Math.max(0, Math.floor(x0)); x < Math.min(img.w, Math.ceil(x1)); x++) {
      const i = (y * img.w + x) * img.d;
      if ((img.px[i] + img.px[i + 1] + img.px[i + 2]) / 3 < 110) n++;
    }
  return n;
}

main().catch((e) => { console.error(e); process.exit(2); });
