# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.4.5] - 2026-12-23

### Fixed
- **Ungron memory amplification.** A single array index is capped, but nesting
  multiplies it: `json[999999]` repeated 12 times peaked at ~1 GiB from ~200
  bytes of input, and 60 levels aborted on allocation failure. The builder now
  charges a document-wide cell budget (`MAX_UNGRON_CELLS`), so hostile nesting
  fails with a clean error instead of exhausting memory.
- **Silent value loss when descending into a scalar.** `json.a = 9;` followed by
  `json.a.b = 1;` silently dropped the `9`. Descending into an existing scalar
  is now a fatal "cannot merge" error (both key/index descent orders).
- **`-p` with a quoted key containing `]`.** gron emits `json["a]b"]` for such
  a key, but the query parser split at the first `]`. It now skips `]` inside a
  JSON string.
- **`-p` and an overflowing array index.** A numeric key too large for `usize`
  collapsed to index `0`, so `-p .[0]` matched it. It now never matches, and
  an oversized `-p` index is rejected.
- **Trailing garbage after a value is now rejected.** `json.a = true false;`,
  `json.a = true json.b = 2;`, and `json.a = 1;;` were silently dropped after
  the first value; the lexer now reports them as invalid. A line ending in a
  value without the optional `;` is still accepted (matching `-v`).
- **`matches_stream` cloned the path for every statement** to drop the leading
  stream index; it now matches on slices.

### Changed
- Removed the redundant `homepage` manifest field (same URL as `repository`).

## [0.4.4] - 2026-12-22

### Fixed
- **Streaming flatten: forged arbitrary-precision numbers.** With
  `arbitrary_precision`, serde_json represents a number as a one-entry map
  keyed by a private name. The streamed flatten trusted that shape, so an input
  object using that key could inject a fake statement (`json.evil = true`) or an
  invalid number (`1x`) into the output with exit 0. It now accepts the shape
  only when the payload is a valid JSON number with no sibling fields.
- **`--exec` no longer inherits stdin.** A child that read stdin could consume
  gronx's own input (e.g. `--stream --exec 'sh -c "cat"'` broke the stream).
- **`install-shell-support.sh`**: portable fallback when `install(1)` lacks
  `-D` (BSD/macOS), no longer defeated by `set -o pipefail`, and a duplicated
  `install_man` definition removed.
- **`gronx-validate`** accepts `-` as the data file (stdin), matching its help.
- **Help example**: `--values` is shown in a pipeline, since it reads gron
  statements, not JSON.

### Changed
- **MSRV is now 1.88** (the dependency graph already required it in
  `--all-features` builds).
- **CI corpus**: `number_lexemes.json` is compared semantically with gron
  (gronx normalizes the exponent lexeme by design); other files stay
  byte-identical.
- **Completions and man page** are generated for the default `completions,man`
  feature set, matching the published archives.
- **Windows tests**: `--exec` tests that depend on `sh` are Unix-only.
- **URL errors** redact `user:password@` userinfo before echoing the URL.

## [0.4.3] - 2026-12-22

### Changed
- **Flatten input is streamed.** The CLI no longer parses the whole document
  into a `serde_json::Value` before flattening: `gronx::stream::flatten_str`
  drives the `serde_json` token stream, so peak memory no longer scales with
  the whole document. A 1M-item array now peaks at ~13 MiB (was ~640 MiB). A
  validation pass runs first, so invalid input still produces no partial
  output. Each object is buffered as its own entries (values kept as borrowed
  `RawValue`) to preserve duplicate-key/ordering semantics, never the whole
  document. `parse_first_value`/`visit` remain for API compatibility.

## [0.4.2] - 2026-12-22

### Added
- **`-p`/`--path` matcher is now iterative with a segment cap.** Deep path
  queries no longer recurse and overflow the stack; path selection is bounded
  by a query-length limit and fails cleanly.
- **`--stream`, `--values`, and `--ungron` accept URL input** (behind the
  `url` feature), matching `gronx https://…`.
- **`gronx-validate --schema FILE`** now accepts the schema before/after the
  data argument (any option order) and validates a single JSON document.
- **`scripts/install-shell-support.sh --all`** installs completions and the man
  page in one step; flags can be combined in any order, conflicting
  `--man`/`--completions` are rejected; `MANPATH` is considered only in
  system mode (first absolute component).
