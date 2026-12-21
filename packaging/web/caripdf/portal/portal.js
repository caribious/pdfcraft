// CaribiPDF portal (pdf.caribious.com): sign in with the Caribious account (password or passkey, no 2FA: §524), keep your own
// PDFs in the private bucket `caripdf-files` (Caribious §523: only the owner, under `<user id>/`), and
// edit them in the PdfCraft editor at /app, hosted through its postMessage bridge (`?host=parent`):
//   to the editor:   { type: "pdfcraft:open", name, bytes }
//   from the editor: pdfcraft:ready, pdfcraft:save { name, bytes, saveAs }, pdfcraft:dirty { dirty }, pdfcraft:failed
// The bucket's rules do the guarding; this page only shows what they allow.
"use strict";
(() => {
  // The Caribious project and its publishable key (the same as caribious-core.js; never a service key).
  const SUPABASE_URL = "https://hdgvutpzdykvxefqvwxj.supabase.co";
  const SUPABASE_KEY = "sb_publishable_GzgE3jdIKXRaWONa_myluQ_BK4uZ0mO";
  const BUCKET = "caripdf-files";
  const MAX_BYTES = 50 * 1024 * 1024; // the bucket's file_size_limit
  const IDLE_MS = 60 * 60 * 1000; // signed out after an hour without activity, as the Caribious portal
  // "#control" on this page also opens the editor's control layer (window.pdfcraft), for tests.
  const APP_URL = "/app?host=parent" + (location.hash === "#control" ? "&control" : "");

  const $ = (id) => document.getElementById(id);
  const sb = window.supabase.createClient(SUPABASE_URL, SUPABASE_KEY, {
    auth: { storageKey: "caripdfSession", persistSession: true, autoRefreshToken: true },
  });

  let user = null; // the signed-in user
  let current = null; // the file last opened or saved in the editor: { name } (null: a new document)
  // The editor can hold several documents: each one it saves names itself, and this maps that name to
  // the file in My files it belongs to (set when it was opened from there or saved there).
  const targets = new Map();
  let dirty = false;
  let appReady = false;
  let pendingOpen = null; // { name, bytes } waiting for pdfcraft:ready

  // Passkeys (WebAuthn): only offered where the browser can do them.
  const passkeysWork = !!(window.isSecureContext && window.PublicKeyCredential && sb.auth.signInWithPasskey);

  // ---- views ----
  function show(view) {
    for (const id of ["signin", "files", "passkeys", "editor"]) $(id).hidden = id !== view;
    document.body.classList.toggle("editing", view === "editor");
    const signedIn = view !== "signin";
    $("who").hidden = $("signout").hidden = !signedIn;
    $("passkeys-open").hidden = view !== "files" || !passkeysWork;
  }
  function error(id, text) {
    $(id).textContent = text || "";
    $(id).hidden = !text;
  }
  let toastTimer = 0;
  function toast(text) {
    $("toast").textContent = text;
    $("toast").hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => ($("toast").hidden = true), 4000);
  }
  const message = (e) => (e && (e.message || e.error_description || e.error)) || String(e);

  // ---- signing in ----
  async function start() {
    const { data } = await sb.auth.getSession();
    if (!data.session) return show("signin");
    await afterPassword();
  }

  $("signin-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    error("signin-error", "");
    const button = ev.submitter;
    if (button) button.disabled = true;
    try {
      const { error: e } = await sb.auth.signInWithPassword({ email: $("email").value.trim(), password: $("password").value });
      if (e) throw e;
      $("password").value = "";
      await afterPassword();
    } catch (e) {
      error("signin-error", message(e));
    } finally {
      if (button) button.disabled = false;
    }
  });

  // Signing in with a passkey gives the same kind of session as the password; the browser lets the
  // user pick the passkey, so no email is asked.
  $("passkey-signin").hidden = !passkeysWork;
  $("passkey-signin").addEventListener("click", async () => {
    error("signin-error", "");
    $("passkey-signin").disabled = true;
    try {
      const { error: e } = await sb.auth.signInWithPasskey();
      if (e) throw e;
      $("password").value = "";
      await afterPassword();
    } catch (e) {
      error("signin-error", passkeyMessage(e, "No passkey was used. Try again, or sign in with your password."));
    } finally {
      $("passkey-signin").disabled = false;
    }
  });

  // The browser reports a cancelled prompt and a missing passkey the same way (NotAllowedError).
  function passkeyMessage(e, cancelled) {
    const names = [e && e.name, e && e.cause && e.cause.name, e && e.originalError && e.originalError.name];
    if (names.includes("NotAllowedError") || names.includes("AbortError") || /not allowed|timed out/i.test(message(e))) return cancelled;
    if (names.includes("InvalidStateError")) return "This device already has a passkey for your account.";
    return message(e);
  }

  // Signed in with the password: Caribious §524 lets CaribiPDF in without 2FA (Johan, 20-12-2026),
  // so the session from the password grant is enough. The bucket's rules still decide what it may touch.
  async function afterPassword() {
    await enter();
  }

  // Signed in: may this account use CaribiPDF at all (Caribious admin, reseller or active staff)?
  async function enter() {
    const { data: u } = await sb.auth.getUser();
    user = u && u.user;
    if (!user) return signOut("Your session has ended. Please sign in again.");
    const { data: allowed, error: e } = await sb.rpc("caripdf_user");
    if (e) return signOut(message(e));
    if (allowed !== true) return signOut("This account has no access to CaribiPDF.");
    $("who").textContent = user.email || "";
    show("files");
    idle.reset();
    await listFiles();
  }

  async function signOut(why) {
    user = null;
    current = null;
    targets.clear();
    dirty = false;
    closeEditor();
    await sb.auth.signOut().catch(() => {});
    show("signin");
    error("signin-error", why || "");
  }
  $("signout").addEventListener("click", async () => {
    if (dirty && !confirm("You have unsaved changes. Sign out anyway?")) return;
    signOut("");
  });

  // ---- managing passkeys ----
  $("passkeys-open").addEventListener("click", async () => {
    show("passkeys");
    await listPasskeys();
  });
  $("passkeys-back").addEventListener("click", () => show("files"));

  async function listPasskeys() {
    error("passkeys-error", "");
    const { data, error: e } = await sb.auth.passkey.list();
    if (e) return error("passkeys-error", "Couldn't load your passkeys: " + message(e));
    const keys = data || [];
    const body = $("passkey-list").querySelector("tbody");
    body.textContent = "";
    for (const key of keys) {
      const tr = document.createElement("tr");
      const label = key.friendly_name || "Passkey";
      for (const text of [label, when(key.created_at), when(key.last_used_at) || "Never"]) {
        const td = document.createElement("td");
        td.textContent = text;
        tr.append(td);
      }
      const actions = document.createElement("td");
      actions.className = "actions";
      const del = document.createElement("button");
      del.textContent = "Delete";
      del.className = "danger";
      del.addEventListener("click", () => removePasskey(key.id, label));
      actions.append(del);
      tr.append(actions);
      body.append(tr);
    }
    $("passkey-list").hidden = keys.length === 0;
    $("passkeys-empty").hidden = keys.length !== 0;
  }

  $("passkey-add").addEventListener("click", async () => {
    error("passkeys-error", "");
    $("passkey-add").disabled = true;
    try {
      const { error: e } = await sb.auth.registerPasskey();
      if (e) throw e;
      await listPasskeys();
      toast("Passkey added");
    } catch (e) {
      error("passkeys-error", passkeyMessage(e, "No passkey was added."));
    } finally {
      $("passkey-add").disabled = false;
    }
  });

  async function removePasskey(id, label) {
    if (!confirm(`Delete ${label}? You can no longer sign in with it.`)) return;
    const { error: e } = await sb.auth.passkey.delete({ passkeyId: id });
    if (e) return error("passkeys-error", "Couldn't delete the passkey: " + message(e));
    await listPasskeys();
    toast("Passkey deleted");
  }

  // ---- inactivity ----
  const idle = {
    timer: 0,
    reset() {
      clearTimeout(this.timer);
      if (user) this.timer = setTimeout(() => signOut("You were signed out after an hour without activity."), IDLE_MS);
    },
  };
  for (const ev of ["pointerdown", "keydown", "wheel"]) window.addEventListener(ev, () => idle.reset(), { passive: true });

  // ---- files ----
  const folder = () => user.id;
  const pathOf = (name) => `${folder()}/${name}`;
  // A safe storage name: letters, digits, spaces and ._-() only, ending in .pdf.
  function cleanName(name) {
    let n = String(name || "").split(/[\\/]/).pop().normalize("NFKD").replace(/[̀-ͯ]/g, "");
    n = n.replace(/[^A-Za-z0-9 ._()-]+/g, "_").replace(/\s+/g, " ").trim().replace(/^\.+/, "");
    if (!/\.pdf$/i.test(n)) n = (n || "document") + ".pdf";
    if (n.length > 120) n = n.slice(0, 116) + ".pdf";
    return n;
  }
  const size = (b) => (b >= 1048576 ? (b / 1048576).toFixed(1) + " MB" : Math.max(1, Math.round(b / 1024)) + " KB");
  const when = (iso) => (iso ? new Date(iso).toLocaleString("en-GB", { dateStyle: "medium", timeStyle: "short" }) : "");

  let files = [];
  async function listFiles() {
    error("files-error", "");
    const { data, error: e } = await sb.storage.from(BUCKET).list(folder(), { limit: 1000, sortBy: { column: "updated_at", order: "desc" } });
    if (e) return error("files-error", "Couldn't load your files: " + message(e));
    files = (data || []).filter((f) => f.id && f.name !== ".emptyFolderPlaceholder");
    const body = $("list").querySelector("tbody");
    body.textContent = "";
    for (const f of files) {
      const tr = document.createElement("tr");
      const name = document.createElement("td");
      name.className = "name";
      const open = document.createElement("button");
      open.textContent = f.name;
      open.title = "Open in the editor";
      open.addEventListener("click", () => openFile(f.name));
      name.append(open);
      const changed = document.createElement("td");
      changed.textContent = when(f.updated_at || f.created_at);
      const bytes = document.createElement("td");
      bytes.className = "num";
      bytes.textContent = size((f.metadata && f.metadata.size) || 0);
      const actions = document.createElement("td");
      actions.className = "actions";
      const down = document.createElement("button");
      down.textContent = "Download";
      down.addEventListener("click", () => download(f.name));
      const del = document.createElement("button");
      del.textContent = "Delete";
      del.className = "danger";
      del.addEventListener("click", () => remove(f.name));
      actions.append(down, del);
      tr.append(name, changed, bytes, actions);
      body.append(tr);
    }
    $("list").hidden = files.length === 0;
    $("empty").hidden = files.length !== 0;
  }

  async function fetchBytes(name) {
    const { data, error: e } = await sb.storage.from(BUCKET).download(pathOf(name));
    if (e) throw e;
    return data.arrayBuffer();
  }

  async function download(name) {
    try {
      const blob = new Blob([await fetchBytes(name)], { type: "application/pdf" });
      const a = document.createElement("a");
      a.href = URL.createObjectURL(blob);
      a.download = name;
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 10000);
    } catch (e) {
      error("files-error", "Couldn't download " + name + ": " + message(e));
    }
  }

  async function remove(name) {
    if (!confirm(`Delete ${name}? This can't be undone.`)) return;
    const { error: e } = await sb.storage.from(BUCKET).remove([pathOf(name)]);
    if (e) return error("files-error", "Couldn't delete " + name + ": " + message(e));
    toast(`${name} deleted`);
    await listFiles();
  }

  // Write `bytes` as `name` in the own folder; `overwrite` replaces a file of that name.
  async function store(name, bytes, overwrite) {
    if (bytes.byteLength > MAX_BYTES) throw new Error(`${name} is larger than 50 MB`);
    const body = new Blob([bytes], { type: "application/pdf" });
    const { error: e } = await sb.storage.from(BUCKET).upload(pathOf(name), body, { contentType: "application/pdf", upsert: !!overwrite });
    if (e) throw e;
  }
  const exists = (name) => files.some((f) => f.name === name);
  // A free name next to `name`: "x (2).pdf", "x (3).pdf", …
  function freeName(name) {
    if (!exists(name)) return name;
    const stem = name.replace(/\.pdf$/i, "");
    for (let i = 2; ; i++) if (!exists(`${stem} (${i}).pdf`)) return `${stem} (${i}).pdf`;
  }

  // Upload picked or dropped files into the own folder, one by one, saying what is happening: an
  // upload can take a while, and a page that shows nothing meanwhile looks as if nothing happened.
  let uploading = 0;
  async function uploadFiles(list) {
    const picked = [...list];
    error("files-error", "");
    for (const file of picked) {
      if (!/\.pdf$/i.test(file.name) && file.type !== "application/pdf") {
        error("files-error", `${file.name} is not a PDF: only PDFs can be kept here.`);
        continue;
      }
      let name = cleanName(file.name);
      uploading++;
      busy(`Uploading ${name}…`);
      try {
        if (exists(name) && !confirm(`${name} already exists. Replace it?`)) name = freeName(name);
        await store(name, await file.arrayBuffer(), true);
        await listFiles();
        toast(`${name} uploaded`);
      } catch (e) {
        error("files-error", "Couldn't upload " + file.name + ": " + message(e));
      } finally {
        uploading--;
        busy("");
      }
    }
  }
  function busy(text) {
    $("busy-text").textContent = text;
    $("busy").hidden = !text;
  }

  $("upload").addEventListener("change", (ev) => {
    const list = [...ev.target.files];
    ev.target.value = "";
    uploadFiles(list);
  });

  // A PDF dropped on My files is uploaded. Anywhere else on this page a drop does nothing (the
  // browser would otherwise leave the page to show the file); the editor takes its own drops.
  window.addEventListener("dragover", (ev) => {
    ev.preventDefault();
    const onFiles = !$("files").hidden && ev.dataTransfer && [...ev.dataTransfer.types].includes("Files");
    ev.dataTransfer.dropEffect = onFiles ? "copy" : "none";
    document.body.classList.toggle("dropping", !!onFiles);
  });
  window.addEventListener("dragleave", (ev) => {
    if (!ev.relatedTarget) document.body.classList.remove("dropping");
  });
  window.addEventListener("drop", (ev) => {
    ev.preventDefault();
    document.body.classList.remove("dropping");
    if (!$("files").hidden && ev.dataTransfer && ev.dataTransfer.files.length) uploadFiles(ev.dataTransfer.files);
  });

  // ---- the editor ----
  async function openFile(name) {
    error("files-error", "");
    try {
      const bytes = await fetchBytes(name);
      openEditor({ name, bytes });
    } catch (e) {
      error("files-error", "Couldn't open " + name + ": " + message(e));
    }
  }
  $("new").addEventListener("click", () => openEditor(null));

  function openEditor(file) {
    current = file ? { name: file.name } : null;
    if (file) targets.set(file.name, file.name);
    dirty = false;
    $("doc-name").textContent = current ? current.name : "New document";
    status("");
    show("editor");
    if (!$("app").getAttribute("src")) {
      appReady = false;
      pendingOpen = file;
      $("app").setAttribute("src", APP_URL);
    } else {
      // The editor is loaded and empty again (closeEditor reloads it): hand it the file.
      pendingOpen = file;
      if (appReady) sendPending();
    }
  }

  function sendPending() {
    const app = $("app").contentWindow;
    if (!pendingOpen || !app) return;
    const { name, bytes } = pendingOpen;
    pendingOpen = null;
    app.postMessage({ type: "pdfcraft:open", name, bytes }, location.origin, [bytes]);
  }

  function closeEditor() {
    appReady = false;
    pendingOpen = null;
    $("app").removeAttribute("src");
    $("app").src = "about:blank";
    $("app").removeAttribute("src");
  }

  $("back").addEventListener("click", async () => {
    if (dirty && !confirm("You have unsaved changes. Leave the editor anyway?")) return;
    dirty = false;
    current = null;
    targets.clear();
    closeEditor();
    show("files");
    await listFiles();
  });

  function status(text) {
    $("save-status").textContent = text;
  }

  window.addEventListener("message", async (ev) => {
    const app = $("app").contentWindow;
    if (ev.origin !== location.origin || !app || ev.source !== app) return;
    const data = ev.data || {};
    idle.reset();
    switch (data.type) {
      case "pdfcraft:ready":
        appReady = true;
        sendPending();
        // Activity inside the editor keeps the session alive too (same origin).
        try {
          for (const name of ["pointerdown", "keydown", "wheel"]) app.addEventListener(name, () => idle.reset(), { passive: true });
        } catch {}
        break;
      case "pdfcraft:dirty":
        dirty = !!data.dirty;
        status(dirty ? "Unsaved changes" : current ? "Saved" : "");
        break;
      case "pdfcraft:save":
        await save(data);
        break;
      case "pdfcraft:failed":
        status("The editor couldn't start: " + (data.error || "unknown error"));
        break;
    }
  });

  // The editor saved: Save writes back to the file that document came from, Save As (or a document
  // not from My files) asks for a name.
  async function save(data) {
    const bytes = data.bytes instanceof ArrayBuffer ? data.bytes : data.bytes && data.bytes.buffer;
    if (!bytes) return status("Couldn't save: the editor sent no file");
    const sent = String(data.name || "");
    let name = !data.saveAs && targets.has(sent) ? targets.get(sent) : null;
    let overwrite = !!name;
    if (!name) {
      await listFiles();
      const asked = prompt("Save in My files as:", cleanName(sent || "document.pdf"));
      if (asked === null) return status(dirty ? "Unsaved changes" : "");
      name = cleanName(asked);
      if (exists(name)) {
        if (!confirm(`${name} already exists. Replace it?`)) return status(dirty ? "Unsaved changes" : "");
        overwrite = true;
      }
    }
    status("Saving…");
    try {
      await store(name, bytes, overwrite);
      current = { name };
      if (sent) targets.set(sent, name);
      $("doc-name").textContent = name;
      status("Saved");
      toast(`${name} saved in My files`);
    } catch (e) {
      status("Couldn't save");
      alert("Couldn't save " + name + ": " + message(e));
    }
  }

  window.addEventListener("beforeunload", (ev) => {
    if (dirty || uploading) {
      ev.preventDefault();
      ev.returnValue = "";
    }
  });

  sb.auth.onAuthStateChange((event) => {
    if (event === "SIGNED_OUT" && user) signOut("Your session has ended. Please sign in again.");
  });

  start().catch((e) => {
    show("signin");
    error("signin-error", message(e));
  });
})();
