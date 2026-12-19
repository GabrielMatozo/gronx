//! Support for the `--exec` flag (gronx extension; the original gron does not have this).
//!
//! For each output line, executes a command passing the line as the last
//! argument. The command line is split into words respecting single and
//! double quotes and backslash escapes (no shell dependency, so it works on
//! any platform).

use std::process::Command;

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
    if in_word {
        words.push(current);
    }
    words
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
    /// Returns an error if the command string is empty or contains only
    /// whitespace.
    pub fn parse(cmd: &str) -> Result<Self, String> {
        let mut words = split_words(cmd);
        if words.is_empty() {
            return Err("empty command in --exec".to_string());
        }
        let program = words.remove(0);
        Ok(Self {
            program,
            args: words,
        })
    }

    /// Runs the command once with `line` appended as the final argument.
    ///
    /// # Errors
    ///
    /// Returns an error if the command fails to start or exits with a non-zero status.
    pub fn run_line(&self, line: &str) -> Result<(), String> {
        let status = Command::new(&self.program)
            .args(&self.args)
            .arg(line)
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

/// Executes `cmd` for each line, passing the line as the final argument.
///
/// The child's stdout/stderr are inherited (they go to the process's stdout).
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
    fn splits_exec_failure() {
        // Use a command that fails
        let result = exec_lines("false", &["line".to_string()]);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.contains("command 'false' exited with"));
        assert!(err.contains("line: line"));
    }

    #[test]
    fn splits_exec_with_args_and_quotes() {
        // Test --exec with complex command line
        let result = exec_lines(r#"echo "hello world""#, &["test".to_string()]);
        assert!(result.is_ok());
    }
}
