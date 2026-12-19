//! CLI definition and entry-point logic for the gronx binary.
//!
//! Flags and spellings mirror the original gron, plus gronx extensions:
//! `-n` as a short alias for `--no-sort`, `-e`/`--exec <CMD>`,
//! `--generate-completion`, `--generate-man`.

#[cfg(any(feature = "completions", feature = "man"))]
use clap::CommandFactory;
use clap::Parser;
#[cfg(feature = "completions")]
use clap_complete::{generate, shells::Shell};
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, IsTerminal, Read, Write};

use crate::exec;
#[cfg(feature = "url")]
use crate::fetch;
use crate::filter::Filter;
use crate::{
    gron_stream_reader, gron_values_reader, gron_with_filter, ungron_reader, Config, GronxError,
    EXIT_EXEC, EXIT_OK, EXIT_OPEN_FILE, EXIT_READ_INPUT,
};

const AFTER_HELP: &str = "\
Exit Codes:
  0  OK
  1  Failed to open file
  2  Failed to read input, write output, or oversized line
  3  Failed to form statements
  4  Failed to fetch URL
  5  Failed to parse statements (malformed input or robustness limits)
  6  Reserved (unused)
  7  Failed to execute --exec command

Examples:
  gronx https://api.github.com/zen
  gronx /tmp/apiresponse.json
  cat /tmp/apiresponse.json | gronx
  gronx /tmp/apiresponse.json | grep company | gronx --ungron
  gronx --json /tmp/apiresponse.json | grep likes | gronx --json --ungron
  gronx https://api.github.com/users/GabrielMatozo -p .login
  gronx /tmp/apiresponse.json --values
  gronx /tmp/apiresponse.json --exec 'notify-send'";

/// Transforms JSON (from a file or stdin) into discrete assignments to make
/// it greppable.
#[derive(Parser, Debug)]
#[command(
    name = "gronx",
    version,
    disable_version_flag = true,
    about = "Transform JSON (from a file or stdin) into discrete assignments to make it greppable",
    after_help = AFTER_HELP
)]
#[allow(clippy::struct_excessive_bools)]
pub struct Cli {
    /// Print version
    #[arg(short = 'V', long = "version", action = clap::ArgAction::Version)]
    pub version: (),

    /// Reverse the operation (turn assignments back into JSON)
    #[arg(short = 'u', long = "ungron")]
    pub ungron: bool,

    /// Print just the values of provided assignments
    #[arg(short = 'v', long = "values", visible_alias = "value")]
    pub values: bool,

    /// Colorize output (default on tty)
    #[arg(short = 'c', long = "colorize")]
    pub colorize: bool,

    /// Monochrome (don't colorize output)
    #[arg(short = 'm', long = "monochrome")]
    pub monochrome: bool,

    /// Treat each line of input as a separate JSON object
    #[arg(short = 's', long = "stream")]
    pub stream: bool,

    /// Represent gron data as JSON stream
    #[arg(short = 'j', long = "json")]
    pub json: bool,

    /// Don't sort output (preserves JSON document order; faster)
    #[arg(short = 'n', long = "no-sort")]
    pub no_sort: bool,

    /// Execute CMD for each output line, passing the line as the last argument
    #[arg(short = 'e', long = "exec", value_name = "CMD")]
    pub exec: Option<String>,

    /// Select only the subtree at PATH (e.g. .user.name, .items[0].id, .. )
    #[arg(short = 'p', long = "path", value_name = "PATH")]
    pub path: Option<String>,

    /// Keep only values containing the fixed string FIXED
    #[arg(short = 'F', long = "filter", value_name = "FIXED")]
    pub filter: Option<String>,

    /// Keep only values matching the regular expression REGEX
    #[arg(short = 'E', long = "regex", value_name = "REGEX")]
    pub regex: Option<String>,

    /// Generate shell completion script
    #[arg(long = "generate-completion", value_name = "SHELL")]
    #[cfg(feature = "completions")]
    pub generate_completion: Option<String>,

