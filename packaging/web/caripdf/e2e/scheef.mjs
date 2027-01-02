#!/usr/bin/env node
// A scan whose invisible text lies a line below the words it reads (proefscheef.pdf, written by
// maak-proefscheef.py), as some scanning apps leave it: Edit reads the page anew, and a click on a word
// opens that word.   node scheef.mjs [https://pdf.caribious.com]
import { join } from "node:path";
import { HERE, APP, check, sleep, start } from "./harness.mjs";

const PAGE = { w: 420, h: 300 };
const WORDS = [["Lantern", [60, 225]], ["Painted", [60, 165]], ["Coffee", [60, 45]]];

async function main() {
  const { s, api, input, state, until, step, ready, open, finish, base } = await start(join(HERE, "proefscheef.pdf"));
  const at = async ([x, y]) => {
    const r = (await state()).active.pages_on_screen[0].rect;
    return { x: r[0] + (x / PAGE.w) * (r[2] - r[0]), y: r[1] + (1 - y / PAGE.h) * (r[3] - r[1]) };
  };
  const field = async () => (await api("ui.inspect", { focused: true })).widgets.find((w) => w.role === "MultilineTextInput")?.value;
  await step("open", async () => {
    await s("Page.navigate", { url: `${base}${APP}?control` });
    await ready();
    check("the scan opens", (await open()).documents[0].name === "proefscheef.pdf");
  });
  await step("read anew", async () => {
    await api("ui.command", { id: "edit.edit_text" });
    const st = await until("recognition", async () => { const st = await state(); return /Recognized \d+ words/.test(st.notice || "") && st; }, 90000);
    check("text beside its words is read anew", true, st.notice);
    await sleep(2000);
  });
  await step("click words", async () => {
    for (const [word, place] of WORDS) {
      await input("ui.click", await at(place));
      const value = await until(word, async () => { const v = await field(); return v?.startsWith(word) && v; }, 6000).catch(field);
      check(`a click on ${word} opens it`, !!value?.startsWith(word), String(value));
      await input("ui.key", { key: "Escape" }); await sleep(500);
    }
  });
  await finish();
}

main().catch((e) => { console.error(e); process.exit(2); });
