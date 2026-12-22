# Contributing

Thank you for contributing to `gronx`! 🎉

Please read this before opening an issue or PR. For higher-level docs, see the
[README](README.md).

## Getting Started

```console
$ git clone https://github.com/GabrielMatozo/gronx
$ cd gronx
$ cargo build --release
$ cargo test
```

Requirements:

- **Rust 1.85+** (stable, MSRV), pinned by `rust-version` in `Cargo.toml`.
- `rustfmt` and `clippy` (installed via `rustup component add rustfmt clippy`).

## How Changes Land

1. **Discuss** — open an issue (or comment on an existing one) for
   non-trivial features so the direction is agreed before code is written.
2. **Branch** — work on a short-lived branch, not `master` (the default branch).
3. **Test-first** — follow the [TDD/BDD workflow](#tdd--bdd-workflow).
4. **Open a PR** — reference the issue, keep the diff small and focused, and
   make sure all gates pass (see [Quality Gates](#quality-gates)).

## TDD / BDD Workflow

Every change follows **Red → Green → Refactor**:

1. **Red**: Write a failing BDD integration spec in `tests/cli.rs` using the naming convention:
   `given_<context>_when_<action>_then_<outcome>`.
   The scenario body should read as Given/When/Then:
   ```rust
   #[test]
   fn given_json_with_unicode_when_gronned_then_output_preserves_it() {
       // Given
       let input = r#"{"café":"naïve"}"#;
       // When
       let output = run_with_stdin(&[], input);
       // Then
       assert!(output.status.success());
       assert!(stdout_lines(&output).iter().any(|l| l.contains("café")));
   }
   ```

2. **Green**: Implement the minimal change in `src/` to make the test pass.
   - Keep modules cohesive: `flatten.rs`, `ungron.rs`, `lexer.rs`, `token.rs`, `identifier.rs`, `exec.rs`, `lib.rs`, `cli.rs`.
   - Use `Result` everywhere; no `unwrap`/`expect` in production code.
   - Exit codes match original gron; use `GronxError` with appropriate code.

3. **Refactor**: Clean up while keeping all tests green. Run the full suite:
   ```bash
   cargo test          # unit + integration + doctests
   cargo test --doc    # public API examples
   cargo fmt --check
   cargo clippy --all-targets -- -D warnings
   ```

## Commit Conventions

Use **Conventional Commits** (English, one-line when possible):
- `feat:` new user-facing feature
- `fix:` bug fix
- `test:` add or fix tests (including BDD specs)
- `docs:` documentation (README, doc comments)
- `refactor:` code change that does not alter behavior
- `chore:` build/tooling/deps
- `ci:` CI configuration

No `Co-Authored-By` lines.

## Quality Gates

Every PR must pass all of these before merge:

```console
$ cargo fmt --check
$ cargo clippy --all-targets -- -D warnings
$ cargo test           # unit + integration + doctests
$ cargo test --doc     # public API doctests
```

## Code Style

- Rust 2021 edition.
- `rustfmt` (stable) — `cargo fmt --check` must pass.
- `clippy` with `-D warnings` — must pass.
- Public APIs are documented with `///` doc comments (especially in `lib.rs`),
  and public API doctests must compile and pass.
- Modules separated by concern (flatten / ungron / lexer / CLI).
- Prefer small, cohesive, verifiable changes over broad rewrites.

## Testing Requirements

- Unit tests in each module covering edge cases (empty, deep nesting, unicode, numbers).
- Doctests for every public function in `lib.rs`, `flatten.rs`, `ungron.rs`, `exec.rs`, `lexer.rs`, `token.rs`.
- Integration specs in `tests/cli.rs` for every flag, error code, and happy path.
- No extra dev-dependencies; integration tests only use `std` (`std::process::Command`)
  plus the existing `serde_json` dependency for JSON assertions.

## Security

- Never commit secrets, `.env`, keys, or tokens.
- Never print secrets to stdout/stderr.
- Use `GronxError` with clear messages; no panic in production paths.

## Release

Maintainer-only. Follow this order (version tag first, publish second):

1. **Bump version** in `Cargo.toml` following semver, then update `Cargo.lock`
   (`cargo check` / `cargo build`) and commit.
2. **Run the quality gates** locally (same as CI and the release workflow's
   `quality` job):
   ```bash
   cargo fmt --check
   cargo clippy --all-targets -- -D warnings
   cargo test --all-targets
   cargo test --doc
   ```
3. **Tag and push the tag** — the tag runs the release workflow
   (`.github/workflows/release.yml`):
   ```bash
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```
   On tag push the workflow builds and uploads, for `x86_64-unknown-linux-musl`,
   `aarch64-unknown-linux-musl`, `x86_64-apple-darwin`,
   `aarch64-apple-darwin`, and `x86_64-pc-windows-msvc`:
   - default archives with `completions,man` (`gronx-vX.Y.Z-<target>.tar.gz` / `.zip`),
   - "all features" archives with `url,regex,completions,man`
     (`gronx-vX.Y.Z-<target>-with-url.tar.gz` / `.zip`),
   - `sha256sums.txt` covering both sets, signed with cosign keyless OIDC
     from the tag ref (`sha256sums.txt.sigstore.json`).

   It can be re-run manually with `workflow_dispatch` on a `v*` tag ref
   (`gh workflow run release.yml --ref vX.Y.Z -f tag=vX.Y.Z`); the existing
   release is reused and assets are re-uploaded.
4. **Publish to crates.io** after the tag/release is green:
   ```bash
   cargo publish
   ```
5. **Refresh packaging** (`scripts/update-packaging.sh X.Y.Z`) for the new tag
   and crate digests, regenerate `packaging/aur/.SRCINFO` with
   `makepkg --printsrcinfo > packaging/aur/.SRCINFO`, copy
   `packaging/homebrew/gronx.rb` to `Formula/gronx.rb` in the
   `GabrielMatozo/homebrew-gronx` tap, and commit/push both. `packaging/`
   and `flake.nix` are excluded from the published crate, so this step can
   happen after `cargo publish` without leaving stale files on crates.io.
6. **Smoke-check the release**: `gronx --version`, `gronx --generate-completion bash`,
   `cargo binstall gronx --no-compile` (or curl the rendered binstall URL),
   and `sha256sum -c sha256sums.txt`.
7. **Release notes**: keep installation instructions (`cargo install gronx --locked`,
   `cargo binstall gronx`, prebuilt asset table, crates.io link) in the GitHub
   Release body.

---

*Questions? Open an issue or PR.*