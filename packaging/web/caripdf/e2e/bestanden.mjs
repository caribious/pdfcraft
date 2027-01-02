// CaribiPDF web e2e: files in and out of the browser. Every export downloads a real file of its
// kind, an image and an attachment picked from the computer land in the document, and a digital
// signature made here verifies. A browser has no picker for where to save; until 31-12-2026 all of
// these answered with an error instead. Usage as run.mjs.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { HERE, OUT, check, cli, sleep, start } from "./harness.mjs";

const fixture = join(HERE, "proefafschrift.pdf");
const h = await start(fixture);
const { s, c, js, api, input, state, until, step, open, download, finish } = h;

// Files the page asks for are given to it as if the user picked them.
let choose = null;
await s("Page.setInterceptFileChooserDialog", { enabled: true });
await s("DOM.enable");
c.on((m) => {
  if (m.method !== "Page.fileChooserOpened") return;
  const file = choose; choose = null;
  if (file) s("DOM.setFileInputFiles", { files: [file], backendNodeId: m.params.backendNodeId }).catch((e) => console.log("choose:", e.message));
});
const widgets = async (query) => (await api("ui.inspect", query ? { query } : {})).widgets ?? [];
// A widget in reach, once it stands still: a dialog that is still opening takes no click.
const find = (role, label) => until(`${role} ${label}`, async () => {
  const look = async () => (await widgets(label)).find((w) => w.role === role && w.label === label && w.rect && w.enabled !== false);
  const a = await look(); if (!a) return null;
  await sleep(120); const b = await look();
  return b && JSON.stringify(a.rect) === JSON.stringify(b.rect) ? b : null;
}, 20000);
const press = async (role, label) => {
  const w = await until(`${role} ${label}`, () => find(role, label), 8000);
  await input("ui.click", { x: (w.rect[0] + w.rect[2]) / 2, y: (w.rect[1] + w.rect[3]) / 2 });
  await sleep(500);
};
const fill = async (label, text) => {
  const w = await until(`field ${label}`, async () => (await widgets(label)).find((x) => /Input$/.test(x.role) && x.label === label && x.rect), 8000);
  await input("ui.click", { x: (w.rect[0] + w.rect[2]) / 2, y: (w.rect[1] + w.rect[3]) / 2 }); await sleep(250);
  await input("ui.key", { key: "A", modifiers: { command: true } });
  await input("ui.type", { text }); await sleep(250);
};
const saved = async (name) => { const f = join(OUT, name); writeFileSync(f, readFileSync(await download("file.save_as"))); return f; };

// The app is a download of tens of megabytes: the page says that it is coming, and what to do when it
// breaks off. Until 02-01-2027 both were an empty grey page.
await step("the app's download breaks off", async () => {
  const page = () => js(`const box = document.getElementById("loading"); return box && { text: box.querySelector("p").textContent, again: !box.querySelector("button").hidden };`);
  let broken = false; const waiting = new Set();
  c.on((m) => {
    if (m.method !== "Fetch.requestPaused") return;
    if (broken) s("Fetch.failRequest", { requestId: m.params.requestId, errorReason: "ConnectionReset" }).catch(() => {});
    else waiting.add(m.params.requestId);
  });
  await s("Fetch.enable", { patterns: [{ urlPattern: "*_bg.wasm" }] });
  s("Page.navigate", { url: h.address }).catch(() => {});
  await until("the app's download", async () => waiting.size > 0);
  const coming = await until("the loading message", page);
  check("the page says that the app is loading", /^Loading/.test(coming.text) && !coming.again, coming.text);
  broken = true;
  for (const requestId of waiting) await s("Fetch.failRequest", { requestId, errorReason: "ConnectionReset" }).catch(() => {});
  const off = await until("the message about the failure", async () => { const now = await page(); return now?.again && now; });
  check("a download that breaks off is told, with a way to try again", /could not be loaded/.test(off.text), off.text);
  await s("Fetch.disable");
  // What the console says about the break is meant here.
  h.errors.length = 0;
  await js(`document.querySelector("#loading button").click();`);
  await h.ready();
  check("trying again starts the app", await page() === null);
  await sleep(1500);
});
await step("open", async () => { await open(); await sleep(1000); });

for (const [cmd, what, holds] of [
  ["export.docx", "Word", (b) => b.subarray(0, 2).toString() === "PK" && b.includes("word/document.xml")],
  ["export.pptx", "PowerPoint", (b) => b.subarray(0, 2).toString() === "PK" && b.includes("ppt/presentation.xml")],
  ["export.html", "HTML", (b) => /<html/i.test(b.toString("utf8")) && b.length > 500],
  ["export.rtf", "RTF", (b) => b.subarray(0, 5).toString() === "{\\rtf"],
]) await step(`export to ${what}`, async () => {
  const bytes = readFileSync(await download(cmd));
  check(`export to ${what} downloads a ${what} file`, holds(bytes), `${bytes.length} bytes`);
});

