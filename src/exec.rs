//! Support for the `--exec` flag (gronx extension; the original gron does not have this).
//!
//! For each output line, executes a command. If any argument contains a `{}`
//! placeholder, the line is substituted there (in every argument) and *not*
//! appended; otherwise the line is passed as the last argument, mirroring
//! `xargs`-style usage. The command line is split into words respecting
//! single and double quotes and backslash escapes (no shell dependency, so
//! it works on any platform).

use std::process::{Command, Stdio};

/// Splits a command line into words, respecting quotes and escapes.
///
/// Rules:
/// - whitespace separates words;
/// - `"..."` and `'...'` group text (including spaces);
/// - `\c` escapes the next character outside single quotes.
///
/// # Examples
///
/// ```
/// use gronx::exec::split_words;
///
/// assert_eq!(split_words("echo a b c"), ["echo", "a", "b", "c"]);
/// assert_eq!(split_words("prog \"a b\" 'c d'"), ["prog", "a b", "c d"]);
/// assert_eq!(split_words(r"prog a\ b"), ["prog", "a b"]);
/// assert_eq!(split_words("prog \"a\\\"b\""), ["prog", "a\"b"]);
/// ```
#[must_use]
pub fn split_words(cmd: &str) -> Vec<String> {
    split_words_checked(cmd).0
}

/// Like [`split_words`], but also reports whether the command ended inside a
/// quote or after a trailing backslash (which would silently swallow input).
fn split_words_checked(cmd: &str) -> (Vec<String>, bool) {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut escape = false;

    for c in cmd.chars() {
        if escape {
            // after `\`, the next char is taken literally (outside single quotes)
            current.push(c);
            escape = false;
            in_word = true;
            continue;
        }
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if c == '\\' && q == '"' {
                    escape = true;
                } else {
                    current.push(c);
                }
                in_word = true;
            }
            None => match c {
                '"' | '\'' => {
                    quote = Some(c);
                    in_word = true;
                }
                '\\' => escape = true,
                c if c.is_whitespace() => {
                    if in_word {
                        words.push(std::mem::take(&mut current));
                        in_word = false;
                    }
                }
                c => {
                    current.push(c);
                    in_word = true;
                }
            },
        }
    }
    let unclosed = quote.is_some() || escape;
    if in_word {
        words.push(current);
    }
    (words, unclosed)
}

/// Pre-parsed `--exec` command ready to run once per streamed output line.
#[derive(Debug, Clone)]
pub struct ExecCommand {
    program: String,
    args: Vec<String>,
}

impl ExecCommand {
    /// Parses a command template with [`split_words`].
    ///
    /// # Errors
    ///
    /// Returns an error if the command string is empty, contains only
    /// whitespace, or ends with an unclosed quote / trailing backslash.
    pub fn parse(cmd: &str) -> Result<Self, String> {
        let (mut words, unclosed) = split_words_checked(cmd);
        if unclosed {
            return Err(format!(
                "unclosed quote or trailing backslash in --exec: {cmd}"
            ));
        }
        if words.is_empty() {
            return Err("empty command in --exec".to_string());
        }
        let program = words.remove(0);
        Ok(Self {
            program,
            args: words,
        })
    }

    /// Runs the command once for `line`.
    ///
    /// When any argument contains `{}`, the line replaces it in every
    /// argument and is not appended; otherwise the line is appended as the
    /// final argument.
    ///
    /// # Errors
    ///
    /// Returns an error if the command fails to start or exits with a non-zero status.
    pub fn run_line(&self, line: &str) -> Result<(), String> {
        let mut cmd = Command::new(&self.program);
        if self.args.iter().any(|a| a.contains("{}")) {
            for arg in &self.args {
                cmd.arg(arg.replace("{}", line));
            }
        } else {
            cmd.args(&self.args).arg(line);
        }
        // Do not inherit stdin: in stream/pipeline mode a child that reads
        // stdin would consume gronx's input.
        let status = cmd
            .stdin(Stdio::null())
            .status()
            .map_err(|e| format!("failed to execute '{}': {e}", self.program))?;
        if !status.success() {
            return Err(format!(
                "command '{}' exited with {status} (line: {line})",
                self.program
            ));
        }
        Ok(())
    }
}