- **`gronx --exec` `{}` placeholder** — when `CMD` contains `{}` the line is
  substituted in place; otherwise the line is appended as an argument.

### Fixed
- **SSRF hardening:** the URL guard now revalidates the resolved address on
  **every redirect hop** (not just the first), rejects non-http(s) redirects
  and https→http downgrades, and blocks a broad set of private/reserved
  ranges — IPv4 (`10/8`, `172.16/12`, `192.168/16`, `127/8`, `169.254/16`,
  `100.64/10`, `0/8`, `192.0.0/24`, `192.0.2/24`, `198.18/15`,
  `198.51.100/24`, `203.0.113/24`, multicast `224/4`, `240/4`), IPv6 (`::1`,
  `::`, `fc00::/7`, `fe80::/10`, `fec0::/10`, `ff00::/8`, `2001:db8::/32`),
  and IPv4-mapped IPv6 (`::ffff:0:0/96`, checked with the IPv4 rules). A
  malicious DNS-rebinding / TOCTOU gap from `ureq` 2.x remains documented as a
  known limitation.
- **Input size cap:** file and stdin input is bounded to **128 MiB**;
  oversized input fails cleanly instead of buffering unbounded data.
- **`-E`/`--regex` gating:** the flag is now hidden from `--help`, the man
  page, and shell completions unless the `regex` feature is enabled. Default
  builds and archives no longer advertise `-E`.
- **`--values` line validation:** each input line is validated; malformed
  lines fail cleanly. `-p`/`-F`/`-E` are accepted; `-p` filters statements by
  path before values are extracted, `-F`/`-E` match decoded values.
- **`gronx-validate` strict jq:** trailing garbage and multiple JSON documents
  are rejected (exactly one document accepted).
- **`gronx-to-toml`:** arrays mixing objects and scalars are rejected with
  exit 3; heterogeneous scalar arrays (TOML 1.0) are accepted; unicode/emoji
  keys/values and empty arrays are valid; invalid input reports a clear error
  instead of a Python traceback.
- **`gronx-to-csv`:** `[]` and `[{}]` produce empty output; heterogeneous `-a`
  records are projected onto the union of keys (missing keys become empty
  fields); parse/validation errors are reported cleanly. Values starting with
  `=`, `+`, `-`, or `@` may be interpreted as formulas by spreadsheets — the
  script does not sanitize.
- **`gronx-to-yaml`:** now requires `python3` + `pyyaml` only (no `jq @yaml`
  dependency).
- **Wrapper scripts:** print `--help` before resolving dependencies/options,
  so help is always available regardless of argument order.
- **`update-packaging.sh`:** validates the version format and resets the Arch
  `pkgrel`.
- **`cargo binstall`:** on glibc Linux (`x86_64`/`aarch64`) the `gnu` target is
  overridden to the static `musl` release asset.
- **Release workflow:** top-level `permissions: contents: read`, all checkouts
  use `persist-credentials: false`, the `create-release` job validates the tag
  (ref is a tag matching `^vX.Y.Z`) and uses `--verify-tag`, the checksum job
  lists the exact 10 archives and fails if any is missing, and `cosign
  verify-blob` runs **before** upload with the exact tag as certificate
  identity.
- **CI:** the compatibility corpus verifies the upstream `gron` tarball against
  a pinned SHA-256 before extraction.
- **Docs:** README size/robustness/compatibility sections corrected
  (prebuilt musl ~1.2 MiB, compressed archives ~0.6/2.0 MiB, per-hop SSRF
  revalidation, no absolute "must not crash" claim).
- **`--exec` rejects unclosed quotes and a trailing backslash** instead of
  silently swallowing the rest of the command and running something else.
- **Metadata and CI:** `homepage` added; third keyword and extra categories for
  crates.io; `SECURITY.md`; Dependabot for Cargo and GitHub Actions; CI jobs for
  line coverage (`cargo llvm-cov`), `cargo audit`, MSRV with all features, and a
  drift check that regenerates completions/man and fails if they differ.
- **Corpus:** new fixtures for duplicate keys, number lexemes (`1E5`, `1e+5`,
  `-0`, big integers), reserved-word/unquoted keys, and wide-object ordering.

## [0.4.1] - 2026-12-20

