#!/usr/bin/env bash
# Updates packaging files (Homebrew formula, AUR PKGBUILD, Nix flake) to a
# released version and refreshes their SHA-256 digests.
#
# Run after the GitHub tag and crates.io publish both exist:
#   scripts/update-packaging.sh 0.4.2
#   scripts/update-packaging.sh X.Y.Z
#
# The version must be semver-like: X.Y.Z with an optional -build suffix,
# e.g. 0.4.2, 1.0.0, 1.0.0-rc.1. The leading 'v' is optional and stripped.

set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo "usage: $0 <version>  (e.g. $0 0.4.2, prereleases like $0 1.0.0-rc.1)" >&2
  exit 2
fi

version="${1#v}"
if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([-.][0-9A-Za-z0-9.-]+)?$ ]]; then
  echo "update-packaging: invalid version '$1' (expected X.Y.Z with optional -/+ build suffix)" >&2
  exit 2
fi

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmpdir="$(mktemp -d)"
trap 'rm -rf "$tmpdir"' EXIT

tag_url="https://github.com/GabrielMatozo/gronx/archive/refs/tags/v${version}.tar.gz"
crate_url="https://static.crates.io/crates/gronx/gronx-${version}.crate"

curl -fsSL -o "$tmpdir/source.tar.gz" "$tag_url"
curl -fsSL -o "$tmpdir/gronx.crate" "$crate_url"
# Refuse to embed digests of empty/failed downloads.
for f in "$tmpdir/source.tar.gz" "$tmpdir/gronx.crate"; do
  if [ ! -s "$f" ]; then
    echo "update-packaging: download failed or empty: $f" >&2
    exit 1
  fi
done

sha() {
  python3 -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$1"
}
tag_sha="$(sha "$tmpdir/source.tar.gz")"
crate_sha="$(sha "$tmpdir/gronx.crate")"

python3 - "$repo_root" "$version" "$tag_url" "$tag_sha" "$crate_sha" <<'PY'
import pathlib
import re
import sys

root = pathlib.Path(sys.argv[1])
version, tag_url, tag_sha, crate_sha = sys.argv[2:6]


def sub_once(text, pattern, replace, flags=re.M):
    # Lambda replacement: pattern text is used verbatim, no backslash/URL
    # interpretation by re.sub's replacement engine.
    out, n = re.subn(pattern, replace, text, count=1, flags=flags)
    if n != 1:
        raise SystemExit(f"update-packaging: pattern not found: {pattern!r}")
    return out


formula = root / "packaging/homebrew/gronx.rb"
text = formula.read_text(encoding="utf-8")
text = sub_once(text, r'^(\s*url\s+)"[^"]*"', lambda m: f'{m.group(1)}"{tag_url}"')
text = sub_once(text, r'^(\s*sha256\s+)"[^"]*"', lambda m: f'{m.group(1)}"{tag_sha}"')
formula.write_text(text, encoding="utf-8")

pkgbuild = root / "packaging/aur/PKGBUILD"
text = pkgbuild.read_text(encoding="utf-8")
text = sub_once(text, r'^pkgver=.*$', lambda m: f"pkgver={version}")
# New release -> bump to the first release of that version.
text = sub_once(text, r'^pkgrel=.*$', lambda m: "pkgrel=1")
text = sub_once(
    text, r"^sha256sums=\(.*\)$", lambda m: f"sha256sums=('{crate_sha}')"
)
pkgbuild.write_text(text, encoding="utf-8")

srcinfo = root / "packaging/aur/.SRCINFO"
if srcinfo.exists():
    text = srcinfo.read_text(encoding="utf-8")
    text = sub_once(text, r'^(\s*pkgver = ).*$', lambda m: f"{m.group(1)}{version}")
    text = sub_once(
        text,
        r'^(\s*pkgrel = ).*$',
        lambda m: f"{m.group(1)}1",
    )
    text = sub_once(
        text,
        r'^(\s*source = ).*$',
        lambda m: f"{m.group(1)}https://static.crates.io/crates/gronx/gronx-{version}.crate",
    )
    text = sub_once(
        text, r'^(\s*sha256sums = ).*$', lambda m: f"{m.group(1)}{crate_sha}"
    )
    srcinfo.write_text(text, encoding="utf-8")

flake = root / "flake.nix"
text = flake.read_text(encoding="utf-8")
text = sub_once(
    text,
    r'(^|\n)(\s*version = )"[^"]*";',
    lambda m: f'{m.group(1)}{m.group(2)}"{version}";',
    flags=0,
)
flake.write_text(text, encoding="utf-8")
PY

echo "updated packaging for v${version}"
echo "  github tag sha256: ${tag_sha}"
echo "  crates.io sha256:  ${crate_sha}"
