//! Support for the `--exec` flag (grust extension; the original gron does not have this).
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
/// use grust::exec::split_words;
///
/// assert_eq!(split_words("echo a b c"), ["echo", "a", "b", "c"]);
/// assert_eq!(split_words("prog \"a b\" 'c d'"), ["prog", "a b", "c d"]);
/// assert_eq!(split_words(r"prog a\ b"), ["prog", "a b"]);
/// assert_eq!(split_words("prog \"a\\\"b\""), ["prog", "a\"b"]);
/// ```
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

/// Executes `cmd` for each line, passing the line as the final argument.
///
/// The child's stdout/stderr are inherited (they go to the process's stdout).
/// If the command cannot be started or exits with a non-zero status, an
/// error is returned.
pub fn exec_lines(cmd: &str, lines: &[String]) -> Result<(), String> {
    let words = split_words(cmd);
    if words.is_empty() {
        return Err("empty command in --exec".to_string());
    }
    let program = &words[0];
    let args = &words[1..];

    for line in lines {
        let mut child = Command::new(program);
        child.args(args).arg(line);
        let status = child
            .status()
            .map_err(|e| format!("failed to execute '{program}': {e}"))?;
        if !status.success() {
            return Err(format!(
                "command '{program}' exited with {status} (line: {line})"
            ));
        }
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
        assert!(split_words("   ").is_empty());
    }
}