### Fixed
- **`cargo binstall gronx` works again:** the `pkg-url` template rendered
  `.tgz` instead of the published `.tar.gz` assets (404 on Linux/macOS).
- **Wrapper scripts**: `gronx-to-csv` now accepts JSON on stdin or as a file
  argument, emits the `-a` header once, quotes fields as CSV, and JSON-encodes
  nested values instead of failing; `gronx-to-toml` keeps the full key prefix
  for nested tables; `gronx-jq` splits `path = value;` on
  the first ` = ` only, so values or keys containing ` = ` parse correctly.
- **`filter` feature alias** now actually enables regex support
  (`filter = ["regex"]`) instead of compiling an unused dependency.
- **Release archives** are built with `completions,man` (both default and
  `-with-url` variants), matching the shipped completion scripts and man page;
  AUR, Homebrew, and Nix package builds enable the same features.
- **Release workflow**: `-with-url` archives and checksums are built on tag
  push too (no manual `workflow_dispatch` needed); checksum signing only runs
  when both archive sets succeed; third-party actions are pinned by commit SHA.
- `make man/gronx.1` no longer hides `cargo build` errors. *(Note: the 0.4.1
  default build's `--help` still advertised flags that need optional features;
  that gating landed in 0.4.2. Tag `v0.4.1` also ships pre-refresh packaging
  metadata (0.4.0); it is superseded by 0.4.2 and the tag is not moved.)*
- **Packaging sources are excluded from the published crate** (`packaging/`,
  `flake.nix`), so a crates.io release can never ship stale version/hash
  metadata for package managers.

## [0.4.0] - 2026-12-20

### Added
- **Streaming library API** `gron_each_line`: parses, filters, and emits each
  gron statement through a callback with a reusable scratch buffer. The CLI now
  renders output through this path, so flattening no longer builds a full
  `Vec<String>` of statements first. Statements are visited in output order
  (natural-sorted or document order) without a separate sort step.
- **Comparative benchmark** (`benches/bench.py`, `benches/README.md`): a
  deterministic ~64 MiB API-like workload timed against upstream `gron` and
  `fastgron`, reporting median wall time and peak RSS. Results are in the
  README.
- **Compatibility corpus** (`tests/corpus/`, `scripts/check-corpus.sh`, CI
  `compat-corpus` job): 13 varied JSON documents checked for byte-identical
  output against upstream `gron` v0.7.1 plus an `--ungron` round-trip.
- **Distribution packaging**: Homebrew formula (`packaging/homebrew/gronx.rb`),
  AUR `PKGBUILD` (`packaging/aur/PKGBUILD`), Nix flake (`flake.nix`), and
  `scripts/update-packaging.sh` to bump versions and SHA-256 digests after a
  release.
- **Release checksums and signatures:** the release workflow now generates
  `sha256sums.txt` for all archives and signs it with cosign keyless OIDC
  (`sha256sums.txt.sigstore.json`). `workflow_dispatch` accepts a `tag` input
  to rebuild assets and attach checksums/signatures to an existing release.

### Changed
- **Lower flatten memory and allocations:** `flatten` now exposes a `visit`
  API that walks the value in final order, reuses a scratch buffer, and writes
  rendered lines directly; `-F`/`-E` filters and `--exec` consume borrowed
  lines instead of owned strings. `write_number` and `write_quoted` avoid
  intermediate allocations.
- `--stream` and `--exec` take `&str` lines through the internal streaming
  pipeline.

### Fixed
- **Unicode identifier matching now follows gron exactly:** secondary
  identifier runes accept Unicode `Mn`/`Mc` combining marks, `Nd` digits, and
  `Pc` connector punctuation (`unicode-ident`). Keys such as `e\u{301}` are
  emitted as bare identifiers instead of bracket notation.

## [0.3.2] - 2026-12-19

### Added
- **URL security hardening** (behind `url` feature):
  - **Request timeout** (15 s) so a stalled server cannot hang the process.
  - **Redirect limit** (5) — a redirect loop fails cleanly instead of spinning.
  - **SSRF protection:** private/loopback/reserved IP ranges are resolved and
    rejected before the request is made (`10/8`, `127/8`, `172.16/12`,
    `192.168/16`, `169.254/16`, `::1`, `fe80::/10`, IPv6 ULA `fc00::/7`,
    IPv4-mapped IPv6, and unspecified `0.0.0.0`/`::`).
  - **Total body cap** (10 MiB) alongside the existing 1 MiB per-line limit.
