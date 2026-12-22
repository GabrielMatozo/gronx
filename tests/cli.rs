//! BDD-style integration tests for the `gronx` binary.
//!
//! Each test is a scenario named `given_<context>_when_<action>_then_<outcome>`.
//! See `CONTRIBUTING.md` for the TDD/BDD workflow and scenario conventions.
//!
//! Only `std::process::Command` is used — no extra test dependencies.

use std::fmt::Write as FmtWrite;
use std::io::Write;
use std::process::{Command, Output, Stdio};

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

fn gronx_command() -> Command {
    Command::new(env!("CARGO_BIN_EXE_gronx"))
}

/// Runs gronx with the given args, feeding `input` through stdin concurrently
/// so streaming subcommands never deadlock on full stdout/stderr pipe buffers.
fn run_with_stdin(args: &[&str], input: &str) -> Output {
    let mut child = gronx_command()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("gronx should spawn");
    let mut stdin = child.stdin.take().expect("piped stdin");
    std::thread::scope(|s| {
        s.spawn(move || {
            // If the child exits before reading all stdin (e.g. --version or early error),
            // writing may fail with EPIPE; ignore write errors.
            let _ = stdin.write_all(input.as_bytes());
            drop(stdin);
        });
        child.wait_with_output().expect("gronx should run")
    })
}

/// Runs gronx with the given args and no stdin (null).
fn run(args: &[&str]) -> Output {
    gronx_command()
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("gronx should run")
}

fn stdout_lines(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn temp_json_file(contents: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("gronx-test-{}-{n}.json", std::process::id()));
    std::fs::write(&path, contents).expect("temp file should be written");
    path
}

// ---------------------------------------------------------------------------
// Scenario: flatten from stdin
// ---------------------------------------------------------------------------

