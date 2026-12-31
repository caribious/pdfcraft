#!/usr/bin/env node
// CaribiPDF web e2e, bank statement: edits a statement as an AFP print driver writes it, in the
// real web build in headless Chrome, and checks the saved PDF with pdfcraft-cli.
//
//   node afschrift.mjs                         against the local build in dist/web (served here)
//   node afschrift.mjs https://pdf.caribious.com
//
// The test file proefafschrift.pdf is made up (maak-proefafschrift.py writes it, with the places
// to click in proefafschrift.json): bitmap Type 3 fonts shown at 0.24 Tf that hold a glyph only for
// the characters on the page, amounts drawn twice (white under black), weight in the font's AFP
// name alone, rows aligned with blanks. Each of those once broke editing:
//   * a letter the font has no glyph for was written anyway and left a gap;
//   * a click on an amount took the white copy, and the text typed was white on white;
//   * the stand-in face was set at 0.24 points, so the row seemed deleted; the field typed at 1 px;
//   * a retyped bold heading came back regular, and a word made bold vanished;
//   * a row in the serif or the fixed-pitch face was retyped in Helvetica.
// A word made bold is set in the statement's own bold font when that has its letters.
// E2E_DIST=dir serves another build than dist/web (an older one, to see the test fail on it).
// Each step prints ✓ or ✗; a failure saves a screenshot in the output folder. Exit 1 on any ✗.
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { HERE, OUT, CLI, check, sleep, start, cli } from "./harness.mjs";

const FIXTURE = join(HERE, "proefafschrift.pdf");
const { page: PAGE, rows: ROWS } = JSON.parse(readFileSync(join(HERE, "proefafschrift.json"), "utf8"));

