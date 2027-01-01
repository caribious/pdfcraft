// CaribiPDF web e2e: the tools do what their names say. Each step runs a tool the way a user does
// (its dialog filled in, its place on the page clicked or dragged), saves the PDF and looks with
// pdfcraft-cli at what is in it. Usage as run.mjs; ONLY=word runs the steps with that word in
// their name, PART=0/4 .. 3/4 a quarter of them; without either, the four quarters run at once.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { CLI, HERE, OUT, REPO, check, cli, proof, sleep, start } from "./harness.mjs";

if (!process.env.ONLY && !process.env.PART) {
  const quarter = (i) => new Promise((done) => {
    const p = spawn(process.execPath, process.argv.slice(1), { env: { ...process.env, PART: `${i}/4` } });
    let out = ""; p.stdout.on("data", (d) => { out += d; }); p.stderr.on("data", (d) => { out += d; });
    p.on("close", (code) => { console.log(out); done(code === 0); });
  });
  const green = (await Promise.all([0, 1, 2, 3].map(quarter))).every(Boolean);
  proof(process.argv[2] ? null : process.env.E2E_DIST ?? join(REPO, "dist/web"), green);
  console.log(green ? "all four quarters passed" : "NOT all quarters passed");
  process.exit(green ? 0 : 1);
}

// Three pages: the made-up bank statement twice, then a small form.
const three = join(OUT, "drie.pdf");
const statement = join(HERE, "proefafschrift.pdf"), form = join(REPO, "crates/ui-egui/tests/data/form.pdf");
execFileSync(CLI, ["combine", statement, statement, form, "--out", three]);
const FORM = { w: 300, h: 400 }, SHEET = { w: 612, h: 792 };

const h = await start(three);
const { s, c, api, input, state, until, open, download, finish } = h;
await s("Page.enable");
await s("Page.setInterceptFileChooserDialog", { enabled: true });
await s("DOM.enable");
// Right after a click Chrome shows its own save window, which nobody answers here: save as Firefox
// and Safari do, with a download.
await s("Page.addScriptToEvaluateOnNewDocument", { source: "delete window.showSaveFilePicker;" });
let choose = null;
c.on((m) => {
  // Leaving a changed document asks first.
  if (m.method === "Page.javascriptDialogOpening") s("Page.handleJavaScriptDialog", { accept: true }).catch(() => {});
  if (m.method !== "Page.fileChooserOpened" || !choose) return;
  const files = [choose].flat(); choose = null;
  s("DOM.setFileInputFiles", { files, backendNodeId: m.params.backendNodeId }).catch((e) => console.log("choose:", e.message));
});

