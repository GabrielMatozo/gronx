//! grust — a Rust port of [gron](https://github.com/tomnomnom/gron).
//!
//! Transforms JSON (from a file or stdin) into discrete assignments to make it
//! greppable, and can reconstruct JSON from those assignments (`ungron`).
//!
//! ```
//! use grust::{gron, Config};
//!
//! let cfg = Config { color: false, sort: true, json: false };
//! let lines = gron(r#"{"name":"Tom","likes":["code"]}"#, &cfg).unwrap();
//! assert_eq!(
//!     lines,
//!     vec!["json = {};", "json.likes = [];", "json.likes[0] = \"code\";", "json.name = \"Tom\";"]
//! );
//! ```

pub mod cli;
pub mod exec;
pub mod flatten;
pub mod identifier;
pub mod lexer;
pub mod token;
pub mod ungron;

pub use flatten::Statement;
pub use token::{Token, TokenType};

use crate::flatten::{fill, jsonify, less, statement_to_color_string, statement_to_string};

/// Maximum line length in stream/ungron mode (1 MiB, same as the original).
pub const MAX_LINE_BYTES: usize = 1024 * 1024;

// Exit codes (match the original gron)
pub const EXIT_OK: u32 = 0;
pub const EXIT_OPEN_FILE: u32 = 1;
pub const EXIT_READ_INPUT: u32 = 2;
pub const EXIT_FORM_STATEMENTS: u32 = 3;
pub const EXIT_FETCH_URL: u32 = 4;
pub const EXIT_PARSE_STATEMENTS: u32 = 5;
pub const EXIT_JSON_ENCODE: u32 = 6;
/// grust extension (original gron has no `--exec`).
pub const EXIT_EXEC: u32 = 7;

/// An execution error with the appropriate exit code.
#[derive(Debug, Clone)]
pub struct GrustError {
    pub code: u32,
    pub message: String,
}

