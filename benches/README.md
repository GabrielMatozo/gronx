# Benchmarks

Comparative benchmark of `gronx` against the original `gron` (Go) and
`fastgron` (C++) on a realistic JSON workload (~64 MiB by default).

The workload is deterministic: an API-response-like document with 4M+
statements, nested objects, arrays, unicode, numbers, nulls, and quoted keys.
`benches/bench.py` reports median wall time and peak RSS (`os.wait4` rusage, so
no external `time` binary is needed).

```console
$ cargo build --release
$ python3 benches/bench.py --gron /path/to/gron --fastgron /path/to/fastgron
```

Options:

- `--size-mb N` — workload size in MiB (default 64; roadmap range 50–100).
- `--runs N` — timed runs per tool (default 3, median reported).
- `--workload FILE` — reuse an existing JSON file instead of generating one.
- `--gronx`, `--gron`, `--fastgron` — explicit binary paths; `gron` and
  `fastgron` are optional and auto-detected on `PATH`.