    /// Generate man page (roff format)
    #[arg(long = "generate-man")]
    #[cfg(feature = "man")]
    pub generate_man: bool,

    /// JSON file to read from, '-' for stdin (default), or a http(s) URL
    #[arg(value_name = "FILE")]
    pub input: Option<String>,
}

impl Cli {
    /// Decides whether the output should be colorized.
    ///
    /// Precedence mirrors the original: `--colorize` forces color on,
    /// otherwise color is used only when stdout is a TTY (and `NO_COLOR`
    /// is not set). `--monochrome` forces it off.
    fn color_enabled(&self) -> bool {
        let tty = io::stdout().is_terminal();
        let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
        self.color_enabled_with(tty, no_color)
    }

    fn color_enabled_with(&self, tty: bool, no_color: bool) -> bool {
        if self.colorize {
            return true;
        }
        if self.monochrome {
            return false;
        }
        tty && !no_color
    }
}

/// Opens a buffered reader for a file path or stdin (`-` or absent).
fn open_reader(path: Option<&str>) -> Result<Box<dyn BufRead>, GronxError> {
    match path {
        Some(path) if path != "-" => {
            let file = File::open(path).map_err(|e| {
                GronxError::new(EXIT_OPEN_FILE, format!("failed to open file '{path}': {e}"))
            })?;
            Ok(Box::new(BufReader::new(file)))
        }
        _ => Ok(Box::new(BufReader::new(io::stdin()))),
    }
}

/// Reads the whole input from a file argument, a URL, or from stdin (`-` or
/// absent). URLs are fetched over HTTP(S) via [`fetch::fetch_url`].
fn read_input(path: Option<&str>) -> Result<String, GronxError> {
    if let Some(p) = path {
        #[cfg(feature = "url")]
        if fetch::is_url(p) {
            return fetch::fetch_url(p);
        }
        #[cfg(not(feature = "url"))]
        if p.starts_with("http://") || p.starts_with("https://") {
            return Err(GronxError::new(
                EXIT_READ_INPUT,
                "URL input requires URL support (compile with --features url)",
            ));
        }
    }
    let mut buf = match path {
        Some(path) if path != "-" => {
            let mut file = File::open(path).map_err(|e| {
                GronxError::new(EXIT_OPEN_FILE, format!("failed to open file '{path}': {e}"))
            })?;
            let mut buf = String::new();
            file.read_to_string(&mut buf).map_err(|e| {
                GronxError::new(
                    EXIT_READ_INPUT,
                    format!("failed to read input from file '{path}': {e}"),
                )
            })?;
            buf
        }
        _ => {
            let mut buf = String::new();
            io::stdin().read_to_string(&mut buf).map_err(|e| {
                GronxError::new(EXIT_READ_INPUT, format!("failed to read input: {e}"))
            })?;
            buf
        }
    };

    // Strip UTF-8 BOM in-place if present at the start of the input
    let bom_len = buf.len() - buf.trim_start_matches('\u{feff}').len();
    if bom_len > 0 {
        buf.drain(..bom_len);
    }

    Ok(buf)
}