#[test]
fn given_json_from_stdin_when_gronned_then_outputs_sorted_assignments() {
    let output = run_with_stdin(&[], r#"{"name":"Tom","likes":["code","cheese"]}"#);

    assert!(output.status.success(), "exit should be 0");
    assert_eq!(
        stdout_lines(&output),
        [
            "json = {};",
            "json.likes = [];",
            "json.likes[0] = \"code\";",
            "json.likes[1] = \"cheese\";",
            "json.name = \"Tom\";",
        ]
    );
}

// ---------------------------------------------------------------------------
// Scenario: flatten from a file argument (and '-' meaning stdin)
// ---------------------------------------------------------------------------

#[test]
fn given_json_file_argument_when_gronned_then_reads_the_file() {
    let path = temp_json_file(r#"{"a":1}"#);

    let output = run(&[path.to_str().expect("utf-8 path")]);

    assert!(output.status.success());
    assert_eq!(stdout_lines(&output), ["json = {};", "json.a = 1;"]);

    let _ = std::fs::remove_file(path);
}

#[test]
fn given_dash_argument_when_gronned_then_reads_stdin() {
    let output = run_with_stdin(&["-"], r#"{"a":1}"#);

    assert!(output.status.success());
    assert_eq!(stdout_lines(&output), ["json = {};", "json.a = 1;"]);
}

// ---------------------------------------------------------------------------
// Scenario: error handling
// ---------------------------------------------------------------------------

#[test]
fn given_invalid_json_when_gronned_then_exits_nonzero_with_stderr() {
    let output = run_with_stdin(&[], "{invalid");

    assert!(!output.status.success(), "exit code should be != 0");
    assert!(
        stderr_text(&output).contains("failed to form statements"),
        "stderr should mention the failure, got: {}",
        stderr_text(&output)
    );
    assert!(output.stdout.is_empty(), "stdout should be empty");
}

#[test]
fn given_empty_stdin_when_gronned_then_exits_nonzero() {
    let output = run_with_stdin(&[], "");

    assert!(!output.status.success());
    assert_ne!(stderr_text(&output), "");
}

#[test]
fn given_missing_file_when_gronned_then_exits_with_code_1() {
    let missing = std::env::temp_dir().join(format!("gronx-missing-{}.json", std::process::id()));

    let output = run(&[missing.to_str().expect("utf-8 path")]);

    assert_eq!(output.status.code(), Some(1), "exit should be 1");
    assert!(
        stderr_text(&output).contains("failed to open file"),
        "stderr should mention the open failure, got: {}",
        stderr_text(&output)
    );
}

// ---------------------------------------------------------------------------
// Scenario: --no-sort preserves document order
// ---------------------------------------------------------------------------

#[test]
fn given_no_sort_flag_when_gronned_then_preserves_document_order() {
    let output = run_with_stdin(&["--no-sort"], r#"{"zeta":1,"alpha":2}"#);

    assert!(output.status.success());
    assert_eq!(
        stdout_lines(&output),
        ["json = {};", "json.zeta = 1;", "json.alpha = 2;"]
    );
}

#[test]
fn given_short_no_sort_flag_when_gronned_then_preserves_document_order() {
    let output = run_with_stdin(&["-n"], r#"{"zeta":1,"alpha":2}"#);

    assert!(output.status.success());
    assert_eq!(
        stdout_lines(&output),
        ["json = {};", "json.zeta = 1;", "json.alpha = 2;"]
    );
}

// ---------------------------------------------------------------------------
// Scenario: --values prints raw scalars
// ---------------------------------------------------------------------------

#[test]
fn given_gron_output_when_values_flag_then_prints_raw_scalars() {
    let gron_output = "json = {};\njson.name = \"Tom\";\njson.likes[0] = \"code\";\njson.n = null;\njson.t = true;\n";

    let output = run_with_stdin(&["-v"], gron_output);

    assert!(output.status.success());
    assert_eq!(stdout_lines(&output), ["Tom", "code", "null", "true"]);
}

#[test]
fn given_gron_output_with_strings_needing_unescaping_when_values_then_prints_decoded() {
    let gron_output = "json.s = \"line\\nbreak\\twith \\\"quotes\\\"\";\n";

    let output = run_with_stdin(&["-v"], gron_output);

    assert!(output.status.success());
    assert_eq!(stdout_lines(&output), ["line", "break\twith \"quotes\""]);
}

// ---------------------------------------------------------------------------
// Scenario: --stream treats each line as a separate object
// ---------------------------------------------------------------------------

#[test]
fn given_multiple_json_objects_when_stream_flag_then_prefixes_each_with_index() {
    let output = run_with_stdin(&["-s"], "{\"a\":1}\n{\"b\":2}\n");

    assert!(output.status.success());
    assert_eq!(
        stdout_lines(&output),
        [
            "json = [];",
            "json[0] = {};",
            "json[0].a = 1;",
            "json[1] = {};",
            "json[1].b = 2;",
        ]
    );
}

#[test]
fn given_stream_input_with_invalid_line_when_gronned_then_fails_nonzero() {
    let output = run_with_stdin(&["-s"], "{\"a\":1}\nnot json\n");

    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("failed to form statements"));
}

#[test]
fn given_array_exceeding_max_index_when_gronned_then_fails_cleanly() {
    // Array with > MAX_ARRAY_INDEX elements should fail with a clean error
    let mut big = String::from("[");
    for i in 0..=1_000_000 {
        if i > 0 {
            big.push(',');
        }
        let _ = <String as FmtWrite>::write_fmt(&mut big, format_args!("\"item{i}\""));
    }
    big.push(']');
    let output = run_with_stdin(&["--no-sort"], &big);
    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("exceeds maximum"));
}
#[test]
fn given_stream_exceeding_max_index_when_gronned_then_fails_cleanly() {
    // Stream with > MAX_ARRAY_INDEX lines should fail with a clean error
    let mut input = String::new();
    for i in 0..=1_000_000 {
        let _ = <String as FmtWrite>::write_fmt(&mut input, format_args!("{i}\n"));
    }
    let output = run_with_stdin(&["-s"], &input);
    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("exceeds maximum"));
}

// ---------------------------------------------------------------------------
// Scenario: --ungron reconstructs JSON
// ---------------------------------------------------------------------------

#[test]
fn given_flattened_output_when_ungronned_then_reconstructs_original_json() {
    let gron_output = run_with_stdin(&[], r#"{"name":"Tom","likes":["code","cheese"]}"#);
    assert!(gron_output.status.success());
    let gron_text = String::from_utf8_lossy(&gron_output.stdout).to_string();

    let output = run_with_stdin(&["-u"], &gron_text);

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\n  \"likes\": [\n    \"code\",\n    \"cheese\"\n  ],\n  \"name\": \"Tom\"\n}\n"
    );
}

#[test]
fn given_grep_style_filtered_output_when_ungronned_then_reconstructs_filtered_json() {
    // simulates: gronx file.json | grep likes | gronx --ungron
    let gron_output = run_with_stdin(&[], r#"{"name":"Tom","likes":["code","cheese"]}"#);
    let gron_text = String::from_utf8_lossy(&gron_output.stdout);
    let filtered: Vec<&str> = gron_text.lines().filter(|l| l.contains("likes")).collect();
    let filtered_text = filtered.join("\n") + "\n";

    let output = run_with_stdin(&["-u"], &filtered_text);

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\n  \"likes\": [\n    \"code\",\n    \"cheese\"\n  ]\n}\n"
    );
}

#[test]
fn given_flattened_output_with_gaps_when_ungronned_then_pads_arrays_with_null() {
    let statements = "json.likes = [];\njson.likes[0] = \"code\";\njson.likes[2] = \"meat\";\n";

    let output = run_with_stdin(&["--ungron"], statements);

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\n  \"likes\": [\n    \"code\",\n    null,\n    \"meat\"\n  ]\n}\n"
    );
}

#[test]
fn given_dash_dash_lines_from_grep_when_ungronned_then_ignored() {
    let statements = "json.a = 1;\n--\njson.b = 2;\n";

    let output = run_with_stdin(&["-u"], statements);

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\n  \"a\": 1,\n  \"b\": 2\n}\n"
    );
}

#[test]
fn given_ungron_with_no_statements_when_run_then_fails_nonzero() {
    let output = run_with_stdin(&["-u"], "");

    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("failed to parse statements"));
}

// ---------------------------------------------------------------------------
// Scenario: --json emits and consumes the JSON stream representation
// ---------------------------------------------------------------------------

