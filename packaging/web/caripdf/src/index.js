// CaribiPDF web: serveert de statische app uit R2 met de headers uit packaging/web/README.md.
const TYPES = {
  html: "text/html; charset=utf-8",
  js: "text/javascript; charset=utf-8",
  css: "text/css; charset=utf-8",
  wasm: "application/wasm",
  json: "application/json",
  md: "text/markdown; charset=utf-8",
  txt: "text/plain; charset=utf-8",
  toml: "text/plain; charset=utf-8",
  svg: "image/svg+xml",
  png: "image/png",
  ico: "image/x-icon",
  onnx: "application/octet-stream",
};

// Bestandsnamen met een inhoudshash (trunk: -<16 hex>) mogen eeuwig in de cache.
const HASHED = /-[0-9a-f]{12,}(_bg|_loader)?\.(js|wasm)$/;

function headersFor(key, obj) {
  const h = new Headers();
  const ext = key.split(".").pop().toLowerCase();
  h.set("Content-Type", TYPES[ext] || "application/octet-stream");
  h.set("X-Content-Type-Options", "nosniff");
  h.set("Cross-Origin-Opener-Policy", "same-origin");
  h.set("Referrer-Policy", "no-referrer");
  h.set("Cache-Control", HASHED.test(key) ? "public, max-age=31536000, immutable" : "no-cache");
  h.set("ETag", obj.httpEtag);
  h.set("Last-Modified", obj.uploaded.toUTCString());
  return h;
}

export default {
  async fetch(request, env) {
    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response("Method not allowed", { status: 405, headers: { Allow: "GET, HEAD" } });
    }
    const url = new URL(request.url);
    let key;
    try {
      key = decodeURIComponent(url.pathname).replace(/^\/+/, "");
    } catch {
      return new Response("Bad request", { status: 400 });
    }
    // "/" is the portal (sign in, My files); the editor itself is "/app", which the portal hosts
    // in a frame. Its assets are relative ("./x.js"), so "/app" must stay without a slash; a link to
    // the old address with a query (?file=, ?control) goes to the editor as before.
    if (key === "app/") return Response.redirect(new URL("/app" + url.search, url).toString(), 301);
    if (key === "" && url.search) return Response.redirect(new URL("/app" + url.search, url).toString(), 302);
    if (key === "") key = "portal/index.html";
    else if (key === "app") key = "index.html";
    else if (key.endsWith("/")) key += "index.html";
    if (key.split("/").some((p) => p === ".." || p.startsWith("."))) {
      return new Response("Not found", { status: 404 });
    }

    const obj = await env.BUCKET.get(key, { onlyIf: request.headers });
    if (obj === null) return new Response("Not found", { status: 404 });
    const headers = headersFor(key, obj);
    // Vooraf gecomprimeerd (upload.sh zet de .wasm met brotli in R2): zo doorgeven, met de
    // codering erbij, zonder dat Cloudflare het nog eens comprimeert. Elke browser die de app
    // kan draaien, kent brotli.
    const br = obj.httpMetadata && obj.httpMetadata.contentEncoding === "br";
    if (br) {
      headers.set("Content-Encoding", "br");
      headers.set("Vary", "Accept-Encoding");
    }
    // onlyIf faalde (If-None-Match klopt): geen body → 304.
    if (!("body" in obj)) return new Response(null, { status: 304, headers });
    return new Response(request.method === "HEAD" ? null : obj.body, br ? { headers, encodeBody: "manual" } : { headers });
  },
};