/// Runs a streaming line-producing function directly to stdout (with optional
/// per-line flushing) or via `--exec`, handling `BrokenPipe` cleanly.
fn run_streaming<F>(exec_cmd: Option<&str>, flush_each: bool, mut producer: F) -> i32
where
    F: FnMut(&mut dyn FnMut(String) -> Result<(), GronxError>) -> Result<(), GronxError>,
{
    if let Some(cmd) = exec_cmd {
        let runner = match exec::ExecCommand::parse(cmd) {
            Ok(r) => r,
            Err(message) => {
                eprintln!("{message}");
                return EXIT_EXEC;
            }
        };
        let mut emit_exec = |line: String| {
            runner
                .run_line(&line)
                .map_err(|message| GronxError::new(EXIT_EXEC, message))
        };
        return match producer(&mut emit_exec) {
            Ok(()) => EXIT_OK,
            Err(e) => report_error(&e),
        };
    }

    let stdout = io::stdout();
    let mut writer = BufWriter::new(stdout.lock());
    let mut broken_pipe = false;
    let mut emit_stdout = |line: String| -> Result<(), GronxError> {
        if broken_pipe {
            return Ok(());
        }
        if let Err(e) = writeln!(writer, "{line}") {
            if e.kind() == io::ErrorKind::BrokenPipe {
                broken_pipe = true;
                return Err(GronxError::new(EXIT_OK, ""));
            }
            return Err(GronxError::new(
                EXIT_READ_INPUT,
                format!("failed to write output: {e}"),
            ));
        }
        if flush_each {
            if let Err(e) = writer.flush() {
                if e.kind() == io::ErrorKind::BrokenPipe {
                    broken_pipe = true;
                    return Err(GronxError::new(EXIT_OK, ""));
                }
                return Err(GronxError::new(
                    EXIT_READ_INPUT,
                    format!("failed to write output: {e}"),
                ));
            }
        }
        Ok(())
    };

    match producer(&mut emit_stdout) {
        Ok(()) => {
            if let Err(e) = writer.flush() {
                if e.kind() != io::ErrorKind::BrokenPipe {
                    eprintln!("failed to write output: {e}");
                    return EXIT_READ_INPUT;
                }
            }
            EXIT_OK
        }
        Err(_) if broken_pipe => EXIT_OK,
        Err(e) => report_error(&e),
    }
}

/// Writes each line to stdout, or runs the `--exec` command per line.
fn write_output(lines: &[String], exec_cmd: Option<&str>) -> i32 {
    if let Some(cmd) = exec_cmd {
        return match exec::exec_lines(cmd, lines) {
            Ok(()) => EXIT_OK,
            Err(message) => {
                eprintln!("{message}");
                EXIT_EXEC
            }
        };
    }

    let stdout = io::stdout();
    let mut writer = BufWriter::new(stdout.lock());
    for line in lines {
        if let Err(e) = writeln!(writer, "{line}") {
            if e.kind() == io::ErrorKind::BrokenPipe {
                // the consumer went away (e.g. piping into `head`); stop quietly
                return EXIT_OK;
            }
            eprintln!("failed to write output: {e}");
            // exit code 2: the original has no dedicated "write" code
            return EXIT_READ_INPUT;
        }
    }
    if let Err(e) = writer.flush() {
        if e.kind() != io::ErrorKind::BrokenPipe {
            eprintln!("failed to write output: {e}");
            return EXIT_READ_INPUT;
        }
    }
    EXIT_OK
}

fn report_error(e: &GronxError) -> i32 {
    eprintln!("{e}");
    e.code
}

/// Decides whether a raw value (from `--values`) is kept by the filter.
///
/// Path queries cannot be applied to a bare value (the path is already
/// discarded), so a `-p`/`--path` filter keeps everything here; only the
/// fixed-string and regex value filters apply.
fn value_kept(filter: &Filter, value: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    if filter.path_is_set() {
        // In --values mode, path queries cannot be applied to bare values,
        // so keep everything (the path is already stripped).
        return true;
    }
    filter.value_matches(value)
}

