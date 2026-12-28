<p align="center">
  <img src="https://raw.githubusercontent.com/GabrielMatozo/gronx/master/assets/gronx-logo.svg" width="640" alt="gronx — make JSON greppable" />
</p>

<h1 align="center">gronx</h1>

<p align="center">
  <a href="https://crates.io/crates/gronx"><img src="https://img.shields.io/crates/v/gronx?style=flat-square" alt="Crates.io version" /></a>
  <a href="https://crates.io/crates/gronx"><img src="https://img.shields.io/crates/d/gronx?style=flat-square" alt="Crates.io downloads" /></a>
  <a href="https://github.com/GabrielMatozo/gronx/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/GabrielMatozo/gronx/ci.yml?style=flat-square&label=CI&logo=github" alt="CI status" /></a>
  <img src="https://img.shields.io/crates/l/gronx?style=flat-square&color=blue" alt="License" />
  <img src="https://img.shields.io/badge/MSRV-1.88%2B-orange?style=flat-square" alt="MSRV" />
</p>
<div align="center">
  
[![Listed on Rustyard](https://rustyard.store/badge.svg)](https://rustyard.store/apps/gronx/)

</div>

<p align="center">
    <img src="assets/readme-hero.png" width="100%" alt="gronx turns JSON into searchable lines: nested JSON on the left, greppable assignments on the right" />
</p>

<p align="center">
  <strong>Make JSON greppable.</strong> 🚀
</p>

<p align="center">
  <a href="#quick-start">Quick Start</a> ·
  <a href="#installation">Installation</a> ·
  <a href="#features">Features</a> ·
  <a href="#benchmarks">Benchmarks</a> ·
  <a href="#compatibility-with-original-gron">Compatibility</a> ·
  <a href="#robustness-limits">Robustness</a> ·
  <a href="#contributing">Contributing</a>
</p>

`gronx` is a fast, safe Rust port of
[`gron`](https://github.com/tomnomnom/gron). It flattens a JSON
document into discrete, line-oriented assignments — so you can `grep` it,
slice it with `sed`/`awk`, and pipe it into your normal Unix toolbox. Then
`--ungron` reconstructs the original JSON from whatever lines you kept.

```console
$ echo '{"user":{"name":"Ada","likes":["code","math"]}}' | gronx
json = {};
json.user = {};
json.user.likes = [];
json.user.likes[0] = "code";
json.user.likes[1] = "math";
json.user.name = "Ada";
```

```console
$ echo '{"user":{"name":"Ada","likes":["code","math"]}}' | gronx | grep likes | gronx --ungron
{
  "user": {
    "likes": [
      "code",
      "math"
    ]
  }
}
```

> **Why gronx?** No `unsafe` in gronx's own code (`#![forbid(unsafe_code)]`), deterministic natural
> sort (`json[2]` before `json[10]`) or document order (`-n`/`--no-sort`), true
> incremental `--stream` (works live with `tail -f`), linear-memory `O(N)`
> `--ungron`, `--exec CMD`, built-in path/value filters, HTTP(S) URL input, and
> hard limits (nesting, line, index, input size, URL body) that turn hostile
> input into clean errors.

---

## Quick Start

Feed `gronx` JSON from a file or stdin; it prints one assignment per line:

```console
$ echo '{"user":{"name":"Ada","tags":["lang","math"]}}' | gronx
json = {};
json.user = {};
json.user.name = "Ada";
json.user.tags = [];
json.user.tags[0] = "lang";
json.user.tags[1] = "math";
```

Grep for what you care about and read the absolute path:

```console
$ echo '{"user":{"name":"Ada","tags":["lang","math"]}}' | gronx | grep tags
json.user.tags = [];
json.user.tags[0] = "lang";
json.user.tags[1] = "math";
```

Rebuild JSON from the surviving lines:

```console
$ echo '{"user":{"name":"Ada","tags":["lang","math"]}}' | gronx | grep tags | gronx --ungron
{
  "user": {
    "tags": [
      "lang",
      "math"
    ]
  }
}
```

Extract raw scalar values only (like `jq -r`):

```console
$ echo '{"name":"Tom","likes":["code","cheese"]}' | gronx | gronx --values
code
cheese
Tom
```

---

## Installation

### From source (recommended)

```console
$ cargo install gronx --locked
```

Or build from a checkout:

```console
$ git clone https://github.com/GabrielMatozo/gronx
$ cd gronx
$ cargo install --path . --locked
```

The binary is named `gronx`. For convenience, alias the reverse direction:

```bash
alias ungron="gronx --ungron"
```

### Optional features

By default `gronx` builds a minimal binary (~0.9 MiB stripped) with **no external TLS/HTTP dependencies**. The following optional features are available:

| Feature | Command | Adds |
|---------|---------|------|
| `url` | `cargo install gronx --features url --locked` | HTTP(S) URL input (`gronx https://...`) via `ureq` + `rustls`/`ring` |
| `regex` | `cargo install gronx --features regex --locked` | `-E`/`--regex` value filter via `regex` crate |
| `filter` | `cargo install gronx --features filter --locked` | Alias for `regex` (back-compat) |
| `completions` | `cargo install gronx --features completions --locked` | `--generate-completion SHELL` via `clap_complete` |
| `man` | `cargo install gronx --features man --locked` | `--generate-man` via `clap_mangen` |
| `url,regex` | `cargo install gronx --features url,regex --locked` | Both optional data-input features |

The default build (no features) includes `-p`/`--path` and `-F`/`--filter` (fixed string) — these have no external dependencies. Prebuilt release archives and distro packages additionally enable `completions,man` so `--generate-completion` and `--generate-man` work out of the box; the `-with-url` archives add `url,regex` on top. The default builds and archives do **not** advertise `-E` (no `regex` feature).

<details>
<summary>Package managers and prebuilt binaries</summary>

`gronx` is published on crates.io and ships prebuilt binaries for
Linux (musl), macOS, and Windows via GitHub Releases.

| Ecosystem | Install | |
| --------- | ------- | --- |
| crates.io | `cargo install gronx --locked` | ✅ works now |
| cargo-binstall | `cargo binstall gronx` | ✅ via prebuilt release assets; on glibc Linux (x86_64/aarch64) the `gnu` target is overridden to the static musl asset |
| Prebuilt binaries | [Releases — latest](https://github.com/GabrielMatozo/gronx/releases/latest) | ✅ Linux (musl)/macOS/Windows archives, default + `-with-url` |
| Nix flake | `nix run github:GabrielMatozo/gronx` (or pin a tag: `.../gronx/v0.4.5`) | ✅ flake at repo root |
| Homebrew / Linuxbrew | `brew tap GabrielMatozo/gronx && brew install gronx` | ✅ tap published (`packaging/homebrew/gronx.rb`) |
| Arch (AUR) | `makepkg -si` in `packaging/aur/` | 📦 PKGBUILD in repo; AUR publication pending (registration was temporarily closed) |

</details>

Packaging files live in [`packaging/`](packaging/), `flake.nix` and
`flake.lock` (all excluded from the published crate); after a new tag and crates.io publish,
refresh versions and hashes with `scripts/update-packaging.sh <version>` — the
script validates `<version>` format and resets the Arch `pkgrel`.

Release assets include both the default archives (built with `completions,man`)
and the `-with-url` archives (built with `url,regex,completions,man`), plus
`sha256sums.txt` covering all of them and a keyless Sigstore bundle
(`sha256sums.txt.sigstore.json`) signed by the release workflow from the tag
ref. Verify with:

```console
$ sha256sum -c sha256sums.txt
$ cosign verify-blob sha256sums.txt \
    --bundle sha256sums.txt.sigstore.json \
    --certificate-identity-regexp 'https://github\.com/GabrielMatozo/gronx/\.github/workflows/release\.yml@refs/tags/v[0-9]+\.[0-9]+\.[0-9]+' \
    --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

The workflow signs the checksums with the **exact tag** as the certificate
identity (e.g.
`--certificate-identity "https://github.com/GabrielMatozo/gronx/.github/workflows/release.yml@refs/tags/v0.4.2"`).
The semver regexp above accepts any `vX.Y.Z` tag so the same command works for
every release.

### Minimum supported Rust version

`gronx` builds on **Rust 1.88+**. The MSRV is pinned by `rust-version` in
`Cargo.toml` (current dependency graph requires 1.88) and verified in CI.

---

## Features

- ⚡ **Greppable JSON** — every value becomes a `path = value;` line with the
  absolute path, so `grep`, `sed`, `awk`, and `cut` just work.
- 🌐 **URL input** — `gronx https://api.example.com/data.json` fetches and
  flattens a JSON document over HTTP(S) directly (like `gron`/`fastgron`).
  Behind the `url` cargo feature; `--stream`, `--values`, and `--ungron`
  accept URLs the same way.
- 🎯 **`-p`/`--path PATH`** — select only the subtree at `PATH`
  (`.user.name`, `.items[0].id`, `..` for any depth), then pipe the surviving
  lines into a second `gronx --ungron` run to extract a JSON slice
  (`gronx data.json -p .items[0].id | gronx --ungron`). *(gronx extension)*
- 🔍 **Built-in filtering** — `-F "text"` keeps only values containing a fixed
  string (default build); `-E "regex"` keeps only values matching a regular
  expression and requires the `regex` cargo feature (`-E` does not exist in
  default builds — it is not shown in `--help`, man page, or completions).
  *(gronx extension)*
- 🔄 **`--ungron`** — rebuild JSON incrementally in linear `O(N)` memory from a
  (possibly filtered) set of lines. Array gaps are padded with `null`.
- 🏷 **`--values`** — stream and print only the raw scalar values, unquoted and
  unescaped, like `jq -r`. Each input line is validated (malformed lines fail
  cleanly); `-p`/`-F`/`-E` are accepted. `-p` filters statements by path
  before values are extracted; `-F`/`-E` match decoded values.
- 🎞 **`--stream`** — true line-by-line incremental NDJSON streaming (`json[0]`,
  `json[1]`, …); outputs immediately without waiting for EOF (`tail -f logs.ndjson | gronx --stream`).
- 🧩 **`--json`** — emit/consume the `[[path], value]` JSON-stream form; pairs
  with `--ungron`.
- 🎨 **Colorized output** on a TTY by default (gron's palette); `-c` to force,
  `-m` or `NO_COLOR=1` to disable. ANSI-free when piped.
- 🚀 **Deterministic** — natural sort (`json[2]` before `json[10]`) by default,
  or preserve document order with `-n`/`--no-sort`.
- 🎬 **`--exec CMD`** — run a command for each output line (`-e`). If `CMD`
  contains a `{}` placeholder, the line is substituted in; otherwise the line
  is appended as an argument. *(gronx extension)*
- 🛡 **Robust by design** — `#![forbid(unsafe_code)]` in gronx's own code; depth, line,
  and index limits return clean errors instead of stack-overflowing or
  exhausting memory. See [Robustness Limits](#robustness-limits).
- 📚 **CLI + Rust library** — use `gronx` from the shell or embed its
  `gron` / `gron_each_line` / `gron_stream_reader` / `gron_values_reader` /
  `ungron_reader` APIs in your own Rust crates. `gron_each_line` streams
  statements into a callback without building an intermediate `Vec<String>`.
- 🌍 **Unicode-safe** — emoji, accented keys, and arbitrary-precision integers
  round-trip exactly.

---

## Usage

```console
# From a file
$ gronx data.json

# From a URL (fetches over HTTP(S); requires the url feature)
$ gronx https://api.example.com/data.json
# URL input also works with --stream, --values, and --ungron
$ gronx --stream https://api.example.com/events.ndjson
$ gronx --ungron https://example.com/dump.gron

# From stdin (explicit or implicit)
$ cat data.json | gronx
$ gronx - < data.json

# Select only a subtree, then extract it as JSON (two-step pipeline)
$ gronx data.json -p .user.name
$ gronx data.json -p .items[0].id | gronx --ungron

# Keep only values matching a fixed string or a regex
$ gronx data.json -F "Error"
$ gronx data.json -E '^[0-9]+$'

# Run a command per line
$ gronx data.json --exec 'echo LINE:'
```

### Flags

| Short | Long          | Description                                                     |
|-------|---------------|-----------------------------------------------------------------|
| `-u`  | `--ungron`    | Reverse: turn assignments back into JSON                        |
| `-v`  | `--values`    | Print just the values (no keys, no quotes — like `jq -r`); input lines validated; `-p` filters by path, `-F`/`-E` match values |
| `-c`  | `--colorize`  | Force colorized output (default on TTY)                         |
| `-m`  | `--monochrome`| Disable colors (also honored via `NO_COLOR=1`)                  |
| `-s`  | `--stream`    | Treat each input line as a separate JSON object (`json[0]…`)    |
| `-j`  | `--json`      | Emit/consume the JSON-stream representation                     |
| `-n`  | `--no-sort`   | Preserve JSON document order (faster, no sort)  *(extension)*   |
| `-p`  | `--path PATH` | Select only the subtree at `PATH` (.user, .items[0], ..) *(extension)* |
| `-F`  | `--filter FIXED` | Keep only values containing `FIXED` (default build) *(extension)* |
| `-E`  | `--regex REGEX`  | Keep only values matching `REGEX` (requires the `regex` feature; absent from default builds) *(extension)* |
| `-e`  | `--exec CMD`  | Run `CMD` per line: line substituted at `{}` placeholder, else appended as arg  *(extension)*|
| `-h`  | `--help`      | Show help                                                       |
| `-V`  | `--version`   | Print version                                                   |

### Exit codes

| Code | Meaning                      |
|------|------------------------------|
| 0    | OK                           |
| 1    | Failed to open file          |
| 2    | Failed to read input / write output / oversized line; also usage errors (unknown flag, two file args, `--exec` empty command) and unsupported shell for completions |
| 3    | Failed to form statements (invalid JSON); also invalid `-p` path query or `-E` regex |
| 4    | Failed to fetch URL (network, TLS, blocked address, oversized body line) |
| 5    | Failed to parse statements (malformed/invalid input, robustness limits) |
| 7    | `--exec` command failed      |

*(Code 6 is reserved to match the original gron's numbering.)*

---

## Benchmarks

Stripped release binary sizes (measured on `x86_64` Linux gnu target, LTO +
`codegen-units = 1` + `strip = true`):

| Features | Binary Size | Notes |
|----------|-------------|-------|
| (none) | **~0.9 MiB** | Core only: path (`-p`), fixed filter (`-F`), no regex, no URL |
| `completions,man` | ~1.2 MiB | Default prebuilt release archives (musl; adds `--generate-completion`, `--generate-man`) |
| `url,completions,man` | ~2.9 MiB | Adds URL input via `ureq` + `rustls`/`ring` |
| `url,regex,completions,man` | ~4.2 MiB | `-with-url` release archives (all optional features) |

Compressed release archives: ~0.6 MiB for the default set, ~2.0 MiB for
`-with-url`.

The core build (~0.9 MiB) stays close to the v0.2.1 size (~881 KiB) before URL
support was added.

Method: median of 3 runs, warm cache, output to `/dev/null`, on an x86_64
Linux workstation (12-thread CPU, gnu target, release build with LTO +
`codegen-units = 1`). RSS is the median of per-run peak RSS, not the maximum.
Dispersion (min/max) is not reported, so treat small differences as noise.
Flatten rows are from v0.4.3-dev (streamed input); the ungron row is from
v0.4.0, unchanged. Flattening and ungronning flat JSON arrays:

| Workload | Command | Median Time | Peak RSS |
| -------- | ------- | ----------- | -------- |
| 100,000 items (`0.59 MiB` JSON) | `gronx` (natural sort) | 15 ms | 16.9 MiB |
| 100,000 items (`0.59 MiB` JSON) | `gronx --no-sort` | 14 ms | 16.9 MiB |
| 100,000 items (`1.61 MiB` gron) | `gronx --ungron` | 38 ms | 15.2 MiB |
| 1,000,000 items (`1.91 MiB` JSON) | `gronx` (natural sort) | 120 ms | 12.9 MiB |
| 1,000,000 items (`1.91 MiB` JSON) | `gronx --no-sort` | 120 ms | 12.9 MiB |
| 1,000,000 items (`17.06 MiB` gron) | `gronx --ungron` | 354 ms | 107.1 MiB |

Reproduce locally:

```console
$ python3 -c 'print("[" + ",".join(["1"]*1_000_000) + "]")' > /tmp/1m.json
$ gronx --no-sort /tmp/1m.json > /tmp/1m.gron
$ gronx --ungron /tmp/1m.gron > /dev/null
```

### Comparative benchmark

`benches/bench.py` generates a deterministic ~64 MiB API-response-like JSON
document (4M+ statements: nested objects, arrays, unicode, numbers, nulls,
quoted keys) and reports median wall time and peak RSS over 3 runs (warm-up
included, output to `/dev/null`). The exact file size and line count are printed
by the script. gronx numbers are from the streamed flatten (v0.4.3-dev); gron and
fastgron numbers are the earlier v0.4.0 measurements, kept for comparison.
Versions used: gron `dev` (no release tag at measurement time),
fastgron 0.7.7. Machine: x86_64 Linux, 12-thread CPU, gnu target.

| Tool | Version | Median Time | Peak RSS | Throughput |
| ---- | ------- | ----------- | -------- | ---------- |
| **gronx (sorted)** | 0.4.0 | 1.72 s | 917 MiB | 37 MiB/s |
| **gronx `--no-sort`** | 0.4.0 | 1.66 s | 918 MiB | 39 MiB/s |
| gron (Go) | dev | 11.23 s | 3239 MiB | 6 MiB/s |
| fastgron (C++) | 0.7.7 | 0.22 s | 140 MiB | 290 MiB/s |

`gronx` is faster than the original `gron` and uses far less memory; the exact
ratio against `gron`/`fastgron` on this machine is not re-measured after the
streamed flatten, so only the gronx rows above are current. `fastgron` is still
faster because it parses with SIMD and skips gron's sorted/escaped semantics;
`gronx` trades some raw speed for memory safety without `unsafe` in its own code,
byte-compatible output, and lower complexity. Reproduce with:
`python3 benches/bench.py --gron /path/to/gron --fastgron /path/to/fastgron`.

### How `gronx` compares

- **vs [`gron`](https://github.com/tomnomnom/gron) (Go):** drop-in compatible flags and output, adds `-n`/`--no-sort` (deterministic document order instead of Go's randomized map iteration), `--exec`, URL input, and built-in path/value filters, uses safe depth guards instead of crashing on deep ungron inputs (~900 levels), and ships as an embeddable Rust library crate.
- **vs [`fastgron`](https://github.com/adamritter/fastgron) (C++/SIMD):** `fastgron` targets raw SIMD throughput; `gronx` focuses on **memory safety without `unsafe` in its own code (`#![forbid(unsafe_code)]`)**, true incremental `--stream`, `cargo install` / `crates.io` library integration, and strict adversarial limits. `gronx` now matches `fastgron`'s `-p` path selection and `-F` value filtering.

---

## Compatibility with original gron

| Feature / Flag            | gron (Go) | gronx (Rust) | Notes |
|---------------------------|:---------:|:------------:|-------|
| Flatten JSON → assignments | ✅ | ✅ | Same format: `json.key = "val";`, `json.arr[0] = …` |
| `--ungron` / `-u`         | ✅ | ✅ | Round-trip works; array gaps padded with `null` |
| `--values` / `-v`         | ✅ | ✅ | Raw scalars, strings unquoted/unescaped |
| `--stream` / `-s`         | ✅ | ✅ | `json = [];` + `json[i]` prefix |
| `--json` / `-j`           | ✅ | ✅ | `[[path], value]` stream; `--json --ungron` reconstructs |
| `--colorize` / `-c`       | ✅ | ✅ | ANSI palette matching the original |
| `--monochrome` / `-m`     | ✅ | ✅ | Also honors `NO_COLOR` |
| `--no-sort`               | ✅ | ✅ | gron: random map order; gronx: document order (deterministic) |
| `-n` short for `--no-sort`| ❌ | ✅ | **gronx extension** |
| `--exec` / `-e`           | ❌ | ✅ | **gronx extension** |
| Flatten JSON parse depth  | ✅ (~10000) | ⚠️ (128) | serde_json caps nesting at 128; deeper → clean error, no crash |
| Ungron nesting depth      | ⚠️ (crashes ~900) | ✅ (512 incl. root, clean) | gronx errors cleanly past 511 nested segments |
| Max array index           | — | ✅ (999,999) | Indexes above 999,999 (1,000,000-element arrays) are rejected |
| URL / HTTP input          | ✅ | ✅ | `gronx https://…`; response body capped at 10 MiB; SSRF guard revalidates each redirect hop |
| `--insecure` / `-k`       | ✅ | ❌ | N/A (gronx verifies TLS certs) |
| `--proxy` / `--noproxy`   | ✅ | ❌ | N/A |
| `-p` / path selection     | ❌ | ✅ | **gronx extension**: subtree filter; pipe the surviving lines into `gronx --ungron` for a JSON slice |
| `-F` / `-E` value filter  | ❌ | ✅ | **gronx extension**: fixed string (default build) / regex (`regex` feature) value filter |

Known differences and inherited leniencies:

- **Duplicate keys:** the last value wins (`{"a":1,"a":2}` → `json.a = 2;`), same as gron/Go's decoder.
- **Trailing content:** only the first JSON value is read; anything after it is ignored, matching Go's `json.Decoder`. Use `gronx-validate` if you need strict single-document input.
- **Number lexemes:** gronx normalizes the exponent form (`1E5` → `1e5`, a leading `+` in the exponent is dropped, `-0` preserved). The numeric value is unchanged, but the textual lexeme may differ from Go gron's raw lexeme.
- **Quoted-key ordering:** keys that need bracket notation are sorted by their escaped text, so `json["a b"]` sorts by `"a b"` (with quotes) as gron does.
- **Unquoted-key reserved words:** gronx uses the same ES5 reserved set as gron, so `json.let` / `json.class` stay unquoted (they are valid in member access). Newer JS keywords are not quoted, matching gron.

---

## Robustness Limits

`gronx` enforces strict limits so hostile or malformed input degrades to
**clean errors** (exit code 5, or 2/3 for oversized/invalid input) rather than
exhausting memory or blowing the stack:

- **Max ungron nesting depth: 512 levels including the root (511 nested
  segments).** A statement deeper than that (e.g. `json[0][0]…[0] = 1;`) fails
  cleanly. This comfortably exceeds real-world JSON; the Go gron crashes
  around ~900 levels.
- **Flatten parse depth: ~128 (serde_json default).** Flattening is capped by
  serde_json's own nesting limit; deeper documents get a clean parse error.
- **Max array index: 999,999 (1,000,000 elements).** A statement like
  `json[100000000] = "x";` would try to allocate ~1.6 GB; it is rejected
  immediately. Indexes that overflow `usize` are also rejected cleanly.
- **Max line length: 1 MiB (`MAX_LINE_BYTES`).** Lines in stream / ungron /
  values / URL input are bounded at read time and fail cleanly without
  buffering unbounded stdin/RAM.
- **URL response body: 10 MiB cap.** Oversized HTTP responses fail with exit
  code 4 instead of being buffered in full.
- **File/stdin input: 128 MiB cap.** Inputs beyond the cap fail cleanly.
- **`-p` query matcher: iterative with a segment cap.** Path selection walks
  segments iteratively (bounded by a query-length cap), so deep queries cannot
  recurse and overflow the stack.
- **SSRF guard with per-hop redirect revalidation.** `gronx` blocks the
  complete set of private/reserved ranges (IPv4, IPv6, and IPv4-mapped IPv6)
  and revalidates the resolved address on **every** redirect hop, not just
  the first. Known limitation inherited from `ureq` 2.x: DNS may be resolved
  a second time at fetch time, so a malicious resolver can still perform
  DNS-rebinding / TOCTOU between check and fetch; the guard is a mitigation,
  not a guarantee.
- **Linear `O(N)` `--ungron` reconstruction.** Statements fold directly into
  one in-place JSON tree (`UngronBuilder`), so reconstructing 1,000,000 array
  elements uses ~107 MiB peak RSS instead of quadratic intermediate clones.

These limits are configurable at compile time via `MAX_UNGRON_DEPTH` and
`MAX_ARRAY_INDEX` in `src/ungron.rs`, `MAX_LINE_BYTES` in `src/lib.rs`, the
URL body cap `MAX_TOTAL_BYTES` in `src/fetch.rs`, and the input-reader cap in
the CLI input handling. No guarantee is made that *all* hostile input is
crash-free; the limits above bound the known stack-overflow, memory-exhaustion,
and SSRF vectors.

---

## Configuration

`gronx` is intentionally zero-config — no config files, no environment
files to load. Behavior is controlled entirely by flags:

- **Color**: on a TTY by default; disable with `-m` or `NO_COLOR=1`.
- **Order**: natural sort (`json[2]` before `json[10]`) by default; `-n`/`--no-sort` for document order.
- **Output form**: plain assignments, `--json` stream, or `--values`.

For persistent aliases, add them to your shell rc:

```bash
alias ungron='gronx --ungron'
alias gj='gronx --json'
alias gn='gronx --no-sort'
```

---

## Extensions & Integrations

Beyond the core binary, `gronx` ships companion tooling — shell completions, a
man page, and ready-to-use wrapper scripts — so it drops into your workflow
with less glue code.

### Shell completions

Generate a completion script for any supported shell on the fly, or install a
pre-generated one from the `completions/` directory:

```console
$ gronx --generate-completion bash | sudo tee /usr/share/bash-completion/completions/gronx
$ gronx --generate-completion zsh | sudo tee /usr/local/share/zsh/site-functions/_gronx
$ gronx --generate-completion fish > ~/.config/fish/completions/gronx.fish
$ gronx --generate-completion powershell | Out-File (Join-Path $PROFILE "gronx.ps1")
$ gronx --generate-completion elvish > ~/.config/elvish/lib/gronx.elv
```

The `--generate-completion` flag (and `--generate-man`) are available when the
binary is built with the `completions`/`man` cargo features. Prebuilt release
archives, the AUR/Homebrew formulas, and the Nix flake enable them; a bare
`cargo install gronx --locked` does not. To get them from cargo:

```console
$ cargo install gronx --features completions,man --locked
```

Pre-generated scripts live in `completions/` and can be installed without those
features.

To install everything for your detected shell in one step:

```console
$ ./scripts/install-shell-support.sh            # completions + man, auto-detect
$ SHELL=zsh ./scripts/install-shell-support.sh  # a specific shell
$ ./scripts/install-shell-support.sh --man      # man page only
```

### Man page

`gronx --generate-man` emits a roff man page; install it system-wide with:

```console
$ gronx --generate-man | sudo tee /usr/share/man/man1/gronx.1
$ sudo mandb && man gronx
```

Or via the install script (`./scripts/install-shell-support.sh --man`), which
in user mode writes to `$XDG_DATA_HOME/man/man1/gronx.1`; in system mode
(`--system`, root) it uses the first absolute component of `MANPATH`
(or `/usr/share/man`).

### Wrapper scripts

`scripts/` contains small, dependency-light wrappers that compose `gronx` with
common Unix tools (`jq`, `python3`, `diff`). Copy them into your `PATH`
(e.g. `~/.local/bin`) or run them in place; every one has `--help`.

| Script | Purpose | Uses |
|--------|---------|------|
| `gronx-to-csv` | flatten JSON objects/arrays into CSV rows (`-a` for arrays of objects; union of columns across records) | `gronx` + `jq` |
| `gronx-to-yaml` | convert JSON into YAML (pretty `-p` flag) | `gronx` + `python3` + `pyyaml` |
| `gronx-to-toml` | convert JSON into TOML (unicode/emoji keys, empty arrays, clear errors) | `gronx` + `python3` (stdlib) |
| `gronx-diff` | semantic diff of two JSON documents | `gronx` + `diff` |
| `gronx-validate` | strict JSON syntax via `jq` (rejects trailing garbage and multiple documents) + optional JSON Schema via `--schema FILE` (any option order) | `jq` + optional `check-jsonschema` |
| `gronx-jq` | pipe `gronx` lines into `jq`, keeping paths | `jq` + `awk` |

Notes:

- `gronx-to-csv` does not rewrite cells; values starting with `=`, `+`, `-`,
  or `@` may be interpreted as formulas by spreadsheets — sanitize before
  opening untrusted CSV.
- The URL examples in these wrappers need `gronx` built with the `url` feature;
  otherwise read from a file or stdin.
- Wrappers print `--help` before resolving dependencies/options, so help is
  always available regardless of option order.

Examples:

```console
# CSV
$ cat data.json | gronx-to-csv

# YAML
$ cat data.json | gronx-to-yaml
$ cat data.json | gronx-to-yaml -p    # pretty, multi-line

# TOML
$ cat data.json | gronx-to-toml

# Semantic diff (same keys/values => no output, exit 0)
$ gronx-diff v1.json v2.json
$ diff -u <(gronx v1.json) <(gronx v2.json)

# Validate JSON syntax
$ gronx-validate data.json
# Validate against a JSON Schema (needs check-jsonschema)
$ gronx-validate --schema schema.json data.json

# Grep across flattened paths, then run jq on the values
$ gronx data.json | grep '.age' | gronx-jq 'select(.value > 18)'
```

> The wrapper scripts are intentionally standalone (bash + `jq`/`python3`), so
> they stay tiny and work with any `gronx` install — they are not compiled into
> the main binary, which keeps the core build at ~0.9 MiB.

---

## Contributing

Contributions are welcome! 🎉 See
[CONTRIBUTING.md](CONTRIBUTING.md) for the TDD/BDD workflow
(Red → Green → Refactor), Conventional Commits, and the `rustfmt`/`clippy`
gates. All behavior is specified as **Given/When/Then** scenarios in
`tests/cli.rs`.

```console
$ cargo fmt --check
$ cargo clippy --all-targets -- -D warnings
$ cargo test            # unit + integration + doctests
```

---

## License

MIT — see [LICENSE](LICENSE).