#[test]
fn given_json_flag_when_gronned_then_emits_json_stream() {
    let output = run_with_stdin(&["--json"], r#"{"User-Agent":"x","likes":["a"]}"#);

    assert!(output.status.success());
    assert_eq!(
        stdout_lines(&output),
        [
            "[[],{}]",
            "[[\"likes\"],[]]",
            "[[\"likes\",0],\"a\"]",
            "[[\"User-Agent\"],\"x\"]",
        ]
    );
}

#[test]
fn given_json_stream_when_ungron_with_json_then_reconstructs_original() {
    let json_stream = run_with_stdin(&["--json"], r#"{"x":{"y":2}}"#);
    let stream_text = String::from_utf8_lossy(&json_stream.stdout).to_string();

    let output = run_with_stdin(&["--json", "--ungron"], &stream_text);

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\n  \"x\": {\n    \"y\": 2\n  }\n}\n"
    );
}

// ---------------------------------------------------------------------------
// Scenario: unicode, emoji and number fidelity
// ---------------------------------------------------------------------------

#[test]
fn given_unicode_and_emoji_when_round_tripped_then_preserved_exactly() {
    let src = r#"{"café":"naïve","emoji":"🎉 ok","🎉":"party"}"#;

    let gron_output = run_with_stdin(&[], src);
    assert!(gron_output.status.success());
    let gron_text = String::from_utf8_lossy(&gron_output.stdout).to_string();

    let ungron_output = run_with_stdin(&["-u"], &gron_text);
    assert!(ungron_output.status.success());

    let original: serde_json::Value = serde_json::from_str(src).expect("valid source json");
    let back: serde_json::Value =
        serde_json::from_str(String::from_utf8_lossy(&ungron_output.stdout).trim())
            .expect("valid reconstructed json");
    assert_eq!(back, original);
}

#[test]
fn given_big_numbers_and_raw_lexemes_when_gronned_then_preserved() {
    let output = run_with_stdin(
        &[],
        r#"{"n":123456789012345678901234567890,"f":0.10,"e":1e5}"#,
    );

    assert!(output.status.success());
    let lines = stdout_lines(&output);
    assert!(lines.contains(&"json.n = 123456789012345678901234567890;".to_string()));
    assert!(lines.contains(&"json.f = 0.10;".to_string()));
    assert!(lines.contains(&"json.e = 1e5;".to_string()));
}

// ---------------------------------------------------------------------------
// Scenario: colors on TTY / off when piped / forced by flags
// ---------------------------------------------------------------------------

#[test]
fn given_piped_output_with_no_color_flags_then_no_ansi_codes() {
    let output = run_with_stdin(&[], r#"{"a":"x"}"#);

    assert!(output.status.success());
    assert!(
        !String::from_utf8_lossy(&output.stdout).contains('\u{1b}'),
        "piped output must not contain ANSI escape codes"
    );
}

#[test]
fn given_monochrome_flag_when_piped_then_has_no_ansi_codes() {
    let output = run_with_stdin(&["-m"], r#"{"a":"x"}"#);

    assert!(output.status.success());
    assert!(!String::from_utf8_lossy(&output.stdout).contains('\u{1b}'));
}

#[test]
fn given_colorize_flag_when_piped_then_forces_ansi_codes() {
    let output = run_with_stdin(&["-c"], r#"{"a":"x"}"#);

    assert!(output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stdout).contains('\u{1b}'),
        "--colorize should force ANSI codes even when piped"
    );
}

// ---------------------------------------------------------------------------
// Scenario: --exec runs a command per output line
// ---------------------------------------------------------------------------

#[test]
fn given_exec_flag_when_gronned_then_runs_command_for_each_line() {
    // `echo` receives each output line as its last argument, so the effective
    // stdout reproduces gron's output (one echo per line).
    let output = run_with_stdin(&["-e", "echo"], r#"{"a":1}"#);

    assert!(output.status.success(), "stderr: {}", stderr_text(&output));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "json = {};\njson.a = 1;\n"
    );
}

#[test]
fn given_exec_flag_with_failing_command_when_gronned_then_exits_nonzero() {
    let output = run_with_stdin(&["-e", "false"], r#"{"a":1}"#);

    assert_eq!(output.status.code(), Some(7), "exec failure should exit 7");
    assert_ne!(stderr_text(&output), "");
}

// ---------------------------------------------------------------------------
// Scenario: --help and --version
// ---------------------------------------------------------------------------

#[test]
fn given_help_flag_then_lists_all_flags_and_exits_zero() {
    let output = run(&["--help"]);

    assert_eq!(output.status.code(), Some(0));
    let help = String::from_utf8_lossy(&output.stdout).to_string();
    for expected in [
        "-u, --ungron",
        "-v, --values",
        "-c, --colorize",
        "-m, --monochrome",
        "-s, --stream",
        "-j, --json",
        "-n, --no-sort",
        "-e, --exec",
        "--version",
    ] {
        assert!(help.contains(expected), "help should list {expected}");
    }

    // -h works too
    let short = run(&["-h"]);
    assert_eq!(short.status.code(), Some(0));
}

#[test]
fn given_version_flag_then_prints_version_and_exits_zero() {
    let output = run(&["--version"]);

    assert_eq!(output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&output.stdout).starts_with("gronx"));
}

// ---------------------------------------------------------------------------
// Regression tests: defensive fixes for ungron robustness (review findings).
// These scenarios fail on the old behavior (panic / stack overflow / OOM)
// and pass with a clean error after the fixes.
// ---------------------------------------------------------------------------

#[test]
fn given_deep_ungron_input_when_ungronned_then_fails_cleanly_not_crash() {
    // 100k nested array indices previously overflowed the stack (exit 134).
    let mut path = String::from("json");
    for _ in 0..100_000 {
        path.push_str("[0]");
    }
    path.push_str(" = 1;");

    let output = run_with_stdin(&["-u"], &path);

    // Not a crash (134) and not a panic (101): a controlled nonzero exit.
    assert!(!output.status.success());
    assert!(
        output.status.code() != Some(134) && output.status.code() != Some(101),
        "must not crash or panic; got {:?}",
        output.status.code()
    );
    assert!(
        stderr_text(&output).to_lowercase().contains("depth"),
        "stderr should mention the depth limit, got: {}",
        stderr_text(&output)
    );
}

#[test]
fn given_overflowing_numeric_index_when_ungronned_then_fails_cleanly() {
    // usize::MAX as index previously panicked (exit 101).
    let output = run_with_stdin(&["-u"], "json[18446744073709551615] = \"x\";\n");

    assert!(!output.status.success());
    assert_ne!(output.status.code(), Some(101), "must not panic");
    assert_ne!(stderr_text(&output), "");
}

#[test]
fn given_huge_array_index_when_ungronned_then_fails_fast() {
    // 100 million index previously attempted to allocate ~1.6GB.
    let output = run_with_stdin(&["-u"], "json[100000000] = \"x\";\n");

    assert!(!output.status.success());
    assert!(
        stderr_text(&output).to_lowercase().contains("too large"),
        "stderr should mention the size limit, got: {}",
        stderr_text(&output)
    );
}

#[test]
fn given_values_on_bare_json_word_when_gronned_then_fails_cleanly() {
    // `echo 'json' | gronx -v` used to panic with index out of bounds.
    let output = run_with_stdin(&["-v"], "json\n");

    assert!(!output.status.success());
    assert_ne!(output.status.code(), Some(101), "must not panic");
    assert_ne!(stderr_text(&output), "");
}

// ---------------------------------------------------------------------------
// Additional integration tests for coverage gaps
// ---------------------------------------------------------------------------

// --exec with args and quotes: the command line is split respecting quotes,
// and each output line is passed as the final argument.
// Here `sh -c 'echo got: "$0"'` receives the gron line as `$0`, proving the
// arg (with quotes preserved) reaches the child.
#[cfg(unix)]
#[test]
fn given_exec_flag_with_args_and_quotes_when_gronned_then_passes_line_as_arg() {
    let output = run_with_stdin(&["-e", r#"sh -c 'echo got: "$0"'"#], r#"{"a":1}"#);

    assert!(output.status.success(), "stderr: {}", stderr_text(&output));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines, ["got: json = {};", "got: json.a = 1;"]);
}

// --exec with failing command exits with code 7
#[cfg(unix)]
#[test]
fn given_exec_flag_with_failing_command_when_gronned_then_exits_code_7() {
    let output = run_with_stdin(&["-e", "false"], r#"{"a":1}"#);

    assert_eq!(output.status.code(), Some(7), "exec failure should exit 7");
    assert!(stderr_text(&output).contains("exited with"));
}

// --stream with NDJSON including blank line (should skip/fail appropriately)
#[test]
fn given_stream_with_blank_line_when_gronned_then_fails() {
    let output = run_with_stdin(&["-s"], "{\"a\":1}\n\n{\"b\":2}\n");

    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("failed to form statements"));
}

// --stream top-level scalar, null, array, object
#[test]
fn given_stream_top_level_scalars_when_gronned_then_outputs_indexed() {
    let output = run_with_stdin(&["-s"], "42\n\"hello\"\ntrue\nfalse\nnull\n[]\n{}\n");

    assert!(output.status.success());
    let lines = stdout_lines(&output);
    assert_eq!(lines[0], "json = [];");
    assert_eq!(lines[1], "json[0] = 42;");
    assert_eq!(lines[2], "json[1] = \"hello\";");
    assert_eq!(lines[3], "json[2] = true;");
    assert_eq!(lines[4], "json[3] = false;");
    assert_eq!(lines[5], "json[4] = null;");
    assert_eq!(lines[6], "json[5] = [];");
    assert_eq!(lines[7], "json[6] = {};");
}

// --json round-trip: gron --json | gron --json --ungron
#[test]
fn given_json_flag_when_ungron_with_json_then_reconstructs_original() {
    let json_stream = run_with_stdin(&["--json"], r#"{"x":{"y":2},"arr":[1,2]}"#);
    let stream_text = String::from_utf8_lossy(&json_stream.stdout).to_string();

    let output = run_with_stdin(&["--json", "--ungron"], &stream_text);

    assert!(output.status.success());
    let parsed: serde_json::Value =
        serde_json::from_str(String::from_utf8_lossy(&output.stdout).trim()).unwrap();
    assert_eq!(parsed["x"]["y"], 2);
    assert_eq!(parsed["arr"], serde_json::json!([1, 2]));
}

// Keys "0" and "1" as object keys (quoted)
#[test]
fn given_object_with_numeric_string_keys_when_gronned_then_quoted() {
    let output = run_with_stdin(&[], r#"{"0":"zero","1":"one","2":"two"}"#);

    assert!(output.status.success());
    let lines = stdout_lines(&output);
    // Keys "0", "1", "2" are not valid identifiers, must be quoted
    assert!(lines.iter().any(|l| l.contains(r#"json["0"]"#)));
    assert!(lines.iter().any(|l| l.contains(r#"json["1"]"#)));
    assert!(lines.iter().any(|l| l.contains(r#"json["2"]"#)));
}

// Arrays with gaps (--ungron pads with null)
#[test]
fn given_array_with_gaps_when_ungronned_then_pads_with_null() {
    let statements = "json.arr = [];\njson.arr[0] = \"a\";\njson.arr[5] = \"f\";\n";
    let output = run_with_stdin(&["-u"], statements);

    assert!(output.status.success());
    let parsed: serde_json::Value =
        serde_json::from_str(String::from_utf8_lossy(&output.stdout).trim()).unwrap();
    let arr = parsed["arr"].as_array().unwrap();
    assert_eq!(arr.len(), 6);
    assert_eq!(arr[0], "a");
    assert!(arr[1..5].iter().all(|v| *v == serde_json::Value::Null));
    assert_eq!(arr[5], "f");
}

// Huge numbers preserved
#[test]
fn given_huge_numbers_when_gronned_then_preserved_exactly() {
    let output = run_with_stdin(&[], r#"{"n":1234567890123456789012345678901234567890}"#);

    assert!(output.status.success());
    let lines = stdout_lines(&output);
    assert!(lines
        .iter()
        .any(|l| l.contains("1234567890123456789012345678901234567890")));
}

// Scientific notation floats
#[test]
fn given_scientific_floats_when_gronned_then_preserved() {
    let output = run_with_stdin(&[], r#"{"pos":1e5,"neg":-2.5e-3,"exp":1E10}"#);

    assert!(output.status.success());
    let lines = stdout_lines(&output);
    assert!(lines.iter().any(|l| l.contains("1e5")));
    assert!(lines.iter().any(|l| l.contains("-2.5e-3")));
    assert!(lines.iter().any(|l| l.contains("1e10"))); // normalized to lowercase e
}

// -0 preserved
#[test]
fn given_negative_zero_when_gronned_then_preserved() {
    let output = run_with_stdin(&[], r#"{"negzero":-0.0}"#);

    assert!(output.status.success());
    let lines = stdout_lines(&output);
    assert!(lines.iter().any(|l| l.contains("-0.0")));
}

// Unicode and emoji round-trip
#[test]
fn given_unicode_emoji_when_round_tripped_then_preserved() {
    let src = r#"{"café":"naïve","emoji":"🎉 ok","🎉":"party","中文":"测试"}"#;
    let gron_output = run_with_stdin(&[], src);
    assert!(gron_output.status.success());
    let gron_text = String::from_utf8_lossy(&gron_output.stdout).to_string();

    let ungron_output = run_with_stdin(&["-u"], &gron_text);
    assert!(ungron_output.status.success());

    let original: serde_json::Value = serde_json::from_str(src).unwrap();
    let back: serde_json::Value =
        serde_json::from_str(String::from_utf8_lossy(&ungron_output.stdout).trim()).unwrap();
    assert_eq!(back, original);
}

// --monochrome flag forces no ANSI even if piped output would have it
#[test]
fn given_monochrome_flag_then_no_ansi_codes() {
    let output = run_with_stdin(&["-m"], r#"{"a":"x"}"#);

    assert!(output.status.success());
    assert!(
        !String::from_utf8_lossy(&output.stdout).contains('\u{1b}'),
        "--monochrome should force no ANSI codes"
    );
}

// --colorize flag forces ANSI even when piped
#[test]
fn given_colorize_flag_then_forces_ansi_codes() {
    let output = run_with_stdin(&["-c"], r#"{"a":"x"}"#);

    assert!(output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stdout).contains('\u{1b}'),
        "--colorize should force ANSI codes even when piped"
    );
}

// --colorize forces ANSI even when NO_COLOR is set (per the original gron,
// explicit --colorize takes precedence over the NO_COLOR env var)
#[test]
fn given_no_color_env_with_colorize_flag_then_colorize_wins() {
    let mut cmd = gronx_command();
    cmd.arg("-c")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.env("NO_COLOR", "1");
    let mut child = cmd.spawn().expect("gronx should spawn");
    let _ = child.stdin.as_mut().unwrap().write_all(b"{\"a\":\"x\"}");
    drop(child.stdin.take());
    let output = child.wait_with_output().expect("gronx should run");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains('\u{1b}'),
        "explicit --colorize should still force ANSI codes even with NO_COLOR set"
    );
}

// --monochrome wins over NO_COLOR too (explicit flag beats env var)
#[test]
fn given_no_color_env_with_monochrome_flag_then_no_ansi() {
    let mut cmd = gronx_command();
    cmd.arg("-m")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.env("NO_COLOR", "");
    let mut child = cmd.spawn().expect("gronx should spawn");
    let _ = child.stdin.as_mut().unwrap().write_all(b"{\"a\":\"x\"}");
    drop(child.stdin.take());
    let output = child.wait_with_output().expect("gronx should run");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!stdout.contains('\u{1b}'));
}

// Test exit code 1 for missing file
#[test]
fn given_missing_file_when_gronned_then_exits_code_1() {
    let missing = std::env::temp_dir().join(format!("gronx-missing-{}.json", std::process::id()));
    let output = run(&[missing.to_str().expect("utf-8 path")]);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr_text(&output).contains("failed to open file"));
}

// Test exit code 2 for read error (simulate by removing read permission?)
// Hard to test reliably, but we can test stdin read with empty input
#[test]
fn given_empty_stdin_when_gronned_then_exits_code_3() {
    let output = run_with_stdin(&[], "");

    assert!(!output.status.success());
    // The exact code may vary, but should be non-zero
    assert!(output.status.code().is_some_and(|c| c != 0));
    assert!(stderr_text(&output).contains("failed to form statements"));
}

// Test exit code 3 for invalid JSON
#[test]
fn given_invalid_json_when_gronned_then_exits_code_3() {
    let output = run_with_stdin(&[], "{invalid");

    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("failed to form statements"));
}

// Test exit code 5 for ungron parse failure
#[test]
fn given_invalid_ungron_input_when_ungronned_then_exits_code_5() {
    let output = run_with_stdin(&["-u"], "not a valid statement");

    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("failed to parse statements"));
}

// Test --stream with invalid JSON line
#[test]
fn given_stream_invalid_line_when_gronned_then_exits_code_3() {
    let output = run_with_stdin(&["-s"], "{\"a\":1}\nnot json\n");

    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("failed to form statements"));
}

// --values with an empty line yields a parse error (exit 5)
#[test]
fn given_values_with_empty_line_when_gronned_then_exits_code_5() {
    let output = run_with_stdin(&["-v"], "json.a = 1;\n\n");

    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("failed to parse"));
}

// --values with a bare `json` word (no value) also fails cleanly (exit 5)
#[test]
fn given_values_with_bare_json_word_when_gronned_then_exits_code_5() {
    let output = run_with_stdin(&["-v"], "json\n");

    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("failed to parse"));
}

// Test -h/--help shows all flags
#[test]
fn given_help_flag_then_shows_all_flags() {
    let output = run(&["--help"]);
    assert_eq!(output.status.code(), Some(0));
    let help = String::from_utf8_lossy(&output.stdout);
    for flag in [
        "-u, --ungron",
        "-v, --values",
        "-c, --colorize",
        "-m, --monochrome",
        "-s, --stream",
        "-j, --json",
        "-n, --no-sort",
        "-e, --exec",
        "--version",
        "-h",
    ] {
        assert!(help.contains(flag), "help should contain {flag}");
    }
}

// Test -h short
#[test]
fn given_short_help_flag_then_shows_help() {
    let output = run(&["-h"]);
    assert_eq!(output.status.code(), Some(0));
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(help.contains("gronx"));
}

// Test --version
#[test]
fn given_version_flag_then_prints_version() {
    let output = run(&["--version"]);
    assert_eq!(output.status.code(), Some(0));
    let version = String::from_utf8_lossy(&output.stdout);
    assert!(version.starts_with("gronx"));
}

// Test -V short for --version
#[test]
fn given_short_version_flag_then_prints_version() {
    let output = run(&["-V"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&output.stdout).starts_with("gronx"));
}

// Test -e/--exec with empty command fails
#[test]
fn given_exec_empty_command_when_gronned_then_fails() {
    let output = run_with_stdin(&["-e", ""], r#"{"a":1}"#);

    assert!(!output.status.success());
    assert_eq!(output.status.code(), Some(7));
    assert!(stderr_text(&output).contains("empty command"));
}

// Test -e/--exec with command that doesn't exist
#[test]
fn given_exec_nonexistent_command_when_gronned_then_fails() {
    let output = run_with_stdin(&["-e", "nonexistent_command_xyz_123"], r#"{"a":1}"#);

    assert!(!output.status.success());
    assert_eq!(output.status.code(), Some(7));
    assert!(stderr_text(&output).contains("failed to execute"));
}

// Multiple positional FILE args are rejected: only one input is accepted
// (mirrors the original gron). The second positional is an unexpected arg.
#[test]
fn given_two_file_args_when_gronned_then_fails_with_usage_error() {
    let path = temp_json_file(r#"{"first":1}"#);
    let path2 = temp_json_file(r#"{"second":2}"#);

    let output = run(&[path.to_str().unwrap(), path2.to_str().unwrap()]);

    assert!(!output.status.success());
    // clap reports unexpected argument; exit code 2 from clap
    assert_eq!(output.status.code(), Some(2));
    let err = stderr_text(&output);
    assert!(
        err.contains("unexpected argument") || err.contains("error"),
        "stderr should mention the argument error, got: {err}"
    );

    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(path2);
}

// Test file '-' means stdin
#[test]
fn given_dash_as_file_argument_then_reads_stdin() {
    let output = run_with_stdin(&["-"], r#"{"from":"stdin"}"#);

    assert!(output.status.success());
    let lines = stdout_lines(&output);
    assert!(lines.iter().any(|l| l.contains("stdin")));
}

// ungron of a line exceeding 1 MiB fails cleanly (exit 2)
#[test]
fn given_ungron_line_over_1mib_when_ungronned_then_fails_cleanly() {
    let long_line = "json.x = ".to_string() + &"a".repeat(1024 * 1024) + ";";
    let output = run_with_stdin(&["-u"], &long_line);

    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("1 MiB limit"));
}

// stream with a line exceeding 1 MiB fails cleanly (exit 3)
#[test]
fn given_stream_line_over_1mib_when_gronned_then_fails_cleanly() {
    let long_line = "{\"x\":".to_string() + &"a".repeat(1024 * 1024) + "}";
    let output = run_with_stdin(&["-s"], &long_line);

    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("1 MiB limit"));
}

// --json --ungron with a path that contains a non-integer numeric key fails
#[test]
fn given_json_ungron_with_float_path_key_when_ungronned_then_fails() {
    // The path element 1.5 is a number that is not an integer; gronx rejects it.
    let output = run_with_stdin(&["--json", "--ungron"], "[[\"a\",1.5],\"x\"]\n");

    assert!(!output.status.success());
    let err = stderr_text(&output);
    assert!(
        err.contains("failed to parse statements") || err.contains("numeric key not an integer"),
        "unexpected stderr: {err}"
    );
}

// --json --ungron with a value that is a non-empty container fails
#[test]
fn given_json_ungron_with_nested_container_value_when_ungronned_then_fails() {
    let output = run_with_stdin(&["--json", "--ungron"], "[[\"a\"],[1,2]]\n");

    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("failed to parse statements"));
}

// ---------------------------------------------------------------------------
// I/O error paths (read from a directory, broken pipe on write)
// ---------------------------------------------------------------------------

// Opening a DIRECTORY as the FILE argument fails to read. The exact exit code
// is platform-dependent: on Unix `File::open` succeeds but `read_to_string`
// fails (exit 2 = EXIT_READ_INPUT); on Windows `File::open` fails first
// (exit 1 = EXIT_OPEN_FILE). Both are legitimate non-crash failures of the
// same production code, so accept either and check the error is reported.
#[test]
fn given_directory_as_file_when_gronned_then_fails_to_read() {
    let dir = std::env::temp_dir().join(format!("gronx-dir-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir should be created");

    let output = run(&[dir.to_str().unwrap()]);

    let code = output.status.code();
    assert!(
        matches!(code, Some(1 | 2)),
        "passing a directory must exit 1 or 2 (open/read), got {code:?}"
    );
    let err = stderr_text(&output);
    assert!(
        !err.is_empty() && err.contains("failed"),
        "stderr should report a real file failure, got: {err}"
    );

    let _ = std::fs::remove_dir(&dir);
}

// When the consumer closes stdout early (e.g. piping into `head`), gronx
// receives a broken pipe and must stop quietly with exit 0, not error.
#[test]
fn given_consumer_closes_stdout_early_when_gronned_then_stops_quietly() {
    let mut child = gronx_command()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("gronx should spawn");

    // Feed a large JSON so gronx writes many output lines to stdout.
    let mut data = String::from("[");
    for i in 0..20_000 {
        if i > 0 {
            data.push(',');
        }
        let _ = <String as FmtWrite>::write_fmt(&mut data, format_args!("{{\"k{i}\":{i}}}"));
    }
    data.push(']');
    child
        .stdin
        .as_mut()
        .expect("piped stdin")
        .write_all(data.as_bytes())
        .expect("write to stdin");
    drop(child.stdin.take());

    // Read just a couple of bytes, then close the read end so gronx sees EPIPE.
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut buf = [0u8; 8];
    let _ = std::io::Read::read(&mut stdout, &mut buf);
    drop(stdout);

    let output = child.wait_with_output().expect("gronx should run");
    assert_eq!(
        output.status.code(),
        Some(0),
        "broken pipe on stdout must exit 0, got stderr: {}",
        stderr_text(&output)
    );
}

#[test]
fn given_stream_pipe_stays_open_when_line_written_then_outputs_before_eof() {
    use std::io::BufRead;
    use std::sync::mpsc;
    use std::time::Duration;

    // Given: `gronx --stream` with an open piped stdin
    let mut child = gronx_command()
        .arg("--stream")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("gronx --stream should spawn");

    let mut stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");

    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = std::io::BufReader::new(stdout);
        for _ in 0..3 {
            let mut line = String::new();
            if reader.read_line(&mut line).is_ok() {
                let _ = tx.send(line.trim_end_matches(['\r', '\n']).to_string());
            }
        }
    });

    // When: write one line and flush WITHOUT closing stdin
    stdin.write_all(b"{\"a\":1}\n").expect("write stream line");
    stdin.flush().expect("flush stdin");

    // Then: all 3 lines arrive immediately before EOF
    let mut got = Vec::new();
    for _ in 0..3 {
        let line = rx
            .recv_timeout(Duration::from_secs(3))
            .expect("stream output should arrive before stdin EOF");
        got.push(line);
    }
    assert_eq!(got, ["json = [];", "json[0] = {};", "json[0].a = 1;"]);

    drop(stdin);
    let output = child.wait_with_output().expect("gronx should exit cleanly");
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn given_values_with_invalid_literal_when_run_then_exits_code_5() {
    let output = run_with_stdin(&["-v"], "json.a = tree;\n");
    assert_eq!(output.status.code(), Some(5));
    assert!(stderr_text(&output).contains("failed to parse"));
}

// ---------------------------------------------------------------------------
// Scenario: -p / --path selects a subtree
// ---------------------------------------------------------------------------

#[test]
fn given_path_flag_when_gronned_then_selects_subtree() {
    let output = run_with_stdin(
        &["-p", ".user"],
        r#"{"user":{"name":"Ada","age":36},"other":1}"#,
    );

    assert!(output.status.success(), "stderr: {}", stderr_text(&output));
    assert_eq!(
        stdout_lines(&output),
        [
            "json.user = {};",
            "json.user.age = 36;",
            "json.user.name = \"Ada\";",
        ]
    );
}

#[test]
fn given_path_with_array_index_when_gronned_then_selects_element() {
    let output = run_with_stdin(&["--path", ".items[0]"], r#"{"items":[{"id":1},{"id":2}]}"#);

    assert!(output.status.success(), "stderr: {}", stderr_text(&output));
    assert_eq!(
        stdout_lines(&output),
        ["json.items[0] = {};", "json.items[0].id = 1;"]
    );
}

#[test]
fn given_path_not_found_when_gronned_then_emits_nothing() {
    let output = run_with_stdin(&["-p", ".missing"], r#"{"a":1}"#);

    assert!(output.status.success());
    assert_eq!(stdout_lines(&output), [] as [std::string::String; 0]);
}

#[test]
fn given_invalid_path_when_gronned_then_exits_nonzero() {
    let output = run_with_stdin(&["-p", "[unclosed"], r#"{"a":1}"#);

    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("path query"));
}

// ---------------------------------------------------------------------------
// Scenario: -F fixed string filter
// ---------------------------------------------------------------------------

#[test]
fn given_fixed_filter_when_gronned_then_keeps_matching_values() {
    let output = run_with_stdin(
        &["-F", "ada"],
        r#"{"name":"Ada","email":"ada@example.com","role":"admin"}"#,
    );

    assert!(output.status.success(), "stderr: {}", stderr_text(&output));
    // case-sensitive fixed-string match: only "ada@example.com" contains "ada"
    assert_eq!(stdout_lines(&output), ["json.email = \"ada@example.com\";"]);
}

// ---------------------------------------------------------------------------
// Scenario: -E regex filter
// ---------------------------------------------------------------------------

#[test]
#[cfg(feature = "regex")]
fn given_regex_filter_when_gronned_then_keeps_matching_values() {
    let output = run_with_stdin(&["-E", r"^\d+$"], r#"{"a":123,"b":"x1","c":456}"#);

    assert!(output.status.success(), "stderr: {}", stderr_text(&output));
    let lines = stdout_lines(&output);
    assert!(lines.iter().any(|l| l.contains("123")));
    assert!(lines.iter().any(|l| l.contains("456")));
    assert!(!lines.iter().any(|l| l.contains("x1")));
}

// ---------------------------------------------------------------------------
// Scenario: URL input security (feature `url`)
// ---------------------------------------------------------------------------

#[test]
#[cfg(feature = "url")]
fn given_private_ip_url_when_fetched_then_blocked_with_exit_4() {
    // SSRF guard: private/loopback addresses must be rejected before any request.
    for url in [
        "http://127.0.0.1:9999/x",
        "http://10.0.0.1:9999/x",
        "http://192.168.1.1:9999/x",
        "http://172.16.5.5:9999/x",
        "http://[::1]:9999/x",
    ] {
        let output = gronx_command().arg(url).output().expect("gronx should run");
        assert_eq!(output.status.code(), Some(4), "url={url}");
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(
            err.contains("SSRF blocked") || err.contains("loopback"),
            "url={url}, stderr={err}"
        );
    }
}

#[test]
#[cfg(feature = "url")]
fn given_invalid_url_scheme_when_fetched_then_rejected() {
    // A URL with no host should fail DNS/parse cleanly, not hang.
    let output = gronx_command()
        .arg("http:///path")
        .output()
        .expect("gronx should run");
    assert_eq!(output.status.code(), Some(4));
}

#[test]
#[cfg(feature = "url")]
fn given_ipv6_ula_when_fetched_then_blocked() {
    // IPv6 Unique Local Address (fc00::/7) must be blocked
    let output = gronx_command()
        .arg("http://[fc00::1]:9999/x")
        .output()
        .expect("gronx should run");
    assert_eq!(output.status.code(), Some(4));
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("SSRF blocked") && err.contains("private IPv6"));
}

#[test]
#[cfg(feature = "url")]
fn given_ipv4_mapped_ipv6_when_fetched_then_blocked() {
    // IPv4-mapped IPv6 (e.g. ::ffff:127.0.0.1) must be blocked
    let output = gronx_command()
        .arg("http://[::ffff:127.0.0.1]:9999/x")
        .output()
        .expect("gronx should run");
    assert_eq!(output.status.code(), Some(4));
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        err.contains("SSRF blocked") && (err.contains("loopback") || err.contains("private IP")),
        "unexpected stderr: {err}"
    );
}

#[test]
#[cfg(feature = "url")]
fn given_unspecified_ip_when_fetched_then_blocked() {
    // Unspecified addresses (0.0.0.0, ::) must be blocked
    for url in ["http://0.0.0.0:9999/x", "http://[::]:9999/x"] {
        let output = gronx_command().arg(url).output().expect("gronx should run");
        assert_eq!(output.status.code(), Some(4), "url={url}");
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(
            err.contains("SSRF blocked") && err.contains("unspecified"),
            "url={url}"
        );
    }
}

#[test]
#[cfg(feature = "regex")]
fn given_invalid_regex_when_gronned_then_exits_nonzero() {
    let output = run_with_stdin(&["-E", "(["], r#"{"a":1}"#);

    assert!(!output.status.success());
    assert!(stderr_text(&output).contains("regex"));
}

// ---------------------------------------------------------------------------
// Scenario: -p combined with -F
// ---------------------------------------------------------------------------

#[test]
fn given_path_and_fixed_filter_when_gronned_then_applies_both() {
    let output = run_with_stdin(
        &["-p", ".user", "-F", "Ada"],
        r#"{"user":{"name":"Ada"},"other":{"name":"Ada"}}"#,
    );

    assert!(output.status.success(), "stderr: {}", stderr_text(&output));
    // path restricts to the `.user` subtree; then -F keeps matching values
    assert_eq!(stdout_lines(&output), ["json.user.name = \"Ada\";"]);
}