async function main() {
  const { js, api, input, state, until, shot, step, open, download, finish } = await start(FIXTURE);

  // Where a point of the page (from its top left) is on screen.
  const at = async ([x, y]) => {
    const r = (await state()).active.pages_on_screen[0].rect;
    return { x: r[0] + (x / PAGE[0]) * (r[2] - r[0]), y: r[1] + (y / PAGE[1]) * (r[3] - r[1]) };
  };
  const offPage = async () => { const r = (await state()).active.pages_on_screen[0].rect; return { x: r[2] + 30, y: (r[1] + r[3]) / 2 }; };
  const openField = async () => (await api("ui.inspect", { focused: true })).widgets.find((w) => w.role === "MultilineTextInput");
  const key = (k, modifiers = {}) => input("ui.key", { key: k, modifiers });
  const closeField = async () => { await input("ui.click", await offPage()); await until("the field to close", async () => !(await openField()), 5000); await sleep(600); };
  /// Clicks the row `name` of the statement and checks that its own text is what opens.
  const openRow = async (name) => {
    const p = await at(ROWS[name].at);
    // A click below the window would land on nothing, or on whatever is there after a scroll.
    const { height } = await js("return { height: window.innerHeight };");
    if (p.y > height - 40) throw new Error(`"${name}" is below the window (${Math.round(p.y)} of ${height}): move it up in maak-proefafschrift.py`);
    await input("ui.click", p); await sleep(700);
    const value = (await openField())?.value;
    check(`a click on "${ROWS[name].text.trim()}" opens that row`, value === ROWS[name].text, JSON.stringify(value));
  };
  const retype = async (text) => { await key("A", { command: true }); await input("ui.type", { text }); await sleep(300); };
  /// Selects `word` in the open field with the keyboard: Home, then along the row.
  const selectWord = async (name, word) => {
    const from = ROWS[name].text.indexOf(word);
    await key("Home"); await sleep(100);
    for (let i = 0; i < from; i++) await key("ArrowRight");
    for (let i = 0; i < word.length; i++) await key("ArrowRight", { shift: true });
    await sleep(300);
  };
  const clickBold = async () => {
    const found = ((await api("ui.inspect", { query: "Bold" })).widgets || []).filter((w) => w.rect && w.role === "Button");
    if (!check("the Bold button is on screen", found.length > 0)) return;
    const r = found[0].rect;
    await input("ui.click", { x: (r[0] + r[2]) / 2, y: (r[1] + r[3]) / 2 }); await sleep(700);
  };

  const clickButton = async (label) => {
    const found = ((await api("ui.inspect", { query: label })).widgets || []).filter((w) => w.rect && w.role === "Button" && w.label === label);
    if (!check(`the ${label} button is on screen`, found.length > 0)) return;
    const r = found[0].rect;
    await input("ui.click", { x: (r[0] + r[2]) / 2, y: (r[1] + r[3]) / 2 }); await sleep(700);
  };
  /// Types `points` in the Font size field of the Format text panel, for the selection.
  const setSize = async (points) => {
    const field = ((await api("ui.inspect", { query: "Font size" })).widgets || []).find((w) => w.rect && w.role === "SpinButton");
    if (!check("the Font size field is on screen", !!field, JSON.stringify(field))) return;
    await input("ui.click", { x: field.rect[0] + 30, y: (field.rect[1] + field.rect[3]) / 2 }); await sleep(400);
    await key("A", { command: true }); await input("ui.type", { text: String(points) }); await key("Enter"); await sleep(700);
    const now = ((await api("ui.inspect", { query: "Font size" })).widgets || []).find((w) => w.role === "SpinButton");
    check(`the Font size field shows ${points}`, parseFloat(String(now?.value).replace(",", ".")) === points, JSON.stringify(now?.value));
  };

  await step("open the statement", async () => {
    const st = await open();
    check("the statement opens", st.documents.length === 1, st.documents[0].name);
    await api("ui.command", { id: "edit.edit_text" });
    await sleep(3000); // let the page's paragraphs be read
  });
  await shot("1-edit");

  // 1. Letters the bitmap font has no glyph for (Z and Q are nowhere on the page).
  await step("retype a row with letters its font lacks", async () => {
    await openRow("street");
    await retype("ZAQ QUIZ 7");
    check("the field shows what is typed", (await openField())?.value === "ZAQ QUIZ 7", JSON.stringify((await openField())?.value));
    await shot("2-typing");
    await closeField();
  });

  // 2. An amount drawn twice: the click takes the one that shows.
  await step("change an amount drawn twice", async () => {
    await openRow("opening");
    await key("End"); await key("Backspace"); await key("Backspace");
    await input("ui.type", { text: "99" }); await sleep(300);
    check("the amount in the field changes", /47,916\.99$/.test((await openField())?.value || ""), JSON.stringify((await openField())?.value));
    await closeField();
  });

  // 3. A small label, a bold heading.
  await step("retype a label and a bold heading", async () => {
    await openRow("contact"); await retype("Reach us quickly:"); await closeField();
    await openRow("detail"); await retype("TRANSACTION OVERVIEW"); await closeField();
  });

  // 3b. The stand-in is in the family the bitmap font's name says.
  await step("retype a serif row and a fixed-pitch row", async () => {
    await openRow("notice"); await retype("Queries? Mail the Bank quickly."); await closeField();
    await openRow("job"); await retype("JOB2 XYZ 0015-32-000"); await closeField();
  });

  // 4. Bold: a whole row, a word in a row, and a word in a row aligned to the right with blanks.
  await step("make a row bold", async () => {
    await openRow("city"); await key("A", { command: true }); await sleep(200);
    await clickBold(); await closeField();
  });
  await step("make one word bold", async () => {
    await openRow("island"); await selectWord("island", "EAST");
    await clickBold(); await shot("3-word-bold"); await closeField();
  });
  await step("make one word bold in a right-aligned row", async () => {
    await openRow("account"); await selectWord("account", "Business");
    await clickBold(); await closeField();
  });
  // 4b. A size and a superscript on one word: in points as they look, though the row's own
  // font is set at 0.24 Tf. Passed on as that font's Tf operand, 6 points were 250 points high.
  await step("make one word smaller", async () => {
    await openRow("name"); await selectWord("name", "TRADING");
    await setSize(6); await shot("3b-word-smaller"); await closeField();
  });
  await step("make one word superscript", async () => {
    await openRow("credit"); await selectWord("credit", "CR");
    await clickButton("Superscript"); await closeField();
  });
  await step("make one word subscript", async () => {
    await openRow("bank"); await selectWord("bank", "Bank");
    await clickButton("Subscript"); await closeField();
  });
  await shot("4-after");

  // 5. The saved PDF holds the edits, drawn so a reader sees them.
  await step("saved PDF", async () => {
    const file = join(OUT, "saved.pdf");
    writeFileSync(file, readFileSync(await download("file.save_as", "Save as")));
    const text = execFileSync(CLI, ["text", file, "--page", "1"], { encoding: "utf8" });
    const count = (t) => text.split(t).length - 1;
    check("the retyped row is saved, once", count("ZAQ QUIZ 7") === 1 && count("KAYA EXAMPLE 49") === 0);
    check("the amount is saved once, the old one gone", count("47,916.99") === 1 && count("47,916.30") === 0, `${count("47,916.99")} new, ${count("47,916.30")} old`);
    check("the amounts left alone are still there once", count("-385,204.17") === 1 && count("362,740.58") === 1);
    check("the label and the heading are saved", count("Reach us quickly:") === 1 && count("TRANSACTION OVERVIEW") === 1 && count("TRANSACTION DETAIL") === 0);
    check("the serif and fixed-pitch rows are saved", count("Queries? Mail the Bank quickly.") === 1 && count("JOB2 XYZ 0015-32-000") === 1);
    const lines = cli([{ tool: "doc_open", args: { path: file } }, { tool: "text_lines", args: { doc: 1, page: 1 } }]).steps[1].result[0].lines;
    const of = (t) => lines.filter((l) => l.text.includes(t));
    const one = (t) => of(t)[0];
    const isBold = (l) => /Bold/.test(l.font);
    const size = (l) => l.size;
    const say = (ls) => JSON.stringify(ls.map((l) => [l.text.trim(), l.font, l.size]));
    // Stand-in text is the 10 points the bitmap font looks (8 for the small face), not its 0.24 Tf.
    check("the retyped row is as large as it was", of("ZAQ").length === 1 && Math.abs(size(one("ZAQ")) - 10) < 0.6, say(of("ZAQ")));
    check("the retyped label is as large as it was", of("Reach").length === 1 && Math.abs(size(one("Reach")) - 8) < 0.6, say(of("Reach")));
    check("the retyped serif row is in a serif face", of("Queries").length === 1 && /^Times/.test(one("Queries").font) && Math.abs(size(one("Queries")) - 8) < 0.6, say(of("Queries")));
    check("the retyped serif row starts where it did", Math.abs((one("Queries")?.rect[0] ?? 0) - ROWS.notice.x[0]) < 1.5, JSON.stringify(one("Queries")?.rect));
    check("the retyped fixed-pitch row is in a fixed-pitch face", of("JOB2").length === 1 && /^Courier/.test(one("JOB2").font) && Math.abs(size(one("JOB2")) - 6) < 0.6, say(of("JOB2")));
    check("the retyped sans rows stay sans", /^Helvetica$/.test(one("ZAQ")?.font) && /^Helvetica$/.test(one("Reach")?.font));
    check("the retyped heading is still bold", of("OVERVIEW").length > 0 && of("OVERVIEW").every(isBold), say(of("OVERVIEW")));
    check("the row made bold is bold", of("SPRINGFIELD").length > 0 && of("SPRINGFIELD").every(isBold) && Math.abs(size(one("SPRINGFIELD")) - 10) < 0.6, say(of("SPRINGFIELD")));
    check("the row above it is not", of("ZAQ").every((l) => !isBold(l)));
    // "EAST" is spelled with letters the statement's own bold font has (it sets TRANSACTION DETAIL),
    // so the bank's bold draws it, at that font's own 0.24 Tf; "Business" isn't, and Helvetica Bold
    // stands in at the 10 points the row looks.
    for (const [word, before, after, own] of [["EAST", "LAKELAND", "AND WEST ISLAND", true], ["Business", "Day to Day", "Account", false]]) {
      const w = of(word).filter(isBold);
      const face = own ? w[0]?.font === "Sonoran Sans Serif Bold" && Math.abs(size(w[0]) - 0.24) < 0.01 : w[0]?.font === "Helvetica-Bold" && Math.abs(size(w[0]) - 10) < 0.6;
      check(`"${word}" alone is bold, in ${own ? "the statement's own bold" : "the stand-in bold"}`, w.length === 1 && w[0].text.trim() === word && face, say(of(word)));
      const [b, a] = [one(before), one(after)];
      const ok = w.length === 1 && b && a && !isBold(b) && !isBold(a)
        // One row, in order, nothing on top of anything: before | word | after.
        && Math.abs(b.rect[3] - a.rect[3]) < 2 && b.rect[2] <= w[0].rect[0] + 1 && w[0].rect[2] <= a.rect[0] + 1;
      check(`the words around "${word}" stay on its row, either side`, !!ok, say([b, ...w, a].filter(Boolean)) + " " + JSON.stringify([b, ...w, a].filter(Boolean).map((l) => l.rect)));
    }
    // The row's font draws 10.33 points at 0.24 Tf: 6 points is 0.24 × 6 / 10.33.
    const scale = 0.24 / 10.33;
    const small = of("TRADING");
    check('"TRADING" alone is 6 points, in the row\'s own font', small.length === 1 && small[0].text.trim() === "TRADING" && small[0].font === "Sonoran Sans Serif" && Math.abs(size(small[0]) / scale - 6) < 0.2, say(small));
    check("the words around it keep their size", [one("CONTOSO"), one("BV")].every((l) => l && Math.abs(size(l) - 0.24) < 0.001), say([one("CONTOSO"), one("BV")].filter(Boolean)));
    // Boxes are [left, top, right, bottom] from the top of the page: raised is a smaller bottom.
    const [amount, raised] = [one("18,926.35"), one("CR")];
    const shownSize = raised ? size(raised) / scale : 0;
    check('"CR" is superscript: smaller, in the row\'s own font', !!raised && raised.text.trim() === "CR" && raised.font === "Sonoran Sans Serif" && shownSize > 4 && shownSize < 8.5, say([raised].filter(Boolean)) + ` ≈ ${shownSize.toFixed(1)} pt`);
    check('"CR" is raised above its row, by a few points', !!raised && !!amount && amount.rect[3] - raised.rect[3] > 1.5 && amount.rect[3] - raised.rect[3] < 7 && raised.rect[0] >= amount.rect[2] - 1, JSON.stringify([amount?.rect, raised?.rect]));
    const [northwind, lowered] = [one("Northwind"), of("Bank").find((l) => l.text.trim() === "Bank")];
    const subSize = lowered ? size(lowered) / scale : 0;
    check('"Bank" is subscript: smaller, in the row\'s own font', !!lowered && lowered.font === "Sonoran Sans Serif" && subSize > 4 && subSize < 8.5, say(of("Bank")) + ` ≈ ${subSize.toFixed(1)} pt`);
    check('"Bank" is lowered below its row, by a few points', !!lowered && !!northwind && lowered.rect[3] - northwind.rect[3] > 0.5 && lowered.rect[3] - northwind.rect[3] < 6, JSON.stringify([northwind?.rect, lowered?.rect]));
    check("the words around it keep their size and row", [northwind, one("N.V.")].every((l) => l && Math.abs(size(l) - 0.24) < 0.001) && Math.abs((one("N.V.")?.rect[3] ?? 0) - (northwind?.rect[3] ?? 1)) < 0.5, say([northwind, one("N.V.")].filter(Boolean)));
    execFileSync(CLI, ["render", file, "--page", "1", "--dpi", "110", "--out", join(OUT, "saved.png")]);
  });

  finish();
}

main().catch((e) => { console.error(e); process.exit(2); });
