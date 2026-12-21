#!/usr/bin/env node
// CaribiPDF portal e2e: the sign-in page on "/" (portal/) with the real web build at "/app", in headless
// Chrome, against a stand-in for Supabase: every request to the Caribious project is answered here
// (DevTools Fetch interception), so no real account, password or file is used.
//
//   node portal.mjs          (needs dist/web from `trunk build --release` and target/release/pdfcraft-cli)
//
// Walks: sign in with the password (no 2FA, Caribious §524) → My files → open a PDF in the editor →
// Save writes it back (upsert) → Save As asks a name → a new file → Delete → sign out. Also: an
// passkey is added, used to sign in and deleted (Chrome's virtual authenticator), an account
// without 2FA gets in, and an account without access is turned away. Exit 1 on any ✗.
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { createServer } from "node:http";
import { mkdtempSync, readFileSync, existsSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname, extname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = resolve(HERE, "../../../..");
const WEB = join(REPO, "dist/web");
const PORTAL = resolve(HERE, "../portal");
const FIXTURE = join(HERE, "proefscan.pdf");
const CHROME = process.env.CHROME || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const OUT = mkdtempSync(join(tmpdir(), "caripdf-portal-"));
const PROJECT = "https://hdgvutpzdykvxefqvwxj.supabase.co";
const UID = "11111111-2222-4333-8444-555555555555";

let failed = 0;
function check(name, ok, detail = "") {
  console.log(`${ok ? "✓" : "✗"} ${name}${detail ? ` — ${detail}` : ""}`);
  if (!ok) failed++;
  return ok;
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---- the site: "/" the portal, "/portal/*" its files, "/app" the editor, the rest the build ----
function serve() {
  const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".onnx": "application/octet-stream" };
  return new Promise((ok) => {
    const s = createServer((req, res) => {
      const p = decodeURIComponent(new URL(req.url, "http://x").pathname);
      let f;
      if (p === "/") f = join(PORTAL, "index.html");
      else if (p.startsWith("/portal/")) f = join(PORTAL, p.slice("/portal/".length));
      else if (p === "/app") f = join(WEB, "index.html");
      else f = join(WEB, p);
      if (p.startsWith("/models/") && !existsSync(f)) f = join(REPO, "assets", p);
      if (!existsSync(f) || statSync(f).isDirectory()) return res.writeHead(404).end();
      res.writeHead(200, { "Content-Type": types[extname(f)] || "application/octet-stream", "Cache-Control": "no-cache" });
      res.end(readFileSync(f));
    }).listen(0, "127.0.0.1", () => ok({ url: `http://localhost:${s.address().port}`, close: () => s.close() }));
  });
}

// ---- the stand-in for Supabase ----
const b64 = (o) => Buffer.from(JSON.stringify(o)).toString("base64url");
const jwt = (aal) => `${b64({ alg: "HS256", typ: "JWT" })}.${b64({ sub: UID, aal, role: "authenticated", exp: Math.floor(Date.now() / 1000) + 3600, session_id: "s1" })}.c2ln`;
const fake = {
  factors: [{ id: "f1", factor_type: "totp", status: "verified", friendly_name: "app" }],
  allowed: true,
  store: new Map([["Proef.pdf", readFileSync(FIXTURE)]]),
  uploads: [], // { path, upsert, bytes }
  aal: "aal1",
  passkeys: [], // { id, friendly_name, created_at, credential }
  challenge: "",
  uploadDelay: 0,
};
const user = () => ({ id: UID, aud: "authenticated", role: "authenticated", email: "test@example.com", factors: fake.factors, app_metadata: {}, user_metadata: {} });
const session = (aal) => ({ access_token: jwt(aal), token_type: "bearer", expires_in: 3600, expires_at: Math.floor(Date.now() / 1000) + 3600, refresh_token: "r1", user: user() });

function answer(method, url, headers, body) {
  const u = new URL(url);
  const p = u.pathname;
  const json = (status, value) => ({ status, type: "application/json", body: Buffer.from(JSON.stringify(value)) });
  if (method === "OPTIONS") return { status: 204, type: "text/plain", body: Buffer.alloc(0) };
  if (p === "/auth/v1/token" && u.searchParams.get("grant_type") === "password") {
    const b = JSON.parse(body.toString() || "{}");
    if (b.password !== "right") return json(400, { error: "invalid_grant", error_description: "Invalid login credentials" });
    fake.aal = "aal1";
    return json(200, session("aal1"));
  }
  if (p === "/auth/v1/user") return json(200, user());
  // Passkeys: the options as Supabase Auth gives them; a credential counts only for the challenge handed out.
  if (p.startsWith("/auth/v1/passkeys")) {
    const b = JSON.parse(body.toString() || "{}");
    const challenged = () => JSON.parse(Buffer.from(b.credential.response.clientDataJSON, "base64url").toString()).challenge === fake.challenge;
    if (p.endsWith("/options")) fake.challenge = randomBytes(32).toString("base64url");
    const common = { challenge: fake.challenge, timeout: 60000 };
    const expires_at = Math.floor(Date.now() / 1000) + 300;
    if (p === "/auth/v1/passkeys/registration/options")
      return json(200, { challenge_id: "c1", expires_at, options: { ...common, rp: { id: "localhost", name: "Caribious" }, user: { id: Buffer.from(UID).toString("base64url"), name: "test@example.com", displayName: "test@example.com" }, pubKeyCredParams: [{ type: "public-key", alg: -7 }], authenticatorSelection: { residentKey: "required", userVerification: "preferred" }, excludeCredentials: fake.passkeys.map((k) => ({ type: "public-key", id: k.credential })) } });
    if (p === "/auth/v1/passkeys/registration/verify") {
      if (!challenged()) return json(400, { error_description: "bad challenge" });
      const key = { id: UID, friendly_name: "Test key", created_at: new Date().toISOString(), credential: b.credential.id };
      fake.passkeys.push(key);
      return json(200, key);
    }
    if (p === "/auth/v1/passkeys/authentication/options") return json(200, { challenge_id: "c2", expires_at, options: { ...common, rpId: "localhost", userVerification: "preferred", allowCredentials: [] } });
    if (p === "/auth/v1/passkeys/authentication/verify") {
      if (!challenged() || !fake.passkeys.some((k) => k.credential === b.credential.id)) return json(400, { error_description: "Passkey not recognised" });
      return json(200, session("aal1"));
    }
    if (method === "GET") return json(200, fake.passkeys);
    if (method === "DELETE") { fake.passkeys = fake.passkeys.filter((k) => k.id !== p.split("/").pop()); return json(200, {}); }
  }
  if (p === "/auth/v1/logout") return { status: 204, type: "text/plain", body: Buffer.alloc(0) };
  if (p === "/auth/v1/factors/f1/challenge") return json(200, { id: "c1", type: "totp", expires_at: Math.floor(Date.now() / 1000) + 300 });
  if (p === "/auth/v1/factors/f1/verify") {
    const b = JSON.parse(body.toString() || "{}");
    if (b.code !== "123456") return json(400, { error_description: "Invalid TOTP code entered" });
    fake.aal = "aal2";
    return json(200, session("aal2"));
  }
  if (p === "/rest/v1/rpc/caripdf_user") return json(200, fake.allowed); // §524: no aal2 needed
  if (p === `/storage/v1/object/list/caripdf-files`) {
    const b = JSON.parse(body.toString() || "{}");
    if (b.prefix !== UID) return json(200, []);
    const now = new Date().toISOString();
    return json(200, [...fake.store].map(([name, bytes], i) => ({ name, id: `o${i}`, updated_at: now, created_at: now, metadata: { size: bytes.length, mimetype: "application/pdf" } })));
  }
  const object = p.match(/^\/storage\/v1\/object\/(?:authenticated\/)?caripdf-files\/(.+)$/);
  if (object) {
    const [owner, ...rest] = decodeURIComponent(object[1]).split("/");
    const name = rest.join("/");
    if (owner !== UID) return json(403, { error: "Unauthorized" });
    if (method === "GET") {
      if (!fake.store.has(name)) return json(404, { error: "not_found" });
      return { status: 200, type: "application/pdf", body: fake.store.get(name) };
    }
    if (method === "POST" || method === "PUT") {
      const upsert = String(headers["x-upsert"] || headers["X-Upsert"] || "false") === "true";
      if (fake.store.has(name) && !upsert) return json(400, { statusCode: "409", error: "Duplicate", message: "The resource already exists" });
      // The upload is multipart (FormData) or the bare body: keep the PDF bytes in it.
      const at = body.indexOf("%PDF");
      const end = body.lastIndexOf("%%EOF");
      const bytes = at >= 0 ? body.subarray(at, end > at ? end + 5 : body.length) : body;
      fake.store.set(name, Buffer.from(bytes));
      fake.uploads.push({ path: `${owner}/${name}`, upsert, size: bytes.length });
      return json(200, { Key: `caripdf-files/${owner}/${name}`, Id: "x" });
    }
    if (method === "DELETE") {
      fake.store.delete(name);
      return json(200, [{ name }]);
    }
  }
  if (p === "/storage/v1/object/caripdf-files" && method === "DELETE") {
    const b = JSON.parse(body.toString() || "{}");
    for (const key of b.prefixes || []) if (key.startsWith(UID + "/")) fake.store.delete(key.slice(UID.length + 1));
    return json(200, (b.prefixes || []).map((name) => ({ name })));
  }
  return json(404, { error: `no stand-in for ${method} ${p}` });
}

// ---- Chrome over the DevTools protocol (as run.mjs) ----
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
  return { send, on: (f) => listeners.push(f), close: () => { try { ws.close(); } catch {} proc.kill(); } };
}

