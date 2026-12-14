<p align="center">
  <pre align="center">
    ______ _____  _    _ ______ _____
   / __ \  |  | | |  | |  __  |  _  |
  | /  \ |  |  | | |  | |  |  | |_| |
  | |    |  |  | | |/\| |  |  |     |
  | \__/\|  |  | \  /\  /  |  |  | | |
   \____/\___|__/ \/  \/ \__|_/  |_| |_
  </pre>
  <!-- Add logo here once generated: <img src="assets/grust-logo.<ext>" width="400" alt="grust" /> -->
</p>

<p align="center">
  <a href="https://crates.io/crates/grust"><img src="https://img.shields.io/crates/v/grust?style=flat-square" alt="Crates.io version" /></a>
  <a href="https://github.com/yourname/grust/actions"><img src="https://img.shields.io/github/actions/workflow/status/yourname/grust/ci.yml?style=flat-square&label=CI&logo=github" alt="CI status" /></a>
  <img src="https://img.shields.io/crates/l/grust?style=flat-square&color=blue" alt="License" />
  <img src="https://img.shields.io/badge/MSRV-1.75%2B-orange?style=flat-square" alt="MSRV" />
</p>

<p align="center">
  <strong>Make JSON greppable.</strong> 🚀
</p>

<p align="center">
  <a href="#quick-start">Quick Start</a> ·
  <a href="#installation">Installation</a> ·
  <a href="#features">Features</a> ·
  <a href="#compatibility-with-gron">Compatibility</a> ·
  <a href="#robustness-limits">Robustness</a> ·
  <a href="#contributing">Contributing</a>
</p>

