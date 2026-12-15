# Contributing

Thank you for contributing to `grust`! 🎉

Please read this before opening an issue or PR. For higher-level docs, see the
[README](README.md).

## Getting Started

```console
$ git clone https://github.com/GabrielMatozo/grust
$ cd grust
$ cargo build --release
$ cargo test
```

Requirements:

- **Rust 1.85+** (stable, MSRV), pinned by `rust-version` in `Cargo.toml`.
- `rustfmt` and `clippy` (installed via `rustup component add rustfmt clippy`).

## How Changes Land

1. **Discuss** — open an issue (or comment on an existing one) for
   non-trivial features so the direction is agreed before code is written.
2. **Branch** — work on a short-lived branch, not `main`.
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
   - Exit codes match original gron; use `GrustError` with appropriate code.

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
- Doc comments (`///`) on all public items with doctests that compile and pass.
- Modules separated by concern (flatten / ungron / lexer / CLI).
- Prefer small, cohesive, verifiable changes over broad rewrites.

## Testing Requirements

- Unit tests in each module covering edge cases (empty, deep nesting, unicode, numbers).
- Doctests for every public function in `lib.rs`, `flatten.rs`, `ungron.rs`, `exec.rs`, `lexer.rs`, `token.rs`.
- Integration specs in `tests/cli.rs` for every flag, error code, and happy path.
- No external test deps; only `std::process::Command`.

## Security

- Never commit secrets, `.env`, keys, or tokens.
- Never print secrets to stdout/stderr.
- Use `GrustError` with clear messages; no panic in production paths.

## Release

```bash
cargo build --release
cargo test --release
# tag and publish
```

---

*Questions? Open an issue or PR.*