- **`MAX_DEPTH` guard in flatten** (512): deeply nested JSON now fails with a
  clean error instead of exhausting the stack.
- **Integration tests** for URL SSRF blocking and invalid-URL handling.

### Changed
- **Clippy pedantic clean:** 101 warnings removed. `#[must_use]` on pure
  functions, `# Errors`/`# Panics` doc sections across the public API,
  `let...else` refactors, `format!` string interpolation, and duplicate match
  arms merged.
- **Exit-code constants** (`EXIT_*`) are now `i32`, matching `std::process`
  directly and removing unsafe `u32 as i32` casts.

### Fixed
- **Doctest coverage restored** — `gron_stream_reader`, `gron_values_reader`,
  and `ungron_reader` examples now match the current signatures and behavior.

## [0.3.1] - 2026-12-17

### Added
- **Shell completions:** `--generate-completion <shell>` (bash, zsh, fish,
  powershell, elvish) generates a completion script at runtime, behind the
  `completions` cargo feature. Pre-generated scripts are shipped in
  `completions/`.
- **Man page:** `--generate-man` emits a roff man page behind the `man` cargo
  feature; `scripts/install-shell-support.sh --man` installs it to the correct
  man dir.
- **Wrapper scripts** in `scripts/` (standalone, not compiled into the binary):
  - `gronx-to-csv` — flatten JSON into CSV rows.
  - `gronx-to-yaml` — convert JSON into YAML (jq `@yaml` or python3 `yaml`).
  - `gronx-to-toml` — convert JSON into TOML (python3, no external deps).
  - `gronx-diff` — semantic diff of two JSON documents via `diff -u`.
  - `gronx-validate` — validate JSON syntax or a JSON Schema.
  - `gronx-jq` — pipe `gronx` lines into `jq`, keeping the absolute path.
  - `scripts/install-shell-support.sh` — install completions and the man page.

### Changed
- **README:** new "Extensions & Integrations" section documenting completions,
  the man page, and every wrapper script.
- **Default binary size:** unchanged (~900 KiB); completions/man/wrappers live
  in separate files, not compiled into the binary.

### Fixed
- None (no behavior regressions vs 0.3.0).

## [0.3.0] - 2026-12-17

### Added
- **URL input:** `gronx https://api.example.com/data.json` fetches a JSON
  document over HTTP(S) directly (mirrors `gron`/`fastgron`). Uses `ureq`
  (blocking, rustls TLS); the response body is read with the same bounded 1 MiB
  per-line limit as files/stdin, so oversized or hostile responses fail with
  exit code 4 (`EXIT_FETCH_URL`) instead of exhausting memory. **Feature-gated behind `url` cargo feature** (not enabled by default).
- **Path queries (`-p`/`--path PATH`):** keep only the subtree at `PATH`
  (e.g. `.user.name`, `.items[0].id`, `..` for any depth). Paired with
  `--ungron` it extracts a JSON slice. *(gronx extension)*
- **Built-in filtering (`-F FIXED` / `-E REGEX`):** keep only statements whose
  value contains a fixed string or matches a regular expression, applied after
  flattening and before output. **`-E`/`--regex` is feature-gated behind `regex` cargo feature**; `-F`/`--filter` (fixed string) and `-p`/`--path` are available in the default build.
- New `filter` and `fetch` library modules and `gron_with_filter` API; new
  `Filter` type re-exported from the crate root.

### Changed
- **Dependencies:** `ureq` (HTTP, TLS via rustls/ring) and `regex` are now **optional dependencies** behind the `url` and `regex` features respectively.
- **Default binary size:** The default build (no features) is **~900 KiB** stripped, matching the v0.2.1 size (~881 KiB) before URL support was added.
- **Optional feature binary sizes:**
  - `regex`: ~2.3 MiB (adds `-E`/`--regex` via `regex` crate)
  - `url`: ~2.6 MiB (adds URL input via `ureq` + `rustls`/`ring`)
  - `url,regex`: ~4.0 MiB (all optional features, matches pre-feature-gate v0.3.0)