const key = (k, modifiers = {}) => input("ui.key", { key: k, modifiers });
const widgets = async (query) => (await api("ui.inspect", query ? { query } : {})).widgets ?? [];
const middle = (r) => ({ x: (r[0] + r[2]) / 2, y: (r[1] + r[3]) / 2 });
// A widget in reach, once it stands still: a dialog that is still opening takes no click.
const find = (role, label) => until(`${role} ${label}`, async () => {
  const look = async () => (await widgets(label)).find((w) => w.role === role && w.label === label && w.rect && w.enabled !== false);
  const a = await look(); if (!a) return null;
  await sleep(120); const b = await look();
  return b && JSON.stringify(a.rect) === JSON.stringify(b.rect) ? b : null;
}, 20000);
const press = async (role, label) => { await input("ui.click", middle((await find(role, label)).rect)); await sleep(500); };
const fill = async (role, label, text) => {
  // On a busy computer the first click can come too early: look whether the text arrived.
  for (let i = 0; i < 4; i++) {
    await input("ui.click", middle((await find(role, label)).rect)); await sleep(200); await key("A", { command: true }); await input("ui.type", { text }); await sleep(300);
    const w = (await widgets(label)).find((x) => x.role === role && x.label === label);
    if (role === "PasswordInput" ? (w?.value ?? "").length === text.length || w?.value == null : w?.value === text) return;
  }
  throw new Error(`${label} doesn't take "${text}"`);
};
const run = async (id, click = false) => { await api("ui.command", { id }, click); await sleep(700); };
// A button that opens the browser's file chooser: it only does for a real click.
const pick = async (label) => {
  const at = middle((await find("Button", label)).rect);
  for (const [type, buttons] of [["mousePressed", 1], ["mouseReleased", 0]]) await s("Input.dispatchMouseEvent", { type, ...at, button: "left", buttons, clickCount: 1 });
  await sleep(1500);
};
// A place on the page in view, in its points from the bottom left.
const place = async ([x, y], size = SHEET) => {
  // Once the page stands still: a panel that opens beside it moves it.
  let r = null;
  await until("the page to stand still", async () => { const now = (await state()).active.pages_on_screen[0].rect, still = JSON.stringify(now) === JSON.stringify(r); r = now; return still; });
  return { x: r[0] + (x / size.w) * (r[2] - r[0]), y: r[1] + (1 - y / size.h) * (r[3] - r[1]) };
};
const drag = async (from, to, size) => {
  const [a, b] = [await place(from, size), await place(to, size)];
  const at = (type, p, buttons) => s("Input.dispatchMouseEvent", { type, x: p.x, y: p.y, button: "left", buttons, clickCount: 1 });
  await at("mouseMoved", a, 0); await sleep(100); await at("mousePressed", a, 1); await sleep(100);
  for (let i = 1; i <= 6; i++) { await at("mouseMoved", { x: a.x + ((b.x - a.x) * i) / 6, y: a.y + ((b.y - a.y) * i) / 6 }, 1); await sleep(40); }
  await at("mouseReleased", b, 0); await sleep(700);
};
let n = 0;
const save = async () => { if (process.env.E2E_DEBUG) { await h.shot(`voor-opslaan-${n + 1}`); const st = await state(); console.log("  ", st.quick_tool, st.notice ?? ""); } const f = join(OUT, `na-${++n}.pdf`); writeFileSync(f, readFileSync(await download("file.save_as"))); return f; };
const info = (f, ...more) => JSON.parse(execFileSync(CLI, ["info", f, ...more], { encoding: "utf8" }));
const text = (f, page) => execFileSync(CLI, ["text", f, ...(page ? ["--page", String(page)] : [])], { encoding: "utf8" });
const ask = (f, tool, args = {}) => cli([{ tool: "doc_open", args: { path: f } }, { tool, args: { doc: 1, ...args } }]).steps[1].result;
const comments = (f) => JSON.stringify(ask(f, "comment_list"));

// Each step starts with the document as it was.
const only = process.env.ONLY, [part, parts] = (process.env.PART ?? "0/1").split("/").map(Number);
if (!(part < parts)) throw new Error("PART counts from 0: 0/3, 1/3, 2/3");
let steps = 0;
const step = async (name, f, file = three) => {
  if (only ? !name.includes(only) : steps++ % parts !== part) return;
  await h.step(name, async () => {
    await s("Page.navigate", { url: "about:blank" }); await sleep(30);
    await open(file); await sleep(500);
    await f();
  });
};

// Three lines of Helvetica, set as Word sets them: one string a line.
// In the output folder, where the command line may read.
const LETTERS = join(OUT, "proefletters.pdf"); writeFileSync(LETTERS, readFileSync(join(HERE, "proefletters.pdf")));
const SOORTEN = join(OUT, "proefsoorten.pdf"); writeFileSync(SOORTEN, readFileSync(join(HERE, "proefsoorten.pdf")));
const letter = join(OUT, "brief.pdf"), large = join(OUT, "groot.pdf"), invoice = join(OUT, "factuur.pdf");
// An invoice: a table with lines, then rows whose columns only the gaps between them show.
const wide = (t) => [...t].reduce((w, ch) => w + (/\d|\$/.test(ch) ? 6.672 : ch === "%" ? 10.668 : 3.336), 0);
const cell = (x, y, t) => `BT /F1 12 Tf ${x.toFixed(2)} ${y} Td (${t}) Tj ET`;
const INVOICE = ["0.5 w 70 694 196 20 re 182 694 m 182 714 l S", cell(74, 700, "Lunch on board"), cell(186, 700, "$ 240,00"),
  ...["382,08", "1.254,72", "254,72"].flatMap((t, i) => [cell(400 - wide("6%"), 640 - 30 * i, "6%"), cell(470 - wide(`$ ${t}`), 640 - 30 * i, `$ ${t}`)])].join("\n");