async function main() {
  if (!existsSync(join(WEB, "index.html"))) throw new Error("no dist/web: run trunk build --release in apps/pdfcraft-web");
  const server = await serve();
  console.log(`CaribiPDF portal e2e against ${server.url} (Supabase stand-in)\n(output: ${OUT})\n`);
  const c = await chrome();
  const { targetId } = await c.send("Target.createTarget", { url: "about:blank" });
  const { sessionId } = await c.send("Target.attachToTarget", { targetId, flatten: true });
  const s = (m, p) => c.send(m, p, sessionId);
  const errors = [];
  let dialogs = []; // answers for confirm/prompt, in order
  c.on(async (msg) => {
    if (msg.sessionId !== sessionId) return;
    if (msg.method === "Runtime.exceptionThrown") errors.push(msg.params.exceptionDetails.exception?.description || msg.params.exceptionDetails.text);
    if (msg.method === "Fetch.requestPaused") {
      const r = msg.params.request;
      let body = Buffer.alloc(0);
      if (r.hasPostData) {
        try { body = Buffer.from((await s("Fetch.getRequestPostData", { requestId: msg.params.requestId })).postData, "base64"); } catch {
          body = Buffer.from(r.postData || "");
        }
      }
      const a = answer(r.method, r.url, r.headers, body);
      // Uploads take a moment, as over a real connection: the page must say it is busy meanwhile.
      if ((r.method === "POST" || r.method === "PUT") && /\/storage\/v1\/object\/caripdf-files\//.test(r.url)) await sleep(fake.uploadDelay || 0);
      await s("Fetch.fulfillRequest", {
        requestId: msg.params.requestId,
        responseCode: a.status,
        responseHeaders: [
          { name: "Content-Type", value: a.type },
          { name: "Access-Control-Allow-Origin", value: server.url },
          { name: "Access-Control-Allow-Headers", value: "*" },
          { name: "Access-Control-Allow-Methods", value: "GET, POST, PUT, PATCH, DELETE, OPTIONS" },
          { name: "Access-Control-Allow-Credentials", value: "true" },
        ],
        body: a.body.toString("base64"),
      }).catch(() => {});
    }
    if (msg.method === "Page.javascriptDialogOpening") {
      const next = dialogs.shift();
      await s("Page.handleJavaScriptDialog", { accept: next !== false && next !== null, promptText: typeof next === "string" ? next : undefined });
    }
  });
  await s("Runtime.enable"); await s("Page.enable");
  await s("Fetch.enable", { patterns: [{ urlPattern: `${PROJECT}/*`, requestStage: "Request" }] });
  await s("Page.bringToFront");
  await s("Emulation.setFocusEmulationEnabled", { enabled: true });

  const js = async (expr) => {
    const r = await s("Runtime.evaluate", { expression: `(async () => { ${expr} })()`, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    return r.result.value;
  };
  const until = async (what, test, ms = 30000) => {
    const end = Date.now() + ms;
    while (Date.now() < end) { const v = await test().catch(() => null); if (v) return v; await sleep(200); }
    throw new Error(`timed out waiting for ${what}`);
  };
  const visible = (id) => js(`return !document.getElementById(${JSON.stringify(id)}).hidden;`);
  const text = (id) => js(`return document.getElementById(${JSON.stringify(id)}).textContent;`);
  const step = async (name, f) => { try { await f(); } catch (e) { check(name, false, e.message.split("\n")[0]); } };
  const app = (method, params = {}) => js(`return await document.getElementById("app").contentWindow.pdfcraft.request(${JSON.stringify(method)}, ${JSON.stringify(params)});`);
  const signIn = async (password) => {
    await js(`document.getElementById("email").value = "test@example.com"; document.getElementById("password").value = ${JSON.stringify(password)};
      document.querySelector("#signin-form button").click();`);
  };
  const shot = async (name) => {
    const { data } = await s("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(OUT, `${name}.png`), Buffer.from(data, "base64"));
  };
  const open = async () => {
    await s("Page.navigate", { url: `${server.url}/#control` });
    await until("the sign-in form", () => visible("signin"));
  };

  // 1. A wrong password stays on the sign-in form with the reason.
  await open();
  await shot("1-sign-in");
  await step("a wrong password is refused", async () => {
    await signIn("wrong");
    const err = await until("an error", async () => (await visible("signin-error")) && text("signin-error"));
    check("a wrong password is refused", /Invalid login/.test(err), err);
  });

  // 2. The right password opens My files straight away: no 2FA code is asked (§524).
  await step("password only", async () => {
    await signIn("right");
    await until("My files", () => visible("files"));
    check("the password alone opens My files", true);
    check("no 2FA form on the page", !(await js(`return !!document.getElementById("mfa") || !!document.getElementById("code");`)));
  });

  // 3. My files lists the own folder.
  await step("list", async () => {
    const names = await until("the list", () => js(`const r = [...document.querySelectorAll("#list tbody td.name button")].map((b) => b.textContent); return r.length ? r : null;`));
    check("My files lists the own file", names.join() === "Proef.pdf", names.join());
    await shot("2-my-files");
  });

  // 3b. Upload PDF: a real click opens the file chooser, and the chosen PDF lands in the own folder.
  await step("upload", async () => {
    await s("Page.setInterceptFileChooserDialog", { enabled: true });
    let chooser = null;
    c.on((msg) => { if (msg.sessionId === sessionId && msg.method === "Page.fileChooserOpened") chooser = msg.params; });
    const box = await js(`const r = document.querySelector("label.button").getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 };`);
    for (const type of ["mousePressed", "mouseReleased"]) await s("Input.dispatchMouseEvent", { type, x: box.x, y: box.y, button: "left", clickCount: 1 });
    await until("the file chooser", async () => chooser, 5000).catch(() => null);
    check("Upload PDF opens the file chooser", !!chooser);
    const before = fake.uploads.length;
    const { root } = await s("DOM.getDocument", {});
    const { nodeId } = await s("DOM.querySelector", { nodeId: root.nodeId, selector: "#upload" });
    await s("DOM.setFileInputFiles", { nodeId, files: [FIXTURE] });
    const up = await until("an upload", async () => fake.uploads.length > before && fake.uploads.at(-1), 10000).catch(() => null);
    check("the chosen PDF is uploaded to the own folder", !!up && up.path === `${UID}/proefscan.pdf`, JSON.stringify(up) + " " + (await text("files-error")));
    await until("two files", () => js(`return document.querySelectorAll("#list tbody tr").length === 2;`), 10000);
    fake.store.delete("proefscan.pdf");
    await js(`document.querySelector("#list tbody tr") && 0`);
    await s("Page.setInterceptFileChooserDialog", { enabled: false });
  });

  // 3c. A PDF dropped on My files is uploaded, with "Uploading …" shown while it goes; a dropped
  // file that is no PDF is refused with the reason.
  await step("drop", async () => {
    const pdf = readFileSync(FIXTURE).toString("base64");
    const drop = (name, type, b64) => js(`
      const bytes = Uint8Array.from(atob(${JSON.stringify(b64)}), (c) => c.charCodeAt(0));
      const dt = new DataTransfer();
      dt.items.add(new File([bytes], ${JSON.stringify(name)}, { type: ${JSON.stringify(type)} }));
      document.getElementById("files").dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: dt }));`);
    fake.uploadDelay = 1500;
    const before = fake.uploads.length;
    await drop("Dropped.pdf", "application/pdf", pdf);
    const shown = await until("the busy line", async () => (await visible("busy")) && text("busy-text"), 3000).catch(() => null);
    check("an upload shows it is busy", shown === "Uploading Dropped.pdf…", String(shown));
    const up = await until("an upload", async () => fake.uploads.length > before && fake.uploads.at(-1), 10000).catch(() => null);
    check("a dropped PDF is uploaded", !!up && up.path === `${UID}/Dropped.pdf`, JSON.stringify(up));
    await until("the busy line gone", async () => !(await visible("busy")), 5000);
    fake.uploadDelay = 0;
    await drop("photo.jpg", "image/jpeg", Buffer.from("not a pdf").toString("base64"));
    const err = await until("an error", async () => (await visible("files-error")) && text("files-error"), 3000).catch(() => "");
    check("a dropped file that is no PDF is refused", /not a PDF/.test(err), err);
    fake.store.delete("Dropped.pdf");
    await js(`document.getElementById("files-error").hidden = true;`);
  });

  // 4. Opening a file shows it in the editor.
  await step("open", async () => {
    await js(`document.querySelector("#list tbody td.name button").click();`);
    await until("the editor", () => visible("editor"));
    await until("the editor's control layer", () => js(`return typeof document.getElementById("app").contentWindow?.pdfcraft?.request === "function";`), 90000);
    const st = await until("the document", async () => { const st = await app("ui.state"); return st && (st.documents || st.tabs || []).length ? st : null; }, 60000);
    const titles = JSON.stringify(st.documents || st.tabs).match(/Proef\.pdf/);
    check("the file opens in the editor", !!titles, JSON.stringify(st.documents || st.tabs).slice(0, 160));
    check("the editor bar names it", (await text("doc-name")) === "Proef.pdf");
    await sleep(1500);
    await shot("3-editor");
  });

  // 5. Save writes it back over the same file (upsert); Save As asks a name and writes a new one.
  await step("save", async () => {
    const before = fake.uploads.length;
    await app("ui.command", { id: "file.save" });
    const up = await until("an upload", async () => fake.uploads.length > before && fake.uploads.at(-1));
    check("Save writes the file back in place", up.path === `${UID}/Proef.pdf` && up.upsert, JSON.stringify(up));
    check("what Save wrote is a PDF", fake.store.get("Proef.pdf").subarray(0, 5).toString() === "%PDF-");
    await until("Saved", async () => (await text("save-status")) === "Saved");
    dialogs = ["Copy of proef"];
    const n = fake.uploads.length;
    await app("ui.command", { id: "file.save_as" });
    const up2 = await until("an upload", async () => fake.uploads.length > n && fake.uploads.at(-1));
    check("Save As writes under the name asked", up2.path === `${UID}/Copy of proef.pdf` && !up2.upsert, JSON.stringify(up2));
    check("the editor bar follows the new name", (await text("doc-name")) === "Copy of proef.pdf");
    // After Save As, Save writes to the copy, not over the file it was opened from.
    const before3 = fake.store.get("Proef.pdf");
    const m = fake.uploads.length;
    await app("ui.command", { id: "file.save" });
    const up3 = await until("an upload", async () => fake.uploads.length > m && fake.uploads.at(-1));
    check("Save after Save As writes to the copy", up3.path === `${UID}/Copy of proef.pdf` && up3.upsert && fake.store.get("Proef.pdf") === before3, JSON.stringify(up3));
  });

  // 6. Back to My files: both files listed.
  await step("back", async () => {
    await js(`document.getElementById("back").click();`);
    await until("My files", () => visible("files"));
    const names = await until("the list", () => js(`const r = [...document.querySelectorAll("#list tbody td.name button")].map((b) => b.textContent).sort(); return r.length === 2 ? r : null;`));
    check("both files are listed", names.join() === "Copy of proef.pdf,Proef.pdf", names.join());
  });

  // 7. Delete asks first and removes the file.
  await step("delete", async () => {
    dialogs = [true];
    await js(`const row = [...document.querySelectorAll("#list tbody tr")].find((tr) => tr.textContent.includes("Copy of proef")); row.querySelector("button.danger").click();`);
    await until("one file", () => js(`return document.querySelectorAll("#list tbody tr").length === 1;`));
    check("Delete removes the file", !fake.store.has("Copy of proef.pdf"));
  });

  // 8. Sign out returns to the sign-in form.
  await step("sign out", async () => {
    await js(`document.getElementById("signout").click();`);
    await until("the sign-in form", () => visible("signin"));
    check("Sign out returns to the sign-in form", true);
  });

  // 9. An account without 2FA gets in; one without access is turned away.
  await step("no 2FA", async () => {
    fake.factors = [];
    await signIn("right");
    await until("My files", () => visible("files"));
    check("an account without 2FA gets in", true);
    fake.factors = [{ id: "f1", factor_type: "totp", status: "verified", friendly_name: "app" }];
    await js(`document.getElementById("signout").click();`);
    await until("the sign-in form", () => visible("signin"));
  });
  // 10. Passkeys: add one while signed in, sign in with it, delete it, and then it no longer works.
  await step("passkeys", async () => {
    await s("WebAuthn.enable");
    await s("WebAuthn.addVirtualAuthenticator", { options: { protocol: "ctap2", transport: "internal", hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true } });
    const click = (id) => js(`document.getElementById(${JSON.stringify(id)}).click();`);
    check("the sign-in page offers a passkey", await visible("passkey-signin"));
    await signIn("right");
    await until("My files", () => visible("files"));
    await click("passkeys-open");
    await until("no passkeys yet", () => visible("passkeys-empty"));
    await click("passkey-add");
    await until("the new passkey", () => js(`return document.querySelectorAll("#passkey-list tbody tr").length === 1;`), 10000)
      .catch(async (e) => { throw new Error(`${e.message}: ${await text("passkeys-error")}`); });
    check("a passkey can be added", fake.passkeys.length === 1);
    await shot("4-passkeys");
    await click("signout");
    await until("the sign-in form", () => visible("signin"));
    await shot("5-sign-in-passkey");
    await click("passkey-signin");
    await until("My files", () => visible("files"), 10000).catch(async (e) => { throw new Error(`${e.message}: ${await text("signin-error")}`); });
    check("the passkey opens My files without a password", true);
    await click("passkeys-open");
    await until("the passkey", () => js(`return document.querySelectorAll("#passkey-list tbody tr").length === 1;`));
    dialogs = [true];
    await js(`document.querySelector("#passkey-list button.danger").click();`);
    await until("no passkeys", () => visible("passkeys-empty"));
    check("a passkey can be deleted", fake.passkeys.length === 0);
    await click("signout");
    await until("the sign-in form", () => visible("signin"));
    await click("passkey-signin");
    const err = await until("an error", async () => (await visible("signin-error")) && text("signin-error"));
    check("a deleted passkey is refused", /not recognised/.test(err), err);
  });
  await step("no access", async () => {
    fake.allowed = false;
    await signIn("right");
    const err = await until("an error", async () => (await visible("signin")) && (await visible("signin-error")) && text("signin-error"));
    check("an account without access is turned away", /no access/.test(err), err);
  });

  check("no errors on the page", errors.length === 0, errors.slice(0, 3).join(" | "));
  c.close();
  server.close();
  console.log(`\n${failed ? "FAILED" : "OK"}: ${failed} failed`);
  process.exit(failed ? 1 : 0);
}

main().catch((e) => { console.error(e); process.exit(1); });