`grust` is a fast, dependency-light Rust port of
[`gron`](https://github.com/tomnomnom/gron) (14.5k★). It flattens a JSON
document into discrete, line-oriented assignments — so you can `grep` it,
slice it with `sed`/`awk`, and pipe it into your normal Unix toolbox. Then
`--ungron` reconstructs the original JSON from whatever lines you kept.

```console
$ echo '{"user":{"name":"Ada","likes":["code","math"]}}' | grust
json = {};
json.user = {};
json.user.name = "Ada";
json.user.likes = [];
json.user.likes[0] = "code";
json.user.likes[1] = "math";
```

```
$ grust api.json | grep likes | grust --ungron
{
  "likes": [
    "code",
    "math"
  ]
}
```

> **Why grust?** Pure-Rust, single static binary, no runtime. Deterministic
> output (document order / lexicographic, your choice). Adds `--exec`,
> `-n`/`--no-sort`, and hard robustness limits so hostile JSON fails cleanly
> instead of crashing. Same output format as gron, so it drops into your
> existing grep pipelines.

---

## Quick Start

Feed `grust` JSON from a file or stdin; it prints one assignment per line:

```console
$ echo '{"user":{"name":"Ada","tags":["lang","math"]}}' | grust
json = {};
json.user = {};
json.user.name = "Ada";
json.user.tags = [];
json.user.tags[0] = "lang";
json.user.tags[1] = "math";
```

Grep for what you care about and read the absolute path:

```console
$ echo '{"user":{"name":"Ada","tags":["lang","math"]}}' | grust | grep tags
json.user.tags = [];
json.user.tags[0] = "lang";
json.user.tags[1] = "math";
```

Rebuild JSON from the surviving lines:

```console
$ echo '{"user":{"name":"Ada","tags":["lang","math"]}}' | grust | grep tags | grust --ungron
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
$ echo '{"name":"Tom","likes":["code","cheese"]}' | grust | grust --values
Tom
code
cheese
```

---

## Installation

### From source (recommended)

```console
$ cargo install grust --locked
```

Or build from a checkout:

```console
$ git clone https://github.com/yourname/grust
$ cd grust
$ cargo install --path . --locked
```

The binary is named `grust`. For convenience, alias the reverse direction:

```bash
alias ungron="grust --ungron"
```

<details>
<summary>Package managers (coming soon)</summary>

Packages for the following ecosystems are planned and will be linked here as
they become available:

| Ecosystem | Status |
| --------- | ------ |
| Homebrew / Linuxbrew | 🚧 planned |
| cargo-binstall | ✅ works today: `cargo binstall grust` |
| Nix / nixpkgs | 🚧 planned |
| Arch (AUR) | 🚧 planned |
| Prebuilt binaries | 🚧 planned (see Releases) |

</details>

### Minimum supported Rust version

`grust` builds on **Rust 1.75+**.

---

## Features

- ⚡ **Greppable JSON** — every value becomes a `path = value;` line with the
  absolute path, so `grep`, `sed`, `awk`, and `cut` just work.
- 🔄 **`--ungron`** — rebuild JSON from a (possibly filtered) set of lines.
  Array gaps are padded with `null`.
- 🏷 **`--values`** — print only the raw scalar values, unquoted/unescaped,
  like `jq -r`.
- 🎞 **`--stream`** — one JSON object per input line, prefixed `json[0]`,
  `json[1]`, … (handles NDJSON).
- 🧩 **`--json`** — emit/consume the `[[path], value]` JSON-stream form; pairs
  with `--ungron`.
- 🎨 **Colorized output** on a TTY by default (gron's palette); `-c` to force,
  `-m` or `NO_COLOR=1` to disable. ANSI-free when piped.
- 🚀 **Deterministic** — lexicographic sort by default, or preserve document
  order with `-n`/`--no-sort`.
- 🎬 **`--exec CMD`** — run a command for each output line, appending the line
  as an argument (`-e`). *(grust extension)*
- 🛡 **Robust by design** — depth/index limits return clean errors instead of
  stack-overflowing or exhausting memory. See [Robustness Limits](#robustness-limits).
- 🌍 **Unicode-safe** — emoji, accented keys, and arbitrary-precision integers
  round-trip exactly.

---

## Usage

```console
# From a file
$ grust data.json

# From stdin (explicit or implicit)
$ cat data.json | grust
$ grust - < data.json

# Preserve document order
$ grust --no-sort data.json

# Run a command per line
$ grust data.json --exec 'echo LINE:'
```

### Flags

| Short | Long          | Description                                                     |
|-------|---------------|-----------------------------------------------------------------|
| `-u`  | `--ungron`    | Reverse: turn assignments back into JSON                        |
| `-v`  | `--values`    | Print just the values (no keys, no quotes — like `jq -r`)       |
| `-c`  | `--colorize`  | Force colorized output (default on TTY)                         |
| `-m`  | `--monochrome`| Disable colors (also honored via `NO_COLOR=1`)                  |
| `-s`  | `--stream`    | Treat each input line as a separate JSON object (`json[0]…`)    |
| `-j`  | `--json`      | Emit/consume the JSON-stream representation                     |
| `-n`  | `--no-sort`   | Preserve JSON document order (faster, no sort)  *(extension)*   |
| `-e`  | `--exec CMD`  | Run `CMD` for each line, appending the line as arg  *(extension)*|
| `-h`  | `--help`      | Show help                                                       |
|       | `--version`   | Print version                                                   |

### Exit codes

| Code | Meaning                      |
|------|------------------------------|
| 0    | OK                           |
| 1    | Failed to open file          |
| 3    | Failed to form statements (invalid JSON) |
| 5    | Robustness limit exceeded (depth / array index) |
| 7    | `--exec` command failed      |

*(Codes 2, 4 and 6 are reserved to match the original gron's numbering; see
the compatibility table.)*

---

## Compatibility with original gron

| Feature / Flag            | gron (Go) | grust (Rust) | Notes |
|---------------------------|:---------:|:------------:|-------|
| Flatten JSON → assignments | ✅ | ✅ | Same format: `json.key = "val";`, `json.arr[0] = …` |
| `--ungron` / `-u`         | ✅ | ✅ | Round-trip works; array gaps padded with `null` |
| `--values` / `-v`         | ✅ | ✅ | Raw scalars, strings unquoted/unescaped |
| `--stream` / `-s`         | ✅ | ✅ | `json = [];` + `json[i]` prefix |
| `--json` / `-j`           | ✅ | ✅ | `[[path], value]` stream; `--json --ungron` reconstructs |
| `--colorize` / `-c`       | ✅ | ✅ | ANSI palette matching the original |
| `--monochrome` / `-m`     | ✅ | ✅ | Also honors `NO_COLOR` |
| `--no-sort`               | ✅ | ✅ | gron: random map order; grust: document order (deterministic) |
| `-n` short for `--no-sort`| ❌ | ✅ | **grust extension** |
| `--exec` / `-e`           | ❌ | ✅ | **grust extension** |
| Flatten JSON parse depth  | ✅ (~10000) | ⚠️ (128) | serde_json caps nesting at 128; deeper → clean error, no crash |
| Ungron nesting depth      | ⚠️ (crashes ~900) | ✅ (512, clean) | grust errors cleanly past 512 |
| URL / HTTP input          | ✅ | ❌ | Use `curl … | grust` |
| `--insecure` / `-k`       | ✅ | ❌ | N/A (no URL support) |
| `--proxy` / `--noproxy`   | ✅ | ❌ | N/A |

---

## Robustness Limits

Hostile or malformed input must not crash the process. `ungron` enforces two
limits and reports them as **clean errors with exit code 5**:

- **Max nesting depth: 512.** A statement deeper than 512 levels (e.g.
  `json[0][0]…[0] = 1;`) fails cleanly instead of overflowing the stack.
  This comfortably exceeds real-world JSON; the Go gron crashes around
  ~900 levels.
- **Max array index: 1,000,000.** A statement like `json[100000000] = "x";`
  would try to allocate ~1.6 GB; it is rejected immediately. Indexes that
  overflow `usize` are also rejected cleanly.

Both are configurable at compile time via `MAX_UNGRON_DEPTH` and
`MAX_ARRAY_INDEX` in `src/ungron.rs`. On the flatten side, JSON parse depth
is bounded by serde_json's default (128) — lower than gron's, but always a
clean error, never a crash.

---

## Configuration

`grust` is intentionally zero-config — no config files, no environment
files to load. Behavior is controlled entirely by flags:

- **Color**: on a TTY by default; disable with `-m` or `NO_COLOR=1`.
- **Order**: lexicographic by default; `-n`/`--no-sort` for document order.
- **Output form**: plain assignments, `--json` stream, or `--values`.

For persistent aliases, add them to your shell rc:

```bash
alias ungron='grust --ungron'
alias gj='grust --json'
alias gn='grust --no-sort'
```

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