for (const [file, spare, drawn] of [[letter, ""], [large, "% a remark no one reads\n".repeat(20000)], [invoice, "", INVOICE]]) {
  const lines = ["Dear customer, we have received your payment for the boat trip of", "Saturday and would like to thank you for it. The boat leaves at nine", "in the morning from the pier."];
  const body = drawn ?? `${spare}BT /F1 12 Tf 14 TL 72 700 Td ${lines.map((l) => `(${l}) Tj T*`).join(" ")} ET`;
  const objects = ["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
    `<< /Length ${body.length} >>\nstream\n${body}\nendstream`, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"];
  let out = "%PDF-1.7\n"; const at = objects.map((o, i) => { const x = out.length; out += `${i + 1} 0 obj\n${o}\nendobj\n`; return x; });
  const xref = out.length;
  out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n${at.map((x) => `${String(x).padStart(10, "0")} 00000 n \n`).join("")}trailer << /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF`;
  writeFileSync(file, out, "latin1");
}

// ---- pages ----
await step("delete a page", async () => { await run("page.delete"); await press("Button", "Delete"); check("delete a page", info(await save()).pages === 2); });
await step("rotate a page", async () => { await run("page.rotate"); const p = info(await save()).first_page_pt; check("rotate a page", p[0] > p[1], p.join(" × ")); });
await step("insert a blank page", async () => { await run("page.insert_blank"); check("insert a blank page", info(await save()).pages === 4); });
await step("insert pages of a file", async () => {
  choose = form; await run("page.insert", true); await sleep(1500);
  if ((await widgets()).some((w) => /Dialog/.test(w.role))) { await h.shot("invoegen"); const ok = (await widgets()).find((w) => w.role === "Button" && /^(Insert|OK)$/.test(w.label)); await input("ui.click", middle(ok.rect)); await sleep(800); }
  check("insert pages of a file", info(await save()).pages === 4);
});
await step("reverse the pages", async () => { await run("page.reverse"); check("reverse the pages", info(await save()).first_page_pt[0] === 300); });
await step("split", async () => {
  await run("page.split");
  const zipOrPdf = readFileSync(await download(null, "the parts", () => press("Button", "Split")));
  check("split gives the parts", zipOrPdf.length > 1000, zipOrPdf.subarray(0, 4).toString("latin1"));
});
await step("extract a page", async () => {
  await run("page.extract"); await fill("TextInput", "Pages", "3"); await press("Button", "Extract");
  await until("the extracted page", async () => (await state()).documents.length === 2, 8000);
  check("extract a page", info(await save()).first_page_pt[0] === 300);
});

// ---- marks ----
await step("watermark", async () => { await run("edit.watermark"); await fill("MultilineTextInput", "Text", "PROEFDRUK"); await press("Button", "OK"); check("watermark is on every page", (text(await save()).match(/PROEFDRUK/g) ?? []).length === 3); });
await step("header", async () => { await run("edit.header_footer"); await fill("MultilineTextInput", "Center Header Text", "KOPTEKST"); await press("Button", "OK"); check("header is on every page", (text(await save()).match(/KOPTEKST/g) ?? []).length === 3); });
await step("bates numbering of files", async () => {
  await run("edit.bates_files"); choose = [form];
  await pick("Browse…");
  const f = join(OUT, "bates.pdf"); writeFileSync(f, readFileSync(await download(null, "the numbered copy", () => press("Button", "Number"))));
  check("bates numbering of files", /000001/.test(text(f)));
});

// Each takes back what the one before it put on the pages.
for (const [name, add, field, remove] of [["watermark", "edit.watermark", "Text", "edit.watermark.remove"], ["header", "edit.header_footer", "Center Header Text", "edit.header_footer.remove"]])
  await step(`${name} comes off again`, async () => {
    await run(add); await fill("MultilineTextInput", field, "WEGERMEE"); await press("Button", "OK"); await sleep(600);
    await run(remove); await sleep(500);
    const ok = (await widgets()).find((w) => w.role === "Button" && /^(Remove|OK|Yes)$/.test(w.label)); if (ok) { await input("ui.click", middle(ok.rect)); await sleep(600); }
    const t = text(await save()); check(`${name} comes off again`, !t.includes("WEGERMEE") && t.includes("CONTOSO"));
  });
await step("background", async () => { await run("edit.background"); await press("Button", "OK"); const f = await save(); check("background is added", info(f).pages === 3 && readFileSync(f).length !== readFileSync(three).length); });

await step("watermark of a file", async () => {
  await run("edit.watermark"); await press("RadioButton", "File"); choose = three; await pick("Browse…"); await press("Button", "OK"); await sleep(800);
  const f = await save(); check("watermark of a file", (text(f).match(/CONTOSO/g) ?? []).length === 1, `${(text(f).match(/CONTOSO/g) ?? []).length} times`);
}, form);

// ---- several files ----
await step("an action on a file", async () => {
  await run("actions.distribution"); choose = three; const f = join(OUT, "actie.pdf");
  writeFileSync(f, readFileSync(await download(null, "the finished file", () => pick("Start"))));
  check("an action on a file", info(f).pages === 3);
});
await step("combine files", async () => {
  choose = [form, three]; await run("create.multiple", true);
  await until("the combined file", async () => (await state()).documents.length === 2, 8000);
  check("combine files", info(await save()).pages === 4);
});
await step("replace a page", async () => {
  choose = form; await run("page.replace", true); await press("Button", "OK"); await sleep(800);
  const t = text(await save(), 1); check("replace a page", !t.includes("CONTOSO"), t.slice(0, 80));
});
await step("export to images", async () => {
  await run("export.image");
  const b = readFileSync(await download(null, "the pictures", () => press("Button", "Export")));
  check("export to images", b.subarray(1, 4).toString() === "PNG" || b.subarray(0, 2).toString() === "PK", `${b.length} bytes`);
});

// ---- protect and redact ----
await step("password", async () => {
  await run("protect.password"); await fill("PasswordInput", "Type Password", "geheim123"); await fill("PasswordInput", "Re-type Password", "geheim123"); await press("Button", "Apply");
  const f = await save();
  let opens = true; try { info(f); } catch { opens = false; }
  check("password is asked for", !opens && info(f, "--password", "geheim123").pages === 3);
});
await step("redact a word", async () => {
  await run("redact.search"); await fill("TextInput", "Text to find", "CONTOSO"); await press("Button", "Mark all"); await sleep(800);
  await run("redact.apply");
  const ok = (await widgets()).filter((w) => w.role === "Button" && /^(OK|Apply|Continue|Redact|Yes)$/.test(w.label)).pop();
  if (ok) { await input("ui.click", middle(ok.rect)); await sleep(1500); }
  const more = (await widgets()).filter((w) => w.role === "Button" && /^(No|Not now)$/.test(w.label)).pop(); if (more) { await input("ui.click", middle(more.rect)); await sleep(500); }
  await h.shot("redactie");
  const f = await save(); check("a redacted word is gone", !/CONTOSO/.test(text(f)) && /SPRINGFIELD/.test(text(f)));
});
await step("remove hidden information", async () => { await run("protect.remove_hidden"); await press("Button", "Remove"); await sleep(800); check("hidden information goes", info(await save()).bookmarks === 0); });

// The file as it came out of "password", opened with its password.
await step("security comes off again", async () => {
  await run("protect.password"); await fill("PasswordInput", "Type Password", "geheim123"); await fill("PasswordInput", "Re-type Password", "geheim123"); await press("Button", "Apply");
  const locked = await save();
  await s("Page.navigate", { url: "about:blank" }); await open(locked).catch(() => {}); await sleep(800); await h.shot("wachtwoord");
  const box = (await widgets()).find((w) => w.role === "PasswordInput"); await input("ui.click", middle(box.rect)); await sleep(200); await input("ui.type", { text: "geheim123" }); await key("Enter"); await sleep(1500);
  await run("protect.remove"); await sleep(500); await h.shot("beveiliging");
  const ok = (await widgets()).find((w) => w.role === "Button" && /^(Remove|OK|Yes)/.test(w.label) && w.rect[0] > 290); if (ok) { await input("ui.click", middle(ok.rect)); await sleep(600); }
  let pages = 0; try { pages = info(await save()).pages; } catch { /* still asks for the password */ }
  check("security comes off again", pages === 3);
});
await step("reduce the file size", async () => {
  await run("optimize.reduce"); const f = join(OUT, "kleiner.pdf");
  writeFileSync(f, readFileSync(await download(null, "the smaller file", () => press("Button", "Reduce"))));
  check("reduce the file size", text(f).includes("in the morning from the pier.") && readFileSync(f).length < readFileSync(large).length / 2, `${readFileSync(large).length} → ${readFileSync(f).length} bytes`);
}, large);
await step("compare with a file", async () => {
  choose = form; await run("doc.compare", true);
  await press("Button", "Compare"); await sleep(1500);
  const st = await state();
  check("compare with a file", st.documents.length === 2 && (await widgets("Compare")).length > 0 && (await widgets("Deleted")).concat(await widgets("Inserted")).concat(await widgets("Replaced")).length > 0, st.notice ?? "");
});

// ---- comments ----
for (const [id, kind] of [["square", "Square"], ["circle", "Circle"], ["line", "Line"], ["arrow", "Line"], ["cloud", "Polygon|Cloud|Square"], ["ink", "Ink"], ["highlight", "Highlight"], ["underline", "Underline"], ["strikeout", "StrikeOut"]])
  await step(`comment ${id}`, async () => {
    await run(`comment.${id}`);
    // A markup needs text under it: the name on the statement.
    if (/Highlight|Underline|Strike/.test(kind)) await drag([85, 644], [180, 644]);
    // A cloud is drawn corner by corner; a double click ends it.
    else if (id === "cloud") { for (const p of [[300, 300], [420, 300], [420, 380]]) { await input("ui.click", await place(p)); await sleep(500); } await key("Enter"); await sleep(500); }
    else await drag([300, 300], [420, 360]);
    const f = await save(), list = comments(f); check(`comment ${id}`, info(f).annotations > 0 && new RegExp(kind, "i").test(list), list.slice(0, 160));
  });
await step("comment note", async () => { await run("comment.note"); await input("ui.click", await place([300, 300])); await sleep(700); await input("ui.type", { text: "let op" }); await sleep(300); await key("Enter", { command: true }); await sleep(400); check("comment note", /let op/.test(comments(await save()))); });
await step("comment text box", async () => { await run("comment.freetext"); await drag([300, 300], [440, 350]); await h.shot("tekstvak"); await input("ui.type", { text: "in een vak" }); await sleep(400); await press("Button", "Post"); check("comment text box", /in een vak/.test(comments(await save()))); });
await step("stamp", async () => { await run("comment.stamp"); await h.shot("stempels"); const st = (await widgets("Approved")).concat(await widgets("APPROVED")).find((w) => w.rect); await input("ui.click", middle(st.rect)); await sleep(500); await input("ui.click", await place([300, 300])); await sleep(900); const f = await save(); check("stamp is on the page", /stamp/i.test(comments(f)), comments(f).slice(0, 160)); });

// ---- add to the page ----
await step("a stamp of one's own", async () => {
  await run("comment.stamp");
  // The button is at the end of the list.
  await s("Input.dispatchMouseEvent", { type: "mouseMoved", x: 140, y: 600 }); await sleep(200);
  for (let i = 0; i < 6; i++) { await s("Input.dispatchMouseEvent", { type: "mouseWheel", x: 140, y: 600, deltaX: 0, deltaY: 600 }); await sleep(150); }
  await h.shot("onderaan"); choose = three; await pick("Create custom stamp…"); await press("Button", "OK"); await sleep(600);
  await input("ui.click", await place([300, 300])); await sleep(900);
  const f = await save(); check("a stamp of one's own", /stamp/i.test(comments(f)), comments(f).slice(0, 160));
});
await step("add text", async () => { await run("edit.text"); await input("ui.click", await place([300, 300])); await sleep(700); await input("ui.type", { text: "NIEUWE REGEL" }); await sleep(300); await input("ui.click", await place([150, 200])); await sleep(800); check("added text is in the page", /NIEUWE REGEL/.test(text(await save(), 1))); });
await step("fill and sign: check mark", async () => { await run("sign.fill.check"); await input("ui.click", await place([300, 300])); await sleep(700); const f = await save(); check("a check mark is placed", readFileSync(f).length !== readFileSync(three).length && (await state()).documents[0] != null && info(f).annotations > info(three).annotations); });

// ---- a paragraph of several lines ----
// The lines of page 1: their text and where they start and end.
const linesOf = (f) => ask(f, "text_lines", { page: 1 })[0].lines;
await step("paragraph: longer text wraps", async () => {
  await run("edit.edit_text"); await input("ui.click", await place([200, 704])); await sleep(800);
  await key("Home", { command: true }); await sleep(200);
  await input("ui.type", { text: "This is a much longer opening than the letter had before. " }); await sleep(500);
  await input("ui.click", await place([300, 200])); await sleep(1000);
  const f = await save(), t = text(f).replace(/\s+/g, " ");
  check("paragraph: longer text wraps", /This is a much longer opening/.test(t) && /in the morning from the pier\./.test(t) && linesOf(f).length >= 4, `${linesOf(f).length} lines; ${JSON.stringify(linesOf(f)).slice(0, 300)}`);
}, letter);
for (const [how, of] of [["Center text", (r) => (r[0] + r[2]) / 2], ["Right align text", (r) => r[2]]]) for (const selected of [false, true])
  await step(`paragraph: ${how.toLowerCase()}${selected ? " with a selection" : ""}`, async () => {
    await run("edit.edit_text"); await input("ui.click", await place([200, 704])); await find("Button", "Alignment");
    if (selected) { await key("A", { command: true }); await sleep(300); }
    await press("Button", "Alignment");
    const item = await until(how, async () => (await widgets(how)).find((w) => w.label === how && w.rect), 5000).catch(() => null);
    if (item) { await input("ui.click", middle(item.rect)); await sleep(700); }
    await h.shot("uitlijnen");
    await input("ui.click", await place([300, 200])); await sleep(1000);
    const f = await save(), lines = linesOf(f), at = lines.map((l) => of(l.rect));
    // The last line is the short one: it started at the left edge.
    check(`paragraph: ${how.toLowerCase()}${selected ? " with a selection" : ""}`, lines.length === 3 && Math.max(...at) - Math.min(...at) < 2 && lines[2].rect[0] > 100, `${item ? "" : "no such choice; "}${at.map((x) => x.toFixed(1)).join(", ")}`);
  }, letter);

await step("flatten comments", async () => {
  await run("comment.square"); await drag([300, 300], [420, 360]); await run("comment.flatten"); await h.shot("platslaan");
  const ok = (await widgets()).find((w) => w.role === "Button" && /^(Flatten|OK|Yes)/.test(w.label) && w.rect && w.rect[0] > 290); if (ok) { await input("ui.click", middle(ok.rect)); await sleep(600); }
  const f = await save(); check("flatten comments", /"count":0/.test(comments(f)), comments(f).slice(0, 80));
});

// ---- more page tools, colours, taking back ----
await step("crop", async () => { await run("page.crop"); await drag([60, 740], [400, 560]); await sleep(500); await press("Button", "OK"); const p = info(await save()).first_page_pt; check("crop", p[0] < 400 && p[1] < 250, p.join(" × ")); });
await step("scale", async () => { await run("page.scale"); await press("Button", "Scale"); const f = await save(), p = info(f).first_page_pt; check("scale to A4", Math.abs(p[0] - 595) < 1 && Math.abs(p[1] - 842) < 1 && text(f).includes("CONTOSO"), p.join(" × ")); });
await step("duplicate a page", async () => { await run("page.duplicate"); const f = await save(); check("duplicate a page", info(f).pages === 4 && text(f, 2).includes("CONTOSO")); });
await step("undo and redo", async () => {
  await run("page.duplicate"); await run("edit.undo"); const back = (await state()).documents[0].pages; await run("edit.redo"); const again = (await state()).documents[0].pages;
  check("undo and redo", back === 3 && again === 4, `${back}, ${again}`);
});
await step("export to text", async () => {
  await run("export.text"); const t = readFileSync(await download(null, "the text", () => press("Button", "Export")), "utf8");
  check("export to text", t.includes("CONTOSO") && t.split("47,916.30").length === 3, `${t.split("47,916.30").length - 1} times on two pages`);
});
await step("convert to grayscale", async () => { await run("prepress.convert_colors"); await press("RadioButton", "Grayscale"); await press("Button", "Convert"); await sleep(1200); const f = await save(); check("convert to grayscale", info(f).pages === 3 && text(f).includes("CONTOSO") && (await state()).documents[0] != null); });
await step("sanitize", async () => { await run("redact.sanitize"); await press("Button", "Sanitize"); await sleep(1200); const f = await save(); check("sanitize", info(f).bookmarks === 0 && text(f).includes("CONTOSO")); });
await step("a typed signature", async () => {
  await run("sign.fill.signature"); await fill("TextInput", "Type text", "J. Proef"); await press("Button", "Apply"); await input("ui.click", await place([300, 300])); await sleep(900);
  // Saving asks whether to lock it into the page.
  const f = join(OUT, "getekend.pdf"); writeFileSync(f, readFileSync(await download(null, "the signed copy", async () => { await api("ui.command", { id: "file.save_as" }); await press("Button", "Lock and save"); })));
  check("a typed signature", readFileSync(f).length > readFileSync(three).length + 500 && info(f).annotations === info(three).annotations, `${readFileSync(three).length} → ${readFileSync(f).length} bytes`);
});
await step("measure a distance", async () => { await run("measure.distance"); for (const p of [[100, 300], [300, 300]]) { await input("ui.click", await place(p)); await sleep(600); } await key("Enter"); await sleep(500); const t = comments(await save()); check("measure a distance", /2[.,]7\d* ?in|Distance/.test(t), t.slice(0, 200)); });
await step("find", async () => { await run("edit.find"); await input("ui.type", { text: "CONTOSO" }); await sleep(300); await key("Enter"); await sleep(1000); await h.shot("zoeken"); const w = JSON.stringify((await widgets()).map((x) => x.label)); check("find", /\b[12] of 2\b/.test(w), w.match(/[^"]*(of|\/) ?\d+[^"]*/)?.[0] ?? "no count"); });

// ---- an invoice ----
await step("edit an invoice", async () => {
  await api("ui.command", { id: "edit.edit_text" }); await sleep(2000);
  const field = async () => (await api("ui.inspect", { focused: true })).widgets.find((w) => w.role === "MultilineTextInput")?.value;
  const retype = async (at, was, text) => {
    // One click is enough, however long a busy computer takes to open the field.
    const since = Date.now();
    await input("ui.click", await place(at)); await until(`the field of "${was}"`, async () => (await field()) !== undefined, 15000).catch(() => {});
    if (process.env.E2E_DEBUG) console.log("  ", was, Date.now() - since, "ms");
    if (process.env.E2E_DEBUG && (await field()) === undefined) { await h.shot("klik-weg"); console.log("  ", JSON.stringify(await place(at)), JSON.stringify((await state()).active).slice(0, 900)); }
    check(`a click on "${was}" opens that cell alone`, (await field()) === was, JSON.stringify(await field()));
    await key("A", { command: true }); await input("ui.type", { text }); await sleep(300);
    await input("ui.click", await place([560, 400])); await until("the field to close", async () => (await field()) === undefined, 5000); await sleep(600);
  };
  await retype([90, 704], "Lunch on board", "Dinner");
  await retype([394, 644], "6%", "21%");
  await retype([450, 584], "$ 254,72", "$ 18.254,72");
  await h.shot("factuur");
  const before = await save();
  await retype([90, 704], "Dinner", "Dinner on board, drinks, fruit and dessert");
  await h.shot("factuur-lang");
  // The line between the two cells stands at 182; at its own size the text would end well past it.
  const row = ask(await save(), "text_lines", { page: 1 })[0].lines.filter((l) => l.rect[1] < 100);
  const long = row.find((l) => l.text.trim() === "Dinner on board, drinks, fruit and dessert"), amount = row.find((l) => l.text.trim() === "$ 240,00");
  check("text too long for its cell is set tighter and stays in it", !!long && long.rect[2] <= 182.1 && Math.abs((amount?.rect[0] ?? 0) - 186) < 0.5 && row.length === 2, JSON.stringify(row.map((l) => [l.text, l.rect, l.size])));
  const lines = ask(before, "text_lines", { page: 1 })[0].lines;
  const has = (t) => lines.find((l) => l.text.trim() === t);
  check("the cell beside the changed one stays", Math.abs((has("$ 240,00")?.rect[0] ?? 0) - 186) < 0.5 && !!has("Dinner"), JSON.stringify(lines.map((l) => l.text)));
  check("the amount beside the changed per cent stays", Math.abs((has("$ 382,08")?.rect[2] ?? 0) - 470) < 0.5 && !!has("21%"));
  check("a longer amount ends where its column does", Math.abs((has("$ 18.254,72")?.rect[2] ?? 0) - 470) < 0.5, JSON.stringify(has("$ 18.254,72")?.rect));
}, invoice);

// ---- letters a font lacks ----
// proefletters.pdf is two lines printed by Chrome from Inter (assets/fonts), which leaves in the file
// only the letters they use: an accent goes on the letter that is there, and the rest stays.
await step("letters the font lacks", async () => {
  const size = { w: 300, h: 224.88 };
  const field = async () => (await api("ui.inspect", { focused: true })).widgets.find((w) => w.role === "MultilineTextInput")?.value;
  await api("ui.command", { id: "edit.edit_text" }); await sleep(2000);
  const at = ask(LETTERS, "text_lines", { page: 1 })[0].lines[0].rect;
  for (const [was, now] of [["Bedankt voor uw boeking", "\u00c9\u00e9n caf\u00e9 in Belgi\u00eb"], ["\u00c9\u00e9n caf\u00e9 in Belgi\u00eb", "Bedankt, Ren\u00e9 Kova\u010d"]]) {
    await input("ui.click", await place([at[0] + 20, size.h - (at[1] + at[3]) / 2], size)); await until("the field", async () => (await field()) !== undefined, 15000).catch(() => {});
    check(`the field holds "${was}"`, (await field()) === was, JSON.stringify(await field()));
    await key("A", { command: true }); await input("ui.type", { text: now }); await sleep(300);
    await input("ui.click", await place([250, 30], size)); await until("the field to close", async () => (await field()) === undefined, 5000); await sleep(600);
    await h.shot("letters");
    const f = await save();
    const p = ask(f, "text_paragraphs", { page: 1 })[0].paragraphs, lines = ask(f, "text_lines", { page: 1 })[0].lines;
    check(`"${now}" stays in the document's letters`, p.length === 2 && p[0].editor_text === now && !/Helvetica/.test(JSON.stringify(lines)) && /\+Inter/.test(JSON.stringify(lines.filter((l) => l.rect[1] < at[3]))), JSON.stringify([p.map((x) => x.editor_text), lines.map((l) => l.font ?? l.base_font)]));
  }
}, LETTERS);
// proefsoorten.pdf (maak-proefsoorten.py) is three lines in fonts that are no TrueType: bare CFF, Type 1, Type 3.
await step("letters fonts of other kinds lack", async () => {
  const size = { w: 300, h: 224.88 }, now = "Ren\u00e9 Kova\u010d is \u00e9\u00e9n";
  const field = async () => (await api("ui.inspect", { focused: true })).widgets.find((w) => w.role === "MultilineTextInput")?.value;
  await api("ui.command", { id: "edit.edit_text" }); await sleep(2000);
  for (const [row, kind] of ["CFF", "Type 1", "Type 3"].entries()) {
    await input("ui.click", await place([60, size.h - 186 + 60 * row], size)); await until("the field", async () => (await field()) !== undefined, 15000).catch(() => {});
    await key("A", { command: true }); await input("ui.type", { text: now }); await sleep(300);
    await input("ui.click", await place([270, 218], size)); await until("the field to close", async () => (await field()) === undefined, 5000); await sleep(600);
  }
  await h.shot("soorten");
  const f = await save(), p = ask(f, "text_paragraphs", { page: 1 })[0].paragraphs, lines = ask(f, "text_lines", { page: 1 })[0].lines;
  for (const [row, kind] of ["CFF", "Type 1", "Type 3"].entries()) check(`${kind} keeps its letters`, p.length === 3 && p[row].editor_text === now && lines.some((l) => l.font.startsWith("ABC"[row] + "AAAAA+") || l.font.startsWith("ABC"[row] + "AAAAA")), JSON.stringify([p.map((x) => x.editor_text), lines.map((l) => l.font)]));
}, SOORTEN);

