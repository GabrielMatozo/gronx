# grust

[![Build](https://img.shields.io/badge/build-passing-brightgreen)](#)
[![License](https://img.shields.io/badge/license-MIT-blue)](#)
[![Rust](https://img.shields.io/badge/rust-1.75+-orange)](#)

A Rust port of [gron](https://github.com/tomnomnom/gron) — transforms JSON (from a file or stdin) into discrete assignments to make it **greppable**, and can reconstruct JSON from those assignments (`ungron`).

```
$ echo '{"user":{"name":"Ada","tags":["lang","math"]}}' | grust
json = {};
json.user = {};
json.user.name = "Ada";
json.user.tags = [];
json.user.tags[0] = "lang";
json.user.tags[1] = "math";
```

Then grep for what you want and see the absolute path:

```
$ grust api.json | grep tags
json.user.tags = [];
json.user.tags[0] = "lang";
json.user.tags[1] = "math";
```

And turn the filtered lines back into JSON:

```
$ grust api.json | grep tags | grust --ungron
{
  "user": {
    "tags": [
      "lang",
      "math"
    ]
  }
}
```

## Installation

```bash
# From source
git clone https://github.com/yourname/grust
cd grust
cargo install --path .
```

The binary is named `grust`. Add an alias for ungron:

```bash
alias ungron="grust --ungron"
```

## Usage

```bash
# From a file
grust data.json

# From stdin
cat data.json | grust

# Or use '-' explicitly
grust - < data.json
```

## Flags

| Short | Long        | Description                                                    |
|-------|-------------|----------------------------------------------------------------|
| `-u`  | `--ungron`  | Reverse: turn assignments back into JSON                       |
| `-v`  | `--values`  | Print just the values (no keys, no quotes — like `jq -r`)      |
| `-c`  | `--colorize`| Force colorized output (default on TTY)                        |
| `-m`  | `--monochrome` | Disable colors (also via `NO_COLOR=1`)                       |
| `-s`  | `--stream`  | Treat each input line as a separate JSON object (`json[0]…`)   |
| `-j`  | `--json`    | Emit/consume the JSON-stream representation                    |
| `-n`  | `--no-sort` | Preserve JSON document order (faster, no lexicographic sort)   |
| `-e`  | `--exec CMD`| Run `CMD` for each output line, appending the line as arg      |
| `-h`  | `--help`    | Show help                                                      |
|       | `--version` | Print version                                                  |

**Flags not in original gron (grust extensions):** `-n` (alias for `--no-sort`), `-e`/`--exec`.

## Exit Codes (match original gron)

| Code | Meaning                          |
|------|----------------------------------|
| 0    | OK                               |
| 1    | Failed to open file              |
| 2    | Failed to read input             |
| 3    | Failed to form statements        |
| 4    | Reserved (URL fetch — not in grust) |
| 5    | Failed to parse statements       |
| 6    | Failed to encode JSON            |
| 7    | Failed to execute `--exec` cmd   |

## Robustness Limits

To avoid crashes (stack overflow) and memory exhaustion on hostile or
malformed input, ungron enforces two limits and reports them as clean
errors (exit code 5):

- **Maximum nesting depth: 512.** A statement deeper than 512 levels (e.g.
  `json[0][0]…[0] = 1;`) fails with a clean error instead of overflowing
  the stack. This comfortably exceeds real-world JSON nesting; the original
  Go gron crashes around ~900 levels.
- **Maximum array index: 1,000,000.** A statement like `json[100000000] = "x";`
  would try to allocate ~1.6 GB of memory; it is rejected immediately.
  Indexes that overflow a `usize` (e.g. `json[18446744073709551615] = "x";`)
  are also rejected cleanly.

Both limits are configurable at compile time via `MAX_UNGRON_DEPTH` and
`MAX_ARRAY_INDEX` in `src/ungron.rs`. On the flatten side, JSON parsing is
bounded by the same limits; the parse depth is capped by serde_json's
default (128), which is lower than the original Go gron (~10000) — see the
compatibility table.

## Examples

### Basic flatten (stdin)

```bash
$ echo '{"name":"Tom","likes":["code","cheese"]}' | grust
json = {};
json.likes = [];
json.likes[0] = "code";
json.likes[1] = "cheese";
json.name = "Tom";
```

### Grep + ungron round-trip

```bash
$ grust data.json | grep likes | grust --ungron
{
  "likes": [
    "code",
    "cheese"
  ]
}
```

### `--values` (raw scalars)

```bash
$ grust data.json | grust -v
Tom
code
cheese
```

### `--stream` (one JSON object per line)

```bash
$ echo -e '{"a":1}\n{"b":2}' | grust -s
json = [];
json[0] = {};
json[0].a = 1;
json[1] = {};
json[1].b = 2;
```

### `--json` (JSON stream representation)

```bash
$ echo '{"x":{"y":2}}' | grust --json
[[],{}]
[["x"],{}]
[["x","y"],2]
$ echo '{"x":{"y":2}}' | grust --json | grust --json --ungron
{
  "x": {
    "y": 2
  }
}
```

### `--no-sort` (preserve document order)

```bash
$ echo '{"zeta":1,"alpha":2}' | grust -n
json = {};
json.zeta = 1;
json.alpha = 2;
```

### Unicode / Emoji / big integers preserved

```bash
$ echo '{"café":"naïve","emoji":"🎉 ok","big":123456789012345678901234567890}' | grust
json = {};
json.big = 123456789012345678901234567890;
json.café = "naïve";
json.emoji = "🎉 ok";
$ echo '{"café":"naïve"}' | grust | grust -u
{
  "café": "naïve"
}
```

### Colors

- On a TTY: colorized by default (keys bold blue, strings yellow, numbers red, braces magenta, bool/null cyan).
- Piped: monochrome (no ANSI).
- Force color: `grust -c`.
- Force monochrome: `grust -m` or `NO_COLOR=1 grust`.

### `--exec` (run a command per line)

```bash
$ echo '{"a":1}' | grust -e 'echo LINE:'
LINE: json = {};
LINE: json.a = 1;
```

## Compatibility with original gron

| Feature / Flag                | gron (Go) | grust (Rust) | Notes |
|------------------------------|:---------:|:------------:|-------|
| Flatten JSON to assignments  | ✅        | ✅           | Same format: `json.key = "val";`, `json.arr[0] = ...` |
| `--ungron` / `-u`            | ✅        | ✅           | Round-trip works, array gaps padded with `null` |
| `--values` / `-v`            | ✅        | ✅           | Raw scalars, strings unquoted/unescaped |
| `--stream` / `-s`            | ✅        | ✅           | `json = [];` + `json[i]` prefix |
| `--json` / `-j`              | ✅        | ✅           | `[[path],value]` stream; `--json --ungron` reconstructs |
| `--colorize` / `-c`          | ✅        | ✅           | ANSI colors matching original palette |
| `--monochrome` / `-m`        | ✅        | ✅           | Also honors `NO_COLOR` |
| `--no-sort`                  | ✅        | ✅           | Original: random map order; grust: document order (deterministic) |
| `-n` short for `--no-sort`   | ❌        | ✅           | **grust extension** |
| `--exec` / `-e`              | ❌        | ✅           | **grust extension** |
| Flatten JSON parse depth     | ✅ (~10000) | ⚠️ (128) | serde_json caps nesting at 128; deeper documents fail with a clean "failed to form statements" error (no crash) |
| Ungron nesting depth         | ⚠️ (crashes ~900) | ✅ (512, clean) | grust fails with a clean error beyond 512 instead of overflowing |
| URL / HTTP input             | ✅        | ❌           | Use `curl … | grust` |
| `--insecure` / `-k`          | ✅        | ❌           | N/A (no URL support) |
| `--proxy` / `--noproxy`      | ✅        | ❌           | N/A |
| `--version`                  | ✅        | ✅           | |

## Testing — BDD Scenarios

All behavior is specified as **Given/When/Then** scenarios in [`tests/cli.rs`](tests/cli.rs). Example naming convention:

```
given_json_from_stdin_when_gronned_then_outputs_sorted_assignments
given_invalid_json_when_gronned_then_exits_nonzero_with_stderr
given_no_sort_flag_when_gronned_then_preserves_document_order
given_flattened_output_when_ungronned_then_reconstructs_original_json
given_grep_style_filtered_output_when_ungronned_then_reconstructs_filtered_json
given_json_flag_when_gronned_then_emits_json_stream
given_unicode_and_emoji_when_round_tripped_then_preserved_exactly
given_exec_flag_when_gronned_then_runs_command_for_each_line
```

Run the full suite:

```bash
cargo test        # unit + integration + doctests
cargo test --doc  # only doc-tests (public API examples)
```

### TDD/BDD Workflow

1. **Red**: Write a failing BDD integration spec in `tests/cli.rs` (Given/When/Then name).
2. **Green**: Implement minimal code in `src/` to make it pass.
3. **Refactor**: Clean up while keeping all tests green.
4. Unit tests and doctests accompany each module.

## Development

```bash
# Format check
cargo fmt --check

# Lint (clippy, deny warnings)
cargo clippy --all-targets -- -D warnings

# All tests
cargo test

# Release build
cargo build --release
```

## License

MIT License — see [LICENSE](LICENSE).