await step("attach a file", async () => {
  const note = join(OUT, "notitie.txt");
  writeFileSync(note, "bijlage uit de browser");
  choose = note;
  await api("ui.command", { id: "edit.attach" }, true);
  await until("the attachment", async () => (await widgets("notitie.txt")).length > 0 || /ttach/.test((await state()).notice || ""), 8000);
  const pdf = readFileSync(await saved("met-bijlage.pdf"));
  check("a picked file is attached to the PDF", pdf.includes("notitie.txt") || pdf.includes("EmbeddedFile"));
});

await step("add an image", async () => {
  // A 60 × 40 red picture.
  const png = await js(`const c = document.createElement("canvas"); c.width = 60; c.height = 40; const g = c.getContext("2d"); g.fillStyle = "#ff0000"; g.fillRect(0, 0, 60, 40); return c.toDataURL("image/png").split(",")[1];`);
  const image = join(OUT, "logo.png");
  writeFileSync(image, Buffer.from(png, "base64"));
  const before = (readFileSync(join(OUT, "met-bijlage.pdf"), "latin1").match(/\/Subtype\s*\/Image/g) ?? []).length;
  choose = image;
  await api("ui.command", { id: "edit.image" }, true);
  await sleep(2500);
  // Where it asks for a place, the middle of the page is one.
  const r = (await state()).active.pages_on_screen[0].rect;
  await input("ui.click", { x: (r[0] + r[2]) / 2, y: (r[1] + r[3]) / 2 }); await sleep(1000);
  const after = (readFileSync(await saved("met-beeld.pdf"), "latin1").match(/\/Subtype\s*\/Image/g) ?? []).length;
  check("a picked image is in the PDF", after === before + 1, `${before} → ${after} images`);
});

await step("sign", async () => {
  await api("ui.command", { id: "sign.certify_invisible" }); await sleep(600);
  await fill("Name", "Proef Tekenaar");
  await fill("Password", "geheim123");
  await fill("Confirm Password", "geheim123");
  await h.shot("ondertekenen");
  const id = await download(null, "the digital ID", () => press("Button", "Save"));
  check("a new digital ID downloads", readFileSync(id)[0] === 0x30, `${readFileSync(id).length} bytes`);
  await until("the ID to choose", () => find("Button", "Continue"), 8000);
  await press("Button", "Continue");
  await fill("Digital ID password", "geheim123");
  const signed = join(OUT, "ondertekend.pdf");
  writeFileSync(signed, readFileSync(await download(null, "the signed PDF", () => press("Button", "Sign"))));
  const report = cli([{ tool: "doc_open", args: { path: signed } }, { tool: "sign_list", args: { doc: 1 } }]);
  check("the signed PDF verifies", /Proef Tekenaar/.test(JSON.stringify(report.steps[1])) && /has not been modified since this signature/.test(JSON.stringify(report.steps[1])), JSON.stringify(report.steps[1]).slice(0, 200));
});

// Kept in this browser when that is asked for: after the page is opened anew it is there, signs with
// its password, and is the user's own, so the signature is valid.
await step("keep a digital ID", async () => {
  const again = async () => { await s("Page.navigate", { url: "about:blank" }); await sleep(500); await open(); await sleep(1000); await api("ui.command", { id: "sign.certify_invisible" }); await sleep(800); };
  await again();
  check("an ID nobody asked to keep is gone with the page", (await widgets("Confirm Password")).length > 0 && !(await widgets("Proef Tekenaar")).length);
  await fill("Name", "Bewaarde Tekenaar"); await fill("Password", "geheim123"); await fill("Confirm Password", "geheim123");
  await press("CheckBox", "Keep this ID in this browser (its password is still asked for)");
  await h.shot("id-bewaren");
  await download(null, "the digital ID", () => press("Button", "Save"));
  await again();
  check("a kept ID is there on the next visit", (await widgets("Bewaarde Tekenaar")).length > 0);
  await press("Button", "Continue"); await fill("Digital ID password", "geheim123");
  await download(null, "the signed PDF", () => press("Button", "Sign")); await sleep(1500);
  const bar = JSON.stringify(await widgets()); await h.shot("eigen-handtekening");
  check("one's own signature is valid", !/unknown|couldn't be verified/i.test(bar) && /valid/i.test(bar), (bar.match(/"[^"]*(signature|valid|unknown)[^"]*"/gi) ?? []).slice(0, 4).join(" "));
});

finish();
