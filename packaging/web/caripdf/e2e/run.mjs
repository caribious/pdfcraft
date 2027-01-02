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
// E2E_DIST=dir serves another build than dist/web;
// E2E_SKIP_NAME=1 leaves the name alone; E2E_MOUSE=1 (experimental) drags and clicks beside the
// page with Chrome's own mouse events instead of the app's control layer.
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { HERE, OUT, CLI, APP, check, sleep, start, readPam, dark, unlike } from "./harness.mjs";

const FIXTURE = join(HERE, "proefscan.pdf");

// The synthetic form, in points (see ocr_scan_edit.rs): 420 × 160, scanned at 300 dpi.
const FORM = { w: 420, h: 160, scale: 300 / 72 };
const NAME_AT = [180, 116]; // inside "NORTHWIND TRADING COMPANY B.V."
const HOLDER = [20.9, 110.5, 52.1, 122]; // the word "Holder" (above the rule at 108.5)
const MOVE_DOWN = 50; // points
const CITY = [119, 86, 202, 99]; // the word "SPRINGFIELD", which no step types in
const CITY_BY = [25, -40]; // points: a part of it by its middle, the rest by its side
const CITY_SIDE = [15, -12];

async function main() {
  const { s, js, api, input, state, until, shot, step, ready, open, download, finish, base, logs } = await start(FIXTURE);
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
    const st = await open();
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

  // 5b. A word nobody typed in moves as the scan shows it, not as typed text.
  await step("move a scanned word", async () => {
    const a = await at([(CITY[0] + CITY[2]) / 2, (CITY[1] + CITY[3]) / 2]);
    const by = CITY_BY.map((v, n) => v - CITY_SIDE[n]);
    const b = await at([(CITY[0] + CITY[2]) / 2 + by[0], (CITY[1] + CITY[3]) / 2 + by[1]]);
    await input("ui.move", a); await sleep(400);
    await input("ui.drag", { from: a, to: b, steps: 20 }); await sleep(1500);
    // Its sides set no width, which typed it anew: they move it too.
    const side = [CITY[2] - 1.5 + by[0], (CITY[1] + CITY[3]) / 2 + by[1]];
    const c = await at(side), d = await at([side[0] + CITY_SIDE[0], side[1] + CITY_SIDE[1]]);
    await input("ui.move", c); await sleep(400);
    await input("ui.drag", { from: c, to: d, steps: 20 }); await sleep(1500);
    check("the drag opens no field here either", !(await openField()));
  });
  await shot("after-edits");

  // 6. Save and Save as
  const saved = {};
  for (const [cmd, label] of [["file.save", "Save"], ["file.save_as", "Save as"]]) {
    await step(label, async () => {
      const file = await download(cmd, label);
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
    // The scanned word: gone from its place, and the same picture where it went.
    const was = join(OUT, "scan.pam");
    execFileSync(CLI, ["render", FIXTURE, "--page", "1", "--dpi", "72", "--out", was]);
    const scan = readPam(was);
    const word = CITY.map((v) => v * FORM.scale);
    const pattern = dark(scan, word);
    check("nothing of the scanned word left where it was", ink(CITY) === 0, `${ink(CITY)} dark pixels`);
    let best = 1;
    for (let dx = -12; dx <= 12; dx++) for (let dy = -12; dy <= 12; dy++) {
      const by = [CITY_BY[0] * FORM.scale + dx, CITY_BY[1] * FORM.scale + dy].map(Math.round);
      best = Math.min(best, unlike(scan, img, word, by) / pattern);
    }
    check("the scanned word is the same picture where it went", pattern > 1000 && best < 0.12, `${Math.round(best * 100)}% of ${pattern} dark pixels differ`);
    check("the table rule is whole", ink([10, 107.5, 410, 109.5]) > 1500, `${ink([10, 107.5, 410, 109.5])} dark pixels`);
  });

  finish();
}

main().catch((e) => { console.error(e); process.exit(2); });