// ---- the form ----
await step("fill the form", async () => {
  await input("ui.click", await place([150, 361], FORM)); await sleep(500); await input("ui.type", { text: "Jan Proef" }); await key("Tab"); await sleep(400);
  await input("ui.click", await place([28, 318], FORM)); await sleep(500);
  const f = await save(); check("form text is filled in", JSON.stringify(ask(f, "form_fields")).includes("Jan Proef"));
  check("form box is ticked", /"(Yes|On)"/.test(JSON.stringify(ask(f, "form_fields").fields?.find?.((x) => x.name === "agree") ?? ask(f, "form_fields"))));
  await run("form.flatten"); const ok = (await widgets()).filter((w) => w.role === "Button" && /^(OK|Flatten|Continue|Yes)$/.test(w.label)).pop(); if (ok) { await input("ui.click", middle(ok.rect)); await sleep(700); }
  const g = await save(); check("flattened form keeps its text", info(g).fields === 0 && /Jan Proef/.test(text(g)), `${info(g).fields} fields`);
}, form);
await step("clear the form", async () => {
  await input("ui.click", await place([150, 361], FORM)); await sleep(500); await input("ui.type", { text: "Jan Proef" }); await key("Tab"); await sleep(400);
  await run("form.clear"); check("cleared form is empty", !JSON.stringify(ask(await save(), "form_fields")).includes("Jan Proef"));
}, form);
await step("add a form field", async () => { await run("form.add.text"); await drag([40, 275], [240, 300], FORM); check("add a form field", info(await save()).fields === 6); }, form);
await step("form data goes out and in", async () => {
  await input("ui.click", await place([150, 361], FORM)); await sleep(500); await input("ui.type", { text: "Jan Proef" }); await key("Tab"); await sleep(400);
  const data = join(OUT, "gegevens.xfdf"); writeFileSync(data, readFileSync(await download("form.export_data", "the form's data")));
  await run("form.clear"); choose = data; await run("form.import_data", true); await sleep(1000);
  check("form data goes out and in", /Jan Proef/.test(readFileSync(data, "utf8")) && JSON.stringify(ask(await save(), "form_fields")).includes("Jan Proef"));
}, form);

finish();