- **README / CLI help:** documented URL input, `-p`/`-F`/`-E`, feature flags, and the now-used exit code 4 (URL fetch).
- **CI:** quality gate runs tests with both default features and `--all-features`; release workflow builds default-features binary by default, with an optional `with-url` artifact for `--features url,regex`.

### Fixed
- None (no behavior regressions vs 0.2.1).

## [0.2.1] - 2026-12-17

### Fixed
- **MAJOR:** `ungron` null overwrite regression introduced in v0.2.0. When an array element was already defined (e.g., `json.a[0] = 1`), a subsequent `json.a[0] = null` incorrectly overwrote it with `null`. Now gron semantics are restored: `null` only fills empty array slots, never clobbers existing values. Objects keep "last wins" semantics (unchanged).
- `gron_values_reader` now validates number tokens and rejects invalid numbers (e.g., `1x`) instead of emitting them verbatim.

### Changed
- `flatten::less` now delegates to `cmp_statements` for consistent numeric key comparison without `i64` overflow risk.
- `read_line_limited` uses `std::mem::take` instead of `clone` to avoid unnecessary buffer allocation.
- Lexer now uses `char::is_ascii_digit` for numeric keys, rejecting non-ASCII Unicode numerals (e.g., Arabic-Indic, fullwidth digits).

## [0.2.0] - 2026-12-16

### Added
- `#![forbid(unsafe_code)]` crate-wide safety guarantee in `gronx`.
- Streaming reader APIs (`gron_stream_reader`, `gron_values_reader`, `ungron_reader`)
  and `UngronBuilder` for incremental `O(N)` processing.
- `ExecCommand` pre-parsed command runner for streaming `--exec` execution.
- `[package.metadata.binstall]` metadata in `Cargo.toml` for direct
  `cargo binstall gronx` prebuilt binary installation.
- `Benchmarks` section and updated `Robustness Limits` in `README.md`.
- Derived `Default`, `PartialEq`, `Eq` on `Config`, and `Clone`, `PartialEq`, `Eq`
  on `UngronError` and `GronxError`.

### Changed
- **Performance (`--ungron`):** Replaced `O(N^2)` intermediate `Value` tree allocation
  and recursive cloning with `UngronBuilder` + `insert_path` + in-place merging
  (`1,000,000` elements now ungron in ~354 ms at ~107 MiB peak RSS instead of
  exhausting system memory).
- **Streaming (`--stream`, `--values`, `--ungron`):** CLI now reads line by line
  via `BufRead` with bounded 1 MiB line reads instead of buffering all of stdin up
  front; `--stream` flushes each output batch immediately before EOF.
- **Lexer (`src/lexer.rs`):** Eliminated per-line `Vec<char>` allocation by slicing
  `&str` directly; added horizontal tab (`\t`) whitespace handling around `=` / `;`.
- **Sorting (`src/lib.rs`):** Replaced per-sort `HashMap<String, i64>` allocation with
  zero-allocation numeric key comparison (`cmp_numeric_key`) that also works past
  `i64::MAX`, fixed prefix antisymmetry, and switched float comparisons to
  `f64::total_cmp`.
- **Release profile (`Cargo.toml`):** Enabled `codegen-units = 1` and `strip = true`
  (~881 KiB stripped Linux release binary), removed redundant `package.homepage`,
  and excluded `.github/` + `assets/` from published crates.io archives.

### Fixed
- Lexer now strictly validates boolean/null/empty-container literals and unclosed
  strings instead of mis-tokenizing typos like `tree` or `faaa` as `true`/`false`.
- Made `cli::tests::color_enabled_defaults_to_tty_and_no_color` deterministic under
  interactive TTYs/PTYs.
- Fixed potential 2-pipe deadlock in integration test helper `run_with_stdin`.
- Avoided full-buffer reallocation when stripping UTF-8 BOM in `read_input`.

## [0.1.0] - 2026-12-15

### Added
- Initial release of `gronx` (Rust port of `tomnomnom/gron`) with CLI and library
  APIs: flatten, `--ungron`, `--values`, `--stream`, `--json`, `--colorize`,
  `--monochrome` (`NO_COLOR`), `-n`/`--no-sort`, and `--exec`.
- Robustness limits (`MAX_UNGRON_DEPTH = 512`, `MAX_ARRAY_INDEX = 1_000_000`,
  `MAX_LINE_BYTES = 1 MiB`) and GitHub Actions CI + cross-platform release workflows.