impl GrustError {
    pub fn new(code: u32, message: impl Into<String>) -> Self {
        GrustError {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for GrustError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for GrustError {}

/// Options affecting gron/stream output.
#[derive(Debug, Clone, Copy)]
pub struct Config {
    /// Whether to apply ANSI color to output.
    pub color: bool,
    /// Whether to sort output (natural, like gron). If `false`, preserves
    /// the JSON document order.
    pub sort: bool,
    /// Whether to emit the JSON-stream representation (`--json`).
    pub json: bool,
}

/// Parses only the first JSON value from the input (ignores trailing
/// content, like Go's `json.Decoder` which reads a single value).
fn parse_first_value(input: &str) -> Result<serde_json::Value, serde_json::Error> {
    let mut stream = serde_json::Deserializer::from_str(input).into_iter::<serde_json::Value>();
    match stream.next() {
        Some(res) => res,
        None => Err(serde_json::Error::io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "EOF while parsing a value",
        ))),
    }
}

fn sort_statements(ss: &mut [Statement]) {
    ss.sort_by(|a, b| {
        if less(a, b) {
            std::cmp::Ordering::Less
        } else if less(b, a) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
}

fn render_statement(s: &Statement, color: bool) -> String {
    if color {
        statement_to_color_string(s)
    } else {
        statement_to_string(s)
    }
}

/// The `gron` action: flattens a JSON document into assignments.
///
/// # Errors
///
/// Returns `GrustError` with `EXIT_FORM_STATEMENTS` on invalid JSON.
///
/// # Examples
///
/// ```
/// use grust::{gron, Config};
///
/// let cfg = Config { color: false, sort: true, json: false };
/// let out = gron("{\"a\":1}", &cfg).unwrap();
/// assert_eq!(out, ["json = {};", "json.a = 1;"]);
/// ```
pub fn gron(input: &str, cfg: &Config) -> Result<Vec<String>, GrustError> {
    let value = parse_first_value(input).map_err(|e| {
        GrustError::new(
            EXIT_FORM_STATEMENTS,
            format!("failed to form statements: {e}"),
        )
    })?;

    let prefix = vec![Token::new("json", TokenType::Bare)];
    let mut ss: Vec<Statement> = Vec::new();
    fill(&mut ss, &prefix, &value);

    if cfg.sort {
        sort_statements(&mut ss);
    }

    let mut out = Vec::with_capacity(ss.len());
    for s in ss {
        let line = if cfg.json {
            let js = jsonify(&s).map_err(|e| {
                GrustError::new(
                    EXIT_FORM_STATEMENTS,
                    format!("failed to form statements: {e}"),
                )
            })?;
            render_statement(&js, cfg.color)
        } else {
            render_statement(&s, cfg.color)
        };
        out.push(line);
    }
    Ok(out)
}

fn make_stream_prefix(index: usize) -> Statement {
    vec![
        Token::new("json", TokenType::Bare),
        Token::new("[", TokenType::LBrace),
        Token::new(index.to_string(), TokenType::NumericKey),
        Token::new("]", TokenType::RBrace),
    ]
}

/// The `stream` action: treats each input line as a separate JSON object,
/// prefixing each with `json[i]` (and emitting `json = [];` at the top).
///
/// # Errors
///
/// Returns `GrustError` with `EXIT_FORM_STATEMENTS` on any invalid line.
///
/// # Examples
///
/// ```
/// use grust::{gron_stream, Config};
///
/// let cfg = Config { color: false, sort: true, json: false };
/// let out = gron_stream("{\"a\":1}\n{\"b\":2}\n", &cfg).unwrap();
/// assert_eq!(
///     out,
///     ["json = [];", "json[0] = {};", "json[0].a = 1;", "json[1] = {};", "json[1].b = 2;"]
/// );
/// ```
pub fn gron_stream(input: &str, cfg: &Config) -> Result<Vec<String>, GrustError> {
    let mut out = Vec::new();

    let top = vec![
        Token::new("json", TokenType::Bare),
        Token::new("=", TokenType::Equals),
        Token::new("[]", TokenType::EmptyArray),
        Token::new(";", TokenType::Semi),
    ];
    let top_line = if cfg.json {
        let js = jsonify(&top).map_err(|e| {
            GrustError::new(
                EXIT_FORM_STATEMENTS,
                format!("failed to form statements: {e}"),
            )
        })?;
        render_statement(&js, cfg.color)
    } else {
        render_statement(&top, cfg.color)
    };
    out.push(top_line);

    for (index, line) in input.lines().enumerate() {
        if line.len() > MAX_LINE_BYTES {
            return Err(GrustError::new(
                EXIT_FORM_STATEMENTS,
                "input line exceeds 1 MiB limit",
            ));
        }
        let value = parse_first_value(line).map_err(|e| {
            GrustError::new(
                EXIT_FORM_STATEMENTS,
                format!("failed to form statements: {e}"),
            )
        })?;

        let prefix = make_stream_prefix(index);

        let mut ss: Vec<Statement> = Vec::new();
        fill(&mut ss, &prefix, &value);
        if cfg.sort {
            sort_statements(&mut ss);
        }
        for s in ss {
            let rendered = if cfg.json {
                let js = jsonify(&s).map_err(|e| {
                    GrustError::new(
                        EXIT_FORM_STATEMENTS,
                        format!("failed to form statements: {e}"),
                    )
                })?;
                render_statement(&js, cfg.color)
            } else {
                render_statement(&s, cfg.color)
            };
            out.push(rendered);
        }
    }
    Ok(out)
}

/// The `values` action: prints just the scalar values from gron statements
/// (no quotes, like `jq -r`).
///
/// # Errors
///
/// Returns `GrustError` with `EXIT_PARSE_STATEMENTS` on empty/malformed lines.
///
/// # Examples
///
/// ```
/// use grust::gron_values;
///
/// let out = gron_values("json = {};\njson.name = \"Tom\";\njson.likes[0] = \"code\";\n").unwrap();
/// assert_eq!(out, ["Tom", "code"]);
/// ```
pub fn gron_values(input: &str) -> Result<Vec<String>, GrustError> {
    let mut out = Vec::new();
    for line in input.lines() {
        let mut s = crate::lexer::statement_from_string(line);
        if s.is_empty() {
            return Err(GrustError::new(
                EXIT_PARSE_STATEMENTS,
                format!("failed to parse '{line}' as gron statement"),
            ));
        }
        // strip the leading 'json' bare key
        if s[0].typ == TokenType::Bare && s[0].text == "json" {
            s.remove(0);
        }
        // strip the leftover '.' or '[' (if any)
        if let Some(first) = s.first() {
            if first.typ == TokenType::Dot || first.typ == TokenType::LBrace {
                s.remove(0);
            }
        }
        // after stripping the prefixes the statement must still carry a value;
        // a bare 'json' word would otherwise leave nothing and panic below
        if s.is_empty() {
            return Err(GrustError::new(
                EXIT_PARSE_STATEMENTS,
                format!("failed to parse '{line}' as gron statement"),
            ));
        }
        for t in &s {
            match t.typ {
                TokenType::Str => {
                    if let Ok(text) = serde_json::from_str::<String>(&t.text) {
                        out.push(text);
                    }
                }
                TokenType::Number | TokenType::True | TokenType::False | TokenType::Null => {
                    out.push(t.text.clone());
                }
                _ => {}
            }
        }
    }
    Ok(out)
}

/// The `ungron` action: reconstructs JSON from gron statements.
///
/// # Errors
///
/// Returns `GrustError` with `EXIT_PARSE_STATEMENTS` on unparseable lines.
///
/// # Examples
///
/// ```
/// use grust::ungron;
///
/// let out = ungron("json.a = 1;\njson.b = [];\njson.b[0] = \"x\";\n", false, false).unwrap();
/// assert_eq!(out, ["{\n  \"a\": 1,\n  \"b\": [\n    \"x\"\n  ]\n}"]);
/// ```
pub fn ungron(input: &str, color: bool, json_spec: bool) -> Result<Vec<String>, GrustError> {
    let mut ss: Vec<Statement> = Vec::new();
    for line in input.lines() {
        if line.len() > MAX_LINE_BYTES {
            return Err(GrustError::new(
                EXIT_READ_INPUT,
                "input line exceeds 1 MiB limit",
            ));
        }
        if json_spec {
            let s = crate::ungron::statement_from_json_spec(line).map_err(|e| {
                GrustError::new(
                    EXIT_PARSE_STATEMENTS,
                    format!("failed to parse statements: {e}"),
                )
            })?;
            ss.push(s);
        } else {
            ss.push(crate::lexer::statement_from_string(line));
        }
    }

    let merged = crate::ungron::to_interface(&ss).map_err(|e| {
        GrustError::new(
            EXIT_PARSE_STATEMENTS,
            format!("failed to parse statements: {e}"),
        )
    })?;

    let text = crate::ungron::pretty_value(&merged, color);
    Ok(vec![text])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gron_str(input: &str, cfg: &Config) -> Vec<String> {
        gron(input, cfg).unwrap()
    }

    #[test]
    fn gron_rejects_invalid_json() {
        assert!(gron(
            "{invalid",
            &Config {
                color: false,
                sort: true,
                json: false
            }
        )
        .is_err());
        assert!(gron(
            "",
            &Config {
                color: false,
                sort: true,
                json: false
            }
        )
        .is_err());
        assert!(gron(
            "42",
            &Config {
                color: false,
                sort: true,
                json: false
            }
        )
        .is_ok());
    }

    #[test]
    fn gron_handles_root_scalars() {
        assert_eq!(
            gron_str(
                "42",
                &Config {
                    color: false,
                    sort: true,
                    json: false
                }
            ),
            ["json = 42;"]
        );
        assert_eq!(
            gron_str(
                "\"hi\"",
                &Config {
                    color: false,
                    sort: true,
                    json: false
                }
            ),
            ["json = \"hi\";"]
        );
        assert_eq!(
            gron_str(
                "null",
                &Config {
                    color: false,
                    sort: true,
                    json: false
                }
            ),
            ["json = null;"]
        );
        assert_eq!(
            gron_str(
                "[]",
                &Config {
                    color: false,
                    sort: true,
                    json: false
                }
            ),
            ["json = [];"]
        );
        assert_eq!(
            gron_str(
                "{}",
                &Config {
                    color: false,
                    sort: true,
                    json: false
                }
            ),
            ["json = {};"]
        );
    }

    #[test]
    fn gron_ignores_trailing_garbage_like_go() {
        // the decoder reads only the first JSON value
        assert_eq!(
            gron_str(
                "{\"a\":1} garbage",
                &Config {
                    color: false,
                    sort: true,
                    json: false
                }
            ),
            ["json = {};", "json.a = 1;"]
        );
    }

    #[test]
    fn stream_prefixes_each_line() {
        let out = gron_stream(
            "{\"a\":1}\n{\"b\":2}\n",
            &Config {
                color: false,
                sort: true,
                json: false,
            },
        )
        .unwrap();
        assert_eq!(
            out,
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
    fn stream_empty_input_emits_top_only() {
        let out = gron_stream(
            "",
            &Config {
                color: false,
                sort: true,
                json: false,
            },
        )
        .unwrap();
        assert_eq!(out, ["json = [];"]);
    }

    #[test]
    fn stream_fails_on_invalid_line() {
        assert!(gron_stream(
            "{\"a\":1}\nnot json\n",
            &Config {
                color: false,
                sort: true,
                json: false
            },
        )
        .is_err());
    }

    #[test]
    fn values_extracts_only_scalars() {
        let out = gron_values(
            "json = {};\njson.name = \"Tom\";\njson.likes[0] = \"code\";\njson[1].n = 7;\n",
        )
        .unwrap();
        assert_eq!(out, ["Tom", "code", "7"]);
    }

    #[test]
    fn values_ignores_empty_containers() {
        let out = gron_values("json.o = {};\n").unwrap();
        assert!(out.is_empty());
    }

    #[test]
    fn values_rejects_empty_line() {
        assert!(gron_values("json.a = 1;\n\n").is_err());
    }

    #[test]
    fn ungron_reconstructs_from_multiline() {
        let out = ungron(
            "json.a = 1;\njson.b = [];\njson.b[0] = \"x\";\n",
            false,
            false,
        )
        .unwrap();
        assert_eq!(out, ["{\n  \"a\": 1,\n  \"b\": [\n    \"x\"\n  ]\n}"]);
    }

    #[test]
    fn no_sort_preserves_document_order() {
        let lines = gron_str(
            r#"{"zeta":1,"alpha":2}"#,
            &Config {
                color: false,
                sort: false,
                json: false,
            },
        );
        assert_eq!(lines, ["json = {};", "json.zeta = 1;", "json.alpha = 2;"]);
    }
}
