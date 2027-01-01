#!/usr/bin/env bash
# Zet de webbuild uit het release-zip in de R2-bucket caripdf-web (via wrangler, ingelogd account).
# Alleen wat verandert gaat erheen: per bestand vergelijkt het de MD5 met de ETag die de live site
# geeft (de Worker geeft R2's ETag door). Gelijk → overslaan. Uploads lopen met 4 tegelijk.
# index.html (1,6 KB) gaat altijd mee: Cloudflare haalt bij HTML de ETag weg. Ook portal/ (de inlogpagina op /) gaat mee.
# De .wasm-bestanden gaan vooraf met brotli (stand 9) gecomprimeerd erheen: 114 MB wordt ±29 MB,
# sneller te uploaden en zo ook bij de bezoeker. De Worker geeft ze door met Content-Encoding: br.
#   bash upload.sh [zip]           uploaden
#   DRY=1 bash upload.sh [zip]     alleen laten zien wat er zou gaan
#   ALLES=1 bash upload.sh [zip]   alles opnieuw, zonder vergelijken
# Het stopt, vóór er iets naar R2 gaat, als:
#   * het pakket niet de bouw in dist/web is (package.sh mislukt of vergeten: dan zou een oud pakket live gaan);
#   * een van de browsertests (e2e/run.mjs, afschrift.mjs, bestanden.mjs, functies.mjs) niet groen is gedraaid op precies deze bouw.
#     Een geslaagde lokale run laat een briefje achter in dist/e2e-groen/, een mislukte haalt het weg.
#   ZONDER_TESTS=1 bash upload.sh [zip]   beide controles overslaan (een oudere versie terugzetten)
set -euo pipefail
cd "$(dirname "$0")"
HERE="$(pwd)"
SITE="${SITE:-https://pdf.caribious.com}"
BUCKET="${BUCKET:-caripdf-web}"
ZIP="${1:-$(ls -t ../../../dist/release/pdfcraft-web-*.zip | head -1)}"
WORK="$(mktemp -d)"; trap 'rm -rf "$WORK"' EXIT
unzip -q "$ZIP" -d "$WORK/zip"
ROOT="$(find "$WORK/zip" -mindepth 1 -maxdepth 1 -type d | head -1)"
# De inlogpagina (portal/, alleen voor pdf.caribious.com) gaat mee, naast de app uit het zip.
cp -R "$HERE/portal" "$ROOT/portal"

# Is dit de bouw die er staat, en is hij getest? De naam van de .wasm draagt een hash van de inhoud.
bouw() { grep -o 'pdfcraft-web-[0-9a-f]*_bg\.wasm' "$1" 2>/dev/null | head -1 || true; }
DIST="$HERE/../../../dist"
PAKKET="$(bouw "$ROOT/index.html")"
if [ -n "${ZONDER_TESTS:-}" ]; then
  echo "⚠ ZONDER_TESTS: geen controle op pakket en browsertests ($PAKKET)"
else
  [ -n "$PAKKET" ] || { echo "STOP: geen app (.wasm) gevonden in $(basename "$ZIP")" >&2; exit 1; }
  HUIDIG="$(bouw "$DIST/web/index.html")"
  if [ "$PAKKET" != "$HUIDIG" ]; then
    echo "STOP: het pakket is niet de bouw in dist/web." >&2
    echo "  pakket:   $PAKKET ($(basename "$ZIP"))" >&2
    echo "  dist/web: ${HUIDIG:-niets gevonden}" >&2
    echo "  Draai eerst: bash packaging/web/package.sh --skip-build (rustup in PATH), en kijk of het slaagt." >&2
    exit 1
  fi
  for t in run afschrift bestanden functies; do
    GETEST="$(bouw "$DIST/e2e-groen/$t.json")"
    if [ "$GETEST" != "$PAKKET" ]; then
      echo "STOP: browsertest $t.mjs is niet groen gedraaid op deze bouw." >&2
      echo "  te uploaden: $PAKKET" >&2
      echo "  groen op:    ${GETEST:-geen enkele bouw}" >&2
      echo "  Draai eerst: node packaging/web/caripdf/e2e/$t.mjs" >&2
      exit 1
    fi
  done
  echo "Pakket is de bouw in dist/web, browsertests groen op $PAKKET"
fi
cd "$ROOT"
mkdir -p "$WORK/br"
# Wat er werkelijk naar R2 gaat: de .wasm gecomprimeerd, de rest zoals hij is.
bron() { case "$1" in *.wasm) echo "$WORK/br/${1//\//_}.br" ;; *) echo "$1" ;; esac; }
while read -r f; do brotli -q 9 -c "$f" > "$(bron "$f")"; done < <(find . -type f -name '*.wasm' | sed 's|^\./||')

# Wat moet erheen? index.html apart: die gaat als laatste, als de bestanden waar hij naar wijst er staan.
: > "$WORK/nodig"
gelijk=0
while read -r f; do
  if [ -z "${ALLES:-}" ]; then
    live="$(curl -sfI "$SITE/$f" | tr -d '\r' | awk -F'"' 'tolower($0) ~ /^etag:/ {print $2}' || true)"
    if [ -n "$live" ] && [ "$live" = "$(md5 -q "$(bron "$f")")" ]; then gelijk=$((gelijk+1)); continue; fi
  fi
  echo "$f" >> "$WORK/nodig"
done < <(find . -type f ! -name '.*' ! -name '_headers' | sed 's|^\./||' | sort)

grep -vx 'index.html' "$WORK/nodig" > "$WORK/eerst" || true
n=$(wc -l < "$WORK/nodig" | tr -d ' ')
echo "$gelijk bestanden al gelijk, $n te uploaden"
[ "$n" -eq 0 ] && { echo "Niets te doen."; exit 0; }
sed 's/^/  /' "$WORK/nodig"
[ -n "${DRY:-}" ] && exit 0

put() {
  case "$1" in *.wasm) set -- "$1" "$WORK/br/${1//\//_}.br" --content-encoding br ;; *) set -- "$1" "$1" ;; esac
  npx --yes wrangler@3 r2 object put "$BUCKET/$1" --file "$2" "${@:3}" >/dev/null 2>"$WORK/fout-${1//\//_}" && echo "✓ $1" || { echo "✗ $1"; cat "$WORK/fout-${1//\//_}" >&2; return 1; }; }
export -f put; export BUCKET WORK
xargs -P 4 -I{} bash -c 'put "$@"' _ {} < "$WORK/eerst"
grep -qx 'index.html' "$WORK/nodig" && put index.html
echo "Upload klaar: $n bestanden uit $(basename "$ZIP")"
