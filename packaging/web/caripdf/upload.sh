#!/usr/bin/env bash
# Zet de webbuild uit het release-zip in de R2-bucket caripdf-web (via wrangler, ingelogd account).
set -euo pipefail
cd "$(dirname "$0")"
ZIP="${1:-$(ls -t ../../../dist/release/pdfcraft-web-*.zip | head -1)}"
WORK="$(mktemp -d)"; trap 'rm -rf "$WORK"' EXIT
unzip -q "$ZIP" -d "$WORK"
ROOT="$(find "$WORK" -mindepth 1 -maxdepth 1 -type d | head -1)"
cd "$ROOT"
# index.html als laatste, zodat de pagina pas naar de nieuwe bestanden wijst als die er staan.
find . -type f ! -name '.*' ! -name '_headers' ! -name 'index.html' | sed 's|^\./||' | sort > "$WORK/lijst"
echo index.html >> "$WORK/lijst"
n=0
while read -r f; do
  npx --yes wrangler@3 r2 object put "caripdf-web/$f" --file "$f" >/dev/null
  n=$((n+1)); echo "[$n] $f"
done < "$WORK/lijst"
echo "Upload klaar: $n bestanden uit $(basename "$ZIP")"