/// Executes `cmd` for each line. Lines replace `{}` placeholders when the
/// command has one, otherwise each line is passed as the final argument.
///
/// The child's stdout/stderr are inherited (they go to the process's stdout).
/// The child's stdin is `/dev/null` so it cannot consume gronx's input.
/// If the command cannot be started or exits with a non-zero status, an
/// error is returned.
///
/// # Errors
///
/// Returns an error if the command fails to start or any invocation exits with a non-zero status.
pub fn exec_lines(cmd: &str, lines: &[String]) -> Result<(), String> {
    let runner = ExecCommand::parse(cmd)?;
    for line in lines {
        runner.run_line(line)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_simple() {
        assert_eq!(split_words("echo oi"), ["echo", "oi"]);
        assert_eq!(split_words("  a   b  c "), ["a", "b", "c"]);
    }

    #[test]
    fn splits_quoted() {
        assert_eq!(
            split_words("sh -c 'echo \"oi mundo\"'"),
            ["sh", "-c", "echo \"oi mundo\""]
        );
        assert_eq!(split_words("prog \"a b\" 'c d'"), ["prog", "a b", "c d"]);
    }

    #[test]
    fn splits_escapes() {
        assert_eq!(split_words(r"prog a\ b"), ["prog", "a b"]);
        assert_eq!(split_words("prog \"a\\\"b\""), ["prog", "a\"b"]);
    }

    #[test]
    fn empty_command_returns_empty_vec() {
        assert_eq!(split_words("   "), [] as [String; 0]);
    }

    // --- Added tests for coverage gaps ---

    #[test]
    fn splits_backslash_escape_outside_quotes() {
        // \ followed by space/newline outside quotes becomes literal
        assert_eq!(split_words(r"cmd a\ b"), ["cmd", "a b"]);
        assert_eq!(split_words(r"cmd foo\bar"), ["cmd", "foobar"]);
    }

    #[test]
    fn splits_escape_inside_double_quotes() {
        // Inside double quotes, \ escapes the next char (backslash dropped)
        assert_eq!(split_words(r#"cmd "a\"b""#), ["cmd", "a\"b"]);
        // `\n` inside double quotes: `\` escapes `n`, producing a literal `n`
        assert_eq!(split_words(r#"cmd "x\n""#), ["cmd", "xn"]);
        // escaped backslash `\\` produces a single backslash
        assert_eq!(split_words(r#"cmd "x\\""#), ["cmd", "x\\"]);
        // a trailing backslash with no following char is dropped
        assert_eq!(split_words(r#"cmd "a\"#), ["cmd", "a"]);
    }

    #[test]
    fn splits_no_escape_inside_single_quotes() {
        // Inside single quotes the backslash is literal (no escaping).
        // `\'` keeps the backslash: the single quote does not need escaping
        // in the same way as double quotes, so `a\'b` -> `a\b`.
        assert_eq!(split_words(r"cmd 'a\'b'"), ["cmd", "a\\b"]);
        // `\n` is kept literally as backslash + n
        assert_eq!(split_words(r"cmd 'a\nb'"), ["cmd", "a\\nb"]);
        // `\\` is kept literally as two backslashes
        assert_eq!(split_words(r"cmd 'a\\b'"), ["cmd", "a\\\\b"]);
    }

    #[test]
    fn splits_whitespace_ends_word() {
        assert_eq!(split_words("a   b\tc\n d"), ["a", "b", "c", "d"]);
    }

    #[test]
    fn splits_empty_command_error() {
        let result = exec_lines("", &["line".to_string()]);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("empty command"));
    }

    #[test]
    fn unclosed_quote_is_an_error() {
        let result = ExecCommand::parse("echo \"unterminated");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("unclosed quote"));
        let result = ExecCommand::parse("echo 'unterminated");
        assert!(result.is_err());
    }

    #[test]
    fn trailing_backslash_is_an_error() {
        let result = ExecCommand::parse("echo foo\\");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("trailing backslash"));
    }

    #[test]
    fn splits_exec_failure() {
        // Use a command that fails
        let result = exec_lines("false", &["line".to_string()]);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.contains("command 'false' exited with"));
        assert!(err.contains("line: line"));
    }

    #[cfg(unix)]
    #[test]
    fn splits_exec_with_args_and_quotes() {
        // Test --exec with complex command line
        let result = exec_lines(r#"echo "hello world""#, &["test".to_string()]);
        assert!(result.is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn placeholder_substitutes_line_in_args() {
        // `{}` in the command receives the line; the line is NOT appended.
        let path = std::env::temp_dir().join(format!("gronx-exec-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&path);
        // Use sh -c 'printf %s "$1" > file' sh {} — {} becomes the first arg after "sh"
        let cmd = format!("sh -c 'printf %s \"$1\" > {}' sh {{}}", path.display());
        let runner = ExecCommand::parse(&cmd).unwrap();
        runner.run_line("hello world").unwrap();
        let content = std::fs::read_to_string(&path).unwrap();
        assert_eq!(content, "hello world");
        std::fs::remove_file(&path).ok();
    }

    #[cfg(unix)]
    #[test]
    fn without_placeholder_line_is_appended() {
        // No `{}`: the line arrives as the last argument ($1).
        // Need a dummy $0: sh -c 'script' dummy $1
        let runner =
            ExecCommand::parse("sh -c 'test \"$#\" -eq 1 && test \"$1\" = hello' sh").unwrap();
        runner.run_line("hello").unwrap();
    }
}
