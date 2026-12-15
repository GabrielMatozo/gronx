//! BDD-style integration tests for the `gronx` binary.
//!
//! Each test is a scenario named `given_<context>_when_<action>_then_<outcome>`.
//! The full Given/When/Then narrative lives in `README.md` (section
//! "Testing — BDD scenarios").
//!
//! Only `std::process::Command` is used — no extra test dependencies.

use std::io::Write;
use std::process::{Command, Output, Stdio};

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

fn gronx_command() -> Command {
    Command::new(env!("CARGO_BIN_EXE_gronx"))
}

/// Runs gronx with the given args, feeding `input` through stdin.
fn run_with_stdin(args: &[&str], input: &str) -> Output {
    let mut child = gronx_command()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("gronx should spawn");
    // If the child exits before reading stdin (e.g. --version), writing may
    // fail with EPIPE; that is fine for the tests, so write errors are ignored.
    let _ = child
        .stdin
        .as_mut()
        .expect("piped stdin")
        .write_all(input.as_bytes());
    drop(child.stdin.take());
    child.wait_with_output().expect("gronx should run")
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
    assert!(!stderr_text(&output).is_empty());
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
    assert!(!stderr_text(&output).is_empty());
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
    assert!(!stderr_text(&output).is_empty());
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
    assert!(!stderr_text(&output).is_empty());
}
