# Distribution packaging

Ready-to-publish packaging files for `gronx`. They point at the latest
published release; update them after tagging and publishing a new version:

```console
$ scripts/update-packaging.sh X.Y.Z
```

The script fetches the new GitHub tag tarball and crates.io `.crate`, computes
both SHA-256 digests, and rewrites the version/hash fields in all three files
below (plus `flake.nix` and `packaging/aur/.SRCINFO`). It validates the
`<version>` format and **resets the Arch `pkgrel`**. Always run it *after*
pushing the tag and publishing to crates.io. `packaging/`, `flake.nix` and
`flake.lock` are excluded from the published crate, so the `.crate` never
carries stale packaging metadata.

All three package builds enable `completions,man`, matching the release
archives, so the shipped completion scripts and man page describe flags the
installed binary actually accepts.

## Homebrew (tap)

`packaging/homebrew/gronx.rb` is a source-build formula that installs the
binary, completions, man page, and wrapper scripts.

The tap repository `GabrielMatozo/homebrew-gronx` publishes this formula at
`Formula/gronx.rb`. After running `scripts/update-packaging.sh`, copy the
refreshed formula there and push:

```console
$ brew tap GabrielMatozo/gronx
$ brew install gronx
```

**Status: published** (tap is live).

Also submit it to `homebrew-core` once the project meets its popularity
thresholds.

## Arch Linux (AUR)

`packaging/aur/PKGBUILD` builds from the crates.io source crate and installs
the binary, completions, man page, wrappers, and license.

```console
$ cd packaging/aur
$ makepkg -si          # local build from a clone of the AUR repo
```

Publish by pushing `PKGBUILD` (and `.SRCINFO` generated with
`makepkg --printsrcinfo > .SRCINFO`) to `aur.archlinux.org/gronx.git`.

**Status: not published** (AUR registration was temporarily closed / 503).

## Nix

`flake.nix` at the repository root exposes the package, an app, and a dev
shell:

```console
$ nix run github:GabrielMatozo/gronx
$ nix build github:GabrielMatozo/gronx
```

These commands track the default branch (rolling). To pin a release, append
the tag: `nix run github:GabrielMatozo/gronx/v0.4.5`.

It can also be consumed as an overlay from another flake via
`inputs.gronx.url = "github:GabrielMatozo/gronx";` and
`gronx.packages.${system}.default`.

**Status: flake ready at 0.4.5; nixpkgs PR #605067 open**.

`flake.nix` pins `nixpkgs` to a specific revision and `flake.lock` is
committed, so `nix run` and `nix build` are fully reproducible.
