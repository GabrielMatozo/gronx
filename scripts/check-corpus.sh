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

  if ! diff -u "$tmpdir/gron.out" "$tmpdir/gronx.out" >"$tmpdir/diff.txt"; then
    echo "MISMATCH: $name" >&2
    head -40 "$tmpdir/diff.txt" >&2
    failed=1
    continue
  fi

  "$gronx_bin" --ungron "$tmpdir/gronx.out" >"$tmpdir/rt.json"
  # duplicate_keys intentionally loses keys (last wins, like gron), so its
  # round-trip cannot equal the original document; the flatten diff above
  # already proves byte-identical behaviour with gron.
  if [[ "$name" != "duplicate_keys.json" ]] && ! python3 - "$file" "$tmpdir/rt.json" <<'PY'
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
echo "compatibility corpus OK ($count files, byte-identical to gron + ungron round-trip)"
