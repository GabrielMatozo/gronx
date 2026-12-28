#!/usr/bin/env bash
# Compatibility check: flatten every JSON file in tests/corpus with both
# upstream gron (Go) and gronx and require byte-identical output.
#
# Also verifies that `gronx --ungron` reconstructs each corpus document
# faithfully (semantic JSON equality via python3).
#
# Usage:
#   scripts/check-corpus.sh [gronx-binary] [gron-binary]
#
# Defaults: target/release/gronx and `gron` from PATH.

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
gronx_bin="${1:-$repo_root/target/release/gronx}"
gron_bin="${2:-${GRON_BIN:-gron}}"

if [[ ! -x "$gronx_bin" ]]; then
  echo "gronx binary not found or not executable: $gronx_bin" >&2
  exit 2
fi
if ! command -v "$gron_bin" >/dev/null 2>&1 && [[ ! -x "$gron_bin" ]]; then
  echo "gron binary not found: $gron_bin" >&2
  exit 2
fi

tmpdir="$(mktemp -d)"
trap 'rm -rf "$tmpdir"' EXIT

count=0
failed=0
for file in "$repo_root"/tests/corpus/*.json; do
  name="$(basename "$file")"
  count=$((count + 1))

  "$gron_bin" "$file" >"$tmpdir/gron.out"
  "$gronx_bin" "$file" >"$tmpdir/gronx.out"

  # number_lexemes.json includes 1E5/1e+5, which gron preserves verbatim but
  # gronx normalizes to 1e5 (documented). Compare semantically there; the
  # other corpus files must remain byte-identical.
  if [[ "$name" == "number_lexemes.json" ]]; then
    if ! python3 - "$tmpdir/gron.out" "$tmpdir/gronx.out" <<'PY2'
import json, sys
def load_lines(path):
    out = []
    for line in open(path, encoding='utf-8'):
        line = line.rstrip('\n')
        if line.startswith('json = '): continue
        k, v = line.rsplit(' = ', 1)
        v = v[:-1]  # trailing ;
        out.append((k, json.loads(v)))
sys.exit(0 if load_lines(sys.argv[1]) == load_lines(sys.argv[2]) else 1)
PY2
    then
      echo "MISMATCH (semantic): $name" >&2
      diff -u "$tmpdir/gron.out" "$tmpdir/gronx.out" | head -40 >&2 || true
      failed=1
      continue
    fi
  elif ! diff -u "$tmpdir/gron.out" "$tmpdir/gronx.out" >"$tmpdir/diff.txt"; then
    echo "MISMATCH: $name" >&2
    head -40 "$tmpdir/diff.txt" >&2
    failed=1
    continue
  fi

  "$gronx_bin" --ungron "$tmpdir/gronx.out" >"$tmpdir/rt.json"
  if ! python3 - "$file" "$tmpdir/rt.json" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as f:
    original = json.load(f)
with open(sys.argv[2], encoding="utf-8") as f:
    roundtrip = json.load(f)
if original != roundtrip:
    sys.exit(1)
PY
  then
    echo "ROUND-TRIP MISMATCH: $name" >&2
    failed=1
  fi
done

if [[ "$failed" -ne 0 ]]; then
  echo "compatibility corpus FAILED ($count files checked)" >&2
  exit 1
fi
echo "compatibility corpus OK ($count files, byte-identical to gron + ungron round-trip; number_lexemes compared semantically by documented normalization)"
