#!/usr/bin/env bash
# Updates packaging files (Homebrew formula, AUR PKGBUILD, Nix flake) to a
# released version and refreshes their SHA-256 digests.
#
# Run after the GitHub tag and crates.io publish both exist:
#   scripts/update-packaging.sh 0.4.0

set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo "usage: $0 <version>  (e.g. $0 0.4.0)" >&2
  exit 2
fi

version="${1#v}"
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmpdir="$(mktemp -d)"
trap 'rm -rf "$tmpdir"' EXIT

tag_url="https://github.com/GabrielMatozo/gronx/archive/refs/tags/v${version}.tar.gz"
crate_url="https://static.crates.io/crates/gronx/gronx-${version}.crate"

curl -fsSL -o "$tmpdir/source.tar.gz" "$tag_url"
curl -fsSL -o "$tmpdir/gronx.crate" "$crate_url"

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

formula = root / "packaging/homebrew/gronx.rb"
text = formula.read_text(encoding="utf-8")
text = re.sub(r'^(\s*url )".*"$', rf'\1"{tag_url}"', text, count=1, flags=re.M)
text = re.sub(r'^(\s*sha256 )".*"$', rf'\1"{tag_sha}"', text, count=1, flags=re.M)
formula.write_text(text, encoding="utf-8")

pkgbuild = root / "packaging/aur/PKGBUILD"
text = pkgbuild.read_text(encoding="utf-8")
text = re.sub(r'^pkgver=.*$', f'pkgver={version}', text, count=1, flags=re.M)
text = re.sub(r"^sha256sums=\(.*\)$", f"sha256sums=('{crate_sha}')", text, count=1, flags=re.M)
pkgbuild.write_text(text, encoding="utf-8")

srcinfo = root / "packaging/aur/.SRCINFO"
if srcinfo.exists():
    text = srcinfo.read_text(encoding="utf-8")
    text = re.sub(r'^(\s*pkgver = ).*$', rf'\g<1>{version}', text, count=1, flags=re.M)
    text = re.sub(r'^(\s*source = ).*$', rf'\g<1>https://static.crates.io/crates/gronx/gronx-{version}.crate', text, count=1, flags=re.M)
    text = re.sub(r'^(\s*sha256sums = ).*$', rf'\g<1>{crate_sha}', text, count=1, flags=re.M)
    srcinfo.write_text(text, encoding="utf-8")

flake = root / "flake.nix"
text = flake.read_text(encoding="utf-8")
text = re.sub(r'(\n\s*version = )"[^"]*";', rf'\1"{version}";', text, count=1)
flake.write_text(text, encoding="utf-8")
PY

echo "updated packaging for v${version}"
echo "  github tag sha256: ${tag_sha}"
echo "  crates.io sha256:  ${crate_sha}"