/// Runs the CLI and returns the process exit code.
#[must_use]
pub fn run() -> i32 {
    let cli = Cli::parse();

    #[cfg(feature = "completions")]
    if let Some(shell) = &cli.generate_completion {
        let shell = match shell.as_str() {
            "bash" => Shell::Bash,
            "zsh" => Shell::Zsh,
            "fish" => Shell::Fish,
            "powershell" => Shell::PowerShell,
            "elvish" => Shell::Elvish,
            other => {
                eprintln!("unsupported shell: {other}");
                return EXIT_READ_INPUT;
            }
        };
        let mut cmd = Cli::command();
        let name = cmd.get_name().to_string();
        generate(shell, &mut cmd, name, &mut io::stdout());
        return EXIT_OK;
    }

    #[cfg(feature = "man")]
    if cli.generate_man {
        if let Err(e) = clap_mangen::Man::new(Cli::command()).render(&mut io::stdout()) {
            if e.kind() != io::ErrorKind::BrokenPipe {
                eprintln!("failed to generate man page: {e}");
                return EXIT_READ_INPUT;
            }
        }
        return EXIT_OK;
    }

    let color = cli.color_enabled();
    let cfg = Config {
        color,
        sort: !cli.no_sort,
        json: cli.json,
    };

    // Action precedence mirrors the original: ungron > values > stream > gron
    if cli.ungron {
        let reader = match open_reader(cli.input.as_deref()) {
            Ok(r) => r,
            Err(e) => return report_error(&e),
        };
        return match ungron_reader(reader, color, cli.json) {
            Ok(text) => write_output(&[text], cli.exec.as_deref()),
            Err(e) => report_error(&e),
        };
    }

    if cli.values {
        let mut reader = match open_reader(cli.input.as_deref()) {
            Ok(r) => r,
            Err(e) => return report_error(&e),
        };
        let filter = match Filter::try_new(
            cli.path.as_deref(),
            cli.filter.as_deref(),
            cli.regex.as_deref(),
        ) {
            Ok(f) => f,
            Err(e) => return report_error(&e),
        };
        return run_streaming(cli.exec.as_deref(), false, |emit| {
            gron_values_reader(&mut reader, |value| {
                if value_kept(&filter, &value) {
                    emit(value)
                } else {
                    Ok(())
                }
            })
        });
    }

    let filter = match Filter::try_new(
        cli.path.as_deref(),
        cli.filter.as_deref(),
        cli.regex.as_deref(),
    ) {
        Ok(f) => f,
        Err(e) => return report_error(&e),
    };

    if cli.stream {
        let mut reader = match open_reader(cli.input.as_deref()) {
            Ok(r) => r,
            Err(e) => return report_error(&e),
        };
        return run_streaming(cli.exec.as_deref(), true, |emit| {
            gron_stream_reader(&mut reader, &cfg, &filter, emit)
        });
    }

    let input = match read_input(cli.input.as_deref()) {
        Ok(input) => input,
        Err(e) => return report_error(&e),
    };

    match gron_with_filter(&input, &cfg, &filter) {
        Ok(lines) => write_output(&lines, cli.exec.as_deref()),
        Err(e) => report_error(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Test helper: four independent boolean flags for a Cli. Acceptable for a
    // unit-test-only constructor.
    #[allow(clippy::fn_params_excessive_bools)]
    fn cli_with(ungron: bool, values: bool, colorize: bool, monochrome: bool) -> Cli {
        Cli {
            version: (),
            ungron,
            values,
            colorize,
            monochrome,
            stream: false,
            json: false,
            no_sort: false,
            exec: None,
            path: None,
            filter: None,
            regex: None,
            #[cfg(feature = "completions")]
            generate_completion: None,
            #[cfg(feature = "man")]
            generate_man: false,
            input: None,
        }
    }

    #[test]
    fn color_enabled_forced_on_by_colorize() {
        let cli = cli_with(false, false, true, false);
        assert!(cli.color_enabled());
        // even with monochrome set, colorize takes precedence
        let cli = cli_with(false, false, true, true);
        assert!(cli.color_enabled());
    }

    #[test]
    fn color_enabled_forced_off_by_monochrome() {
        let cli = cli_with(false, false, false, true);
        assert!(!cli.color_enabled());
    }

    #[test]
    fn color_enabled_defaults_to_tty_and_no_color() {
        let cli = cli_with(false, false, false, false);
        assert!(!cli.color_enabled_with(false, false));
        assert!(cli.color_enabled_with(true, false));
        assert!(!cli.color_enabled_with(true, true));
    }
}
