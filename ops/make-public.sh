#!/usr/bin/env bash
# Build the scrubbed tree for the public repo: tracked files minus the private layer (ops/private-paths.txt), then a leak scan.
#   ops/make-public.sh <out-dir>     # out-dir must not exist; fresh tree, no git history
# LOKI_EXPORT_SRC=<checkout> exports that checkout's tracked files (e.g. an older commit). Private paths are this tree's list plus
# that checkout's own; public overrides are that checkout's own (they match its layout); replacements and leak patterns are this
# tree's (the newest, strictest rules). Used by ops/publish-history.sh.
# Exit 1 if the scan finds anything from ops/leak-patterns.txt in the exported tree.
set -euo pipefail
OUT="${1:?usage: make-public.sh <out-dir>}"
[ -e "$OUT" ] && { echo "$OUT already exists" >&2; exit 2; }
OUT="$(realpath -m "$OUT")"
cd "$(dirname "$0")/.."
RULES="$PWD"
SRC="${LOKI_EXPORT_SRC:-$PWD}"
mkdir -p "$OUT"
PRIV="$(mktemp)"; trap 'rm -f "$PRIV"' EXIT
{ cat "$RULES/ops/private-paths.txt"; cat "$SRC/ops/private-paths.txt" 2>/dev/null || true; } | grep -v '^[[:space:]]*$' | sort -u > "$PRIV"
(cd "$SRC" && git ls-files -z | grep -zv -x -f <(sed -e 's/[][\.*^$]/\\&/g' -e 's/^/^/' -e 's/\/$/\//' "$PRIV" | sed 's/$/.*/' | tr '\n' '\n') | xargs -0 -r -I{} cp --parents {} "$OUT")
[ -d "$SRC/ops/public-overrides" ] && cp -r "$SRC"/ops/public-overrides/. "$OUT"/   # public stand-ins for files that hold private hosts
# Generic stand-ins for personal names in comments, fixtures and labels (ops/public-replace.sed)
(cd "$OUT" && grep -rIl . --exclude-dir=node_modules | while IFS= read -r f; do sed -E -i -f "$RULES/ops/public-replace.sed" "$f"; done)
cd "$OUT"
if grep -rIn -E -f "$RULES/ops/leak-patterns.txt" . --exclude-dir=node_modules --exclude=package-lock.json --exclude=Cargo.lock; then
  echo "LEAK SCAN: the lines above must be removed or moved to the private layer." >&2
  exit 1
fi
echo "clean: $(find . -type f | wc -l) files in $OUT"
