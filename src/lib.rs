//! gronx — a Rust port of [gron](https://github.com/tomnomnom/gron).
//!
//! Transforms JSON (from a file or stdin) into discrete assignments to make it
//! greppable, and can reconstruct JSON from those assignments (`ungron`).
//!
//! ```
//! use gronx::{gron, Config};
//!
//! let cfg = Config { color: false, sort: true, json: false };
//! let lines = gron(r#"{"name":"Tom","likes":["code"]}"#, &cfg).unwrap();
//! assert_eq!(
//!     lines,
//!     vec!["json = {};", "json.likes = [];", "json.likes[0] = \"code\";", "json.name = \"Tom\";"]
//! );
//! ```

#![forbid(unsafe_code)]

use std::cmp::Ordering;
use std::io::{self, BufRead, Read};

pub mod cli;
pub mod exec;
#[cfg(feature = "url")]
pub mod fetch;
pub mod filter;
pub mod flatten;
pub mod identifier;
pub mod lexer;
pub mod stream;
pub mod token;
pub mod ungron;

pub use filter::Filter;
pub use flatten::Statement;
pub use token::{Token, TokenType};

#[cfg(feature = "url")]
pub use fetch::is_url;

use crate::flatten::{
    check_limits, jsonify, statement_to_color_string, statement_to_string, visit, write_statement,
    write_statement_color, VisitError,
};

/// Maximum line length in stream/ungron mode (1 MiB, same as the original).
pub const MAX_LINE_BYTES: usize = 1024 * 1024;

// Exit codes (match the original gron)
pub const EXIT_OK: i32 = 0;
pub const EXIT_OPEN_FILE: i32 = 1;
pub const EXIT_READ_INPUT: i32 = 2;
pub const EXIT_FORM_STATEMENTS: i32 = 3;
pub const EXIT_FETCH_URL: i32 = 4;
pub const EXIT_PARSE_STATEMENTS: i32 = 5;
pub const EXIT_JSON_ENCODE: i32 = 6;
/// gronx extension (original gron has no `--exec`).
pub const EXIT_EXEC: i32 = 7;

/// An execution error with the appropriate exit code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GronxError {
    pub code: i32,
    pub message: String,
}

impl GronxError {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        GronxError {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for GronxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for GronxError {}

/// Options affecting gron/stream output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    /// Whether to apply ANSI color to output.
    pub color: bool,
    /// Whether to sort output (natural, like gron). If `false`, preserves
    /// the JSON document order.
    pub sort: bool,
    /// Whether to emit the JSON-stream representation (`--json`).
    pub json: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            color: false,
            sort: true,
            json: false,
        }
    }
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

fn cmp_numeric_key(a: &str, b: &str) -> Ordering {
    let is_ascii_digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if is_ascii_digits(a) && is_ascii_digits(b) {
        let a_trim = a.trim_start_matches('0');
        let b_trim = b.trim_start_matches('0');
        return a_trim
            .len()
            .cmp(&b_trim.len())
            .then_with(|| a_trim.cmp(b_trim));
    }
    let ia: i64 = a.parse().unwrap_or(0);
    let ib: i64 = b.parse().unwrap_or(0);
    ia.cmp(&ib)
}

#[cfg(test)]
fn sort_statements(ss: &mut [Statement]) {
    ss.sort_by(cmp_statements);
}

/// Compare two statements using gron's natural sort order.
/// Returns Ordering (not bool) for use with `sort_by`.
pub(crate) fn cmp_statements(a: &Statement, b: &Statement) -> Ordering {
    for (i, ta) in a.iter().enumerate() {
        if b.len() < i + 1 {
            return Ordering::Greater;
        }
        if *ta == b[i] {
            continue;
        }
        let tb = &b[i];
        if ta.typ == TokenType::Equals {
            return Ordering::Less;
        }
        if tb.typ == TokenType::Equals {
            return Ordering::Greater;
        }
        // Two numeric keys: allocation-free integer comparison
        if ta.typ == TokenType::NumericKey && tb.typ == TokenType::NumericKey {
            return cmp_numeric_key(&ta.text, &tb.text);
        }
        // If neither token is a number, just do a string comparison
        if ta.typ != TokenType::Number || tb.typ != TokenType::Number {
            return ta.text.cmp(&tb.text);
        }
        // Two numbers: total-order floating point comparison
        let na: f64 = ta.text.parse().unwrap_or(0.0);
        let nb: f64 = tb.text.parse().unwrap_or(0.0);
        match na.total_cmp(&nb) {
            Ordering::Equal => {}
            ord => return ord,
        }
    }
    a.len().cmp(&b.len())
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
/// Returns `GronxError` with `EXIT_FORM_STATEMENTS` on invalid JSON.
///
/// # Examples
///
/// ```
/// use gronx::{gron, Config};
///
/// let cfg = Config { color: false, sort: true, json: false };
/// let out = gron("{\"a\":1}", &cfg).unwrap();
/// assert_eq!(out, ["json = {};", "json.a = 1;"]);
/// ```
pub fn gron(input: &str, cfg: &Config) -> Result<Vec<String>, GronxError> {
    gron_with_filter(input, cfg, &Filter::default())
}

/// Formats one statement into `out`, applying `--json` and color settings.
fn write_rendered(s: &[Token], cfg: Config, out: &mut String) -> Result<(), GronxError> {
    if cfg.json {
        let js = jsonify(s).map_err(|e| {
            GronxError::new(
                EXIT_FORM_STATEMENTS,
                format!("failed to form statements: {e}"),
            )
        })?;
        if cfg.color {
            write_statement_color(&js, out);
        } else {
            write_statement(&js, out);
        }
    } else if cfg.color {
        write_statement_color(s, out);
    } else {
        write_statement(s, out);
    }
    Ok(())
}

fn map_visit_error(err: VisitError<GronxError>) -> GronxError {
    match err {
        VisitError::Flatten(msg) => GronxError::new(
            EXIT_FORM_STATEMENTS,
            format!("failed to form statements: {msg}"),
        ),
        VisitError::Emit(err) => err,
    }
}

/// The `gron` action with an optional [`Filter`] (path query / value filters)
/// applied to the flattened statements before rendering.
///
/// Statements are visited in sorted (or document) order directly during the
/// traversal, so no intermediate statement list is built.
///
/// # Errors
///
/// Returns `GronxError` with `EXIT_FORM_STATEMENTS` on invalid JSON.
pub fn gron_with_filter(
    input: &str,
    cfg: &Config,
    filter: &Filter,
) -> Result<Vec<String>, GronxError> {
    let value = parse_first_value(input).map_err(|e| {
        GronxError::new(
            EXIT_FORM_STATEMENTS,
            format!("failed to form statements: {e}"),
        )
    })?;

    let prefix = vec![Token::new("json", TokenType::Bare)];
    let mut out = Vec::new();
    let mut buf = String::new();
    visit(&value, &prefix, cfg.sort, |s| {
        if filter.is_empty() || filter.matches(s) {
            buf.clear();
            write_rendered(s, *cfg, &mut buf)?;
            out.push(buf.clone());
        }
        Ok(())
    })
    .map_err(map_visit_error)?;
    Ok(out)
}

/// Flattens `input` and passes each rendered line to `emit` without
/// materializing the full output in memory.
///
/// Extra memory beyond the parsed JSON value is `O(depth)` plus the length of
/// the current line. Flattening limits are checked before the first line is
/// emitted, so errors never leave partial output behind.
///
/// # Errors
///
/// Returns `GronxError` with `EXIT_FORM_STATEMENTS` on invalid JSON or
/// flattening limits, or forwards any error returned by `emit`.
///
/// # Examples
///
/// ```
/// use gronx::{gron_each_line, Config, Filter};
///
/// let cfg = Config::default();
/// let mut lines = Vec::new();
/// gron_each_line(r#"{"a":1}"#, &cfg, &Filter::default(), |line| {
///     lines.push(line.to_string());
///     Ok(())
/// }).unwrap();
/// assert_eq!(lines, ["json = {};", "json.a = 1;"]);
/// ```
pub fn gron_each_line<F>(
    input: &str,
    cfg: &Config,
    filter: &Filter,
    mut emit: F,
) -> Result<(), GronxError>
where
    F: FnMut(&str) -> Result<(), GronxError>,
{
    let value = parse_first_value(input).map_err(|e| {
        GronxError::new(
            EXIT_FORM_STATEMENTS,
            format!("failed to form statements: {e}"),
        )
    })?;
    check_limits(&value).map_err(|e| {
        GronxError::new(
            EXIT_FORM_STATEMENTS,
            format!("failed to form statements: {e}"),
        )
    })?;

    let prefix = vec![Token::new("json", TokenType::Bare)];
    let mut buf = String::new();
    visit(&value, &prefix, cfg.sort, |s| {
        if filter.is_empty() || filter.matches(s) {
            buf.clear();
            write_rendered(s, *cfg, &mut buf)?;
            emit(&buf)?;
        }
        Ok(())
    })
    .map_err(map_visit_error)
}

/// Like [`gron_each_line`], but streams the JSON input instead of parsing it
/// into a full [`serde_json::Value`] first.
///
/// Peak memory is `O(depth)` (plus the longest value and, for sorted objects,
/// that object's entries) rather than scaling with the document size.
///
/// # Errors
///
/// Returns `GronxError` with `EXIT_FORM_STATEMENTS` on invalid JSON or
/// flattening limits, or forwards any error returned by `emit`.
pub fn gron_each_line_streaming<F>(
    input: &str,
    cfg: &Config,
    filter: &Filter,
    mut emit: F,
) -> Result<(), GronxError>
where
    F: FnMut(&str) -> Result<(), GronxError>,
{
    let mut buf = String::new();
    crate::stream::flatten_str(input, cfg.sort, &mut |s| {
        if filter.is_empty() || filter.matches(s) {
            buf.clear();
            write_rendered(s, *cfg, &mut buf)?;
            emit(&buf)?;
        }
        Ok(())
    })
    .map_err(map_visit_error)
}

fn make_stream_prefix(index: usize) -> Statement {
    vec![
        Token::new("json", TokenType::Bare),
        Token::new("[", TokenType::LBrace),
        Token::new(index.to_string(), TokenType::NumericKey),
        Token::new("]", TokenType::RBrace),
    ]
}

pub(crate) fn read_line_limited<R: BufRead>(
    reader: &mut R,
    raw: &mut Vec<u8>,
    oversize_code: i32,
    is_first: bool,
) -> Result<Option<String>, GronxError> {
    raw.clear();
    let max_read = (MAX_LINE_BYTES + 2) as u64;
    let bytes_read = reader
        .by_ref()
        .take(max_read)
        .read_until(b'\n', raw)
        .map_err(|e| GronxError::new(EXIT_READ_INPUT, format!("failed to read input: {e}")))?;
    if bytes_read == 0 {
        return Ok(None);
    }
    if raw.ends_with(b"\n") {
        raw.pop();
        if raw.ends_with(b"\r") {
            raw.pop();
        }
    }
    if is_first && raw.starts_with(b"\xEF\xBB\xBF") {
        raw.drain(..3);
    }
    if raw.len() > MAX_LINE_BYTES {
        return Err(GronxError::new(
            oversize_code,
            "input line exceeds 1 MiB limit",
        ));
    }
    // Use std::mem::take to avoid cloning the buffer; the caller reuses it and
    // clears it at the start of the next iteration anyway.
    String::from_utf8(std::mem::take(raw))
        .map(Some)
        .map_err(|e| GronxError::new(EXIT_READ_INPUT, format!("input is not valid UTF-8: {e}")))
}

/// Streams NDJSON/line-delimited JSON from `reader`, calling `emit` as each
/// statement is formatted (without waiting for EOF or buffering all output).
///
/// # Examples
///
/// ```
/// use std::io::Cursor;
/// use gronx::{gron_stream_reader, Config, Filter};
///
/// let cfg = Config::default();
/// let mut lines = Vec::new();
/// gron_stream_reader(Cursor::new("{\"a\":1}\n"), &cfg, &Filter::default(), |line| {
///     lines.push(line);
///     Ok(())
/// }).unwrap();
/// assert_eq!(lines, ["json = [];", "json[0] = {};", "json[0].a = 1;"]);
/// ```
///
/// # Errors
///
/// Returns `GronxError` with `EXIT_FORM_STATEMENTS` on invalid JSON, or `EXIT_READ_INPUT`
/// on I/O errors, invalid UTF-8, or lines exceeding 1 MiB.
pub fn gron_stream_reader<R: BufRead, F>(
    mut reader: R,
    cfg: &Config,
    filter: &Filter,
    mut emit: F,
) -> Result<(), GronxError>
where
    F: FnMut(String) -> Result<(), GronxError>,
{
    let mut raw = Vec::new();

    // Read and validate the first line before emitting the header.
    // This avoids emitting partial output on invalid input.
    let Some(first_line) = read_line_limited(&mut reader, &mut raw, EXIT_FORM_STATEMENTS, true)?
    else {
        // Empty input: emit empty array and return.
        let top = vec![
            Token::new("json", TokenType::Bare),
            Token::new("=", TokenType::Equals),
            Token::new("[]", TokenType::EmptyArray),
            Token::new(";", TokenType::Semi),
        ];
        let top_line = if cfg.json {
            let js = jsonify(&top).map_err(|e| {
                GronxError::new(
                    EXIT_FORM_STATEMENTS,
                    format!("failed to form statements: {e}"),
                )
            })?;
            render_statement(&js, cfg.color)
        } else {
            render_statement(&top, cfg.color)
        };
        emit(top_line)?;
        return Ok(());
    };

    // Parse and validate the first value.
    let first_value = parse_first_value(&first_line).map_err(|e| {
        GronxError::new(
            EXIT_FORM_STATEMENTS,
            format!("failed to form statements: {e}"),
        )
    })?;

    // Emit header now that we know the first line is valid.
    let top = vec![
        Token::new("json", TokenType::Bare),
        Token::new("=", TokenType::Equals),
        Token::new("[]", TokenType::EmptyArray),
        Token::new(";", TokenType::Semi),
    ];
    let top_line = if cfg.json {
        let js = jsonify(&top).map_err(|e| {
            GronxError::new(
                EXIT_FORM_STATEMENTS,
                format!("failed to form statements: {e}"),
            )
        })?;
        render_statement(&js, cfg.color)
    } else {
        render_statement(&top, cfg.color)
    };
    emit(top_line)?;

    // Emit the first value.
    let mut index = 0usize;
    check_stream_index(index)?;
    let prefix = make_stream_prefix(index);
    process_and_emit_value(&first_value, &prefix, *cfg, filter, &mut emit)?;
    index += 1;

    // Stream remaining lines.
    while let Some(line) = read_line_limited(&mut reader, &mut raw, EXIT_FORM_STATEMENTS, false)? {
        let value = parse_first_value(&line).map_err(|e| {
            GronxError::new(
                EXIT_FORM_STATEMENTS,
                format!("failed to form statements: {e}"),
            )
        })?;

        check_stream_index(index)?;
        let prefix = make_stream_prefix(index);
        process_and_emit_value(&value, &prefix, *cfg, filter, &mut emit)?;
        index += 1;
    }
    Ok(())
}

/// Processes a JSON value into statements and emits them.
///
/// Forms statements from `value`, applies filters and sorting, and emits the
/// rendered output line by line.
fn process_and_emit_value<F>(
    value: &serde_json::Value,
    prefix: &Statement,
    cfg: Config,
    filter: &Filter,
    emit: &mut F,
) -> Result<(), GronxError>
where
    F: FnMut(String) -> Result<(), GronxError>,
{
    let mut buf = String::new();
    visit(value, prefix, cfg.sort, |s| {
        // Stream mode: skip the leading array index when matching paths.
        if filter.is_empty() || filter.matches_stream(s) {
            buf.clear();
            write_rendered(s, cfg, &mut buf)?;
            emit(buf.clone())?;
        }
        Ok(())
    })
    .map_err(map_visit_error)
}

/// Returns an error if `index` is at or above `MAX_ARRAY_INDEX`.
fn check_stream_index(index: usize) -> Result<(), GronxError> {
    if index >= crate::ungron::MAX_ARRAY_INDEX {
        return Err(GronxError::new(
            EXIT_FORM_STATEMENTS,
            format!(
                "stream index {index} exceeds maximum of {}",
                crate::ungron::MAX_ARRAY_INDEX
            ),
        ));
    }
    Ok(())
}

/// The `stream` action: treats each input line as a separate JSON object,
/// prefixing each with `json[i]` (and emitting `json = [];` at the top).
///
/// # Errors
///
/// Returns `GronxError` with `EXIT_FORM_STATEMENTS` on any invalid line.
///
/// # Examples
///
/// ```
/// use gronx::{gron_stream, Config};
///
/// let cfg = Config { color: false, sort: true, json: false };
/// let out = gron_stream("{\"a\":1}\n{\"b\":2}\n", &cfg).unwrap();
/// assert_eq!(
///     out,
///     ["json = [];", "json[0] = {};", "json[0].a = 1;", "json[1] = {};", "json[1].b = 2;"]
/// );
/// ```
pub fn gron_stream(input: &str, cfg: &Config) -> Result<Vec<String>, GronxError> {
    let mut out = Vec::new();
    let filter = Filter::default();
    gron_stream_reader(io::Cursor::new(input.as_bytes()), cfg, &filter, |line| {
        out.push(line);
        Ok(())
    })?;
    Ok(out)
}

/// Streams gron assignments from `reader`, emitting raw scalar values line by
/// line (like `jq -r`) without buffering the entire output.
///
/// # Errors
///
/// Returns `GronxError` with `EXIT_READ_INPUT` on I/O errors, invalid UTF-8,
/// or lines exceeding 1 MiB. Returns `EXIT_PARSE_STATEMENTS` on empty or
/// malformed gron statements.
///
/// # Examples
///
/// ```
/// use std::io::Cursor;
/// use gronx::gron_values_reader;
///
/// let mut lines = Vec::new();
/// gron_values_reader(Cursor::new("json.a = 1;\njson.b = 2;\n"), |line| {
///     lines.push(line);
///     Ok(())
/// }).unwrap();
/// assert_eq!(lines, ["1", "2"]);
/// ```
pub fn gron_values_reader<R: BufRead, F>(mut reader: R, mut emit: F) -> Result<(), GronxError>
where
    F: FnMut(String) -> Result<(), GronxError>,
{
    let mut raw = Vec::new();
    let mut is_first = true;
    while let Some(line) = read_line_limited(&mut reader, &mut raw, EXIT_READ_INPUT, is_first)? {
        is_first = false;
        let mut s = crate::lexer::statement_from_string(&line);
        if s.is_empty() {
            return Err(GronxError::new(
                EXIT_PARSE_STATEMENTS,
                format!("failed to parse '{line}' as gron statement"),
            ));
        }
        // Reject malformed values after `=` (e.g. broken literals or unclosed strings)
        if s.iter().any(|t| t.typ == TokenType::Equals)
            && s.last().is_some_and(|t| t.typ == TokenType::Error)
        {
            return Err(GronxError::new(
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
            return Err(GronxError::new(
                EXIT_PARSE_STATEMENTS,
                format!("failed to parse '{line}' as gron statement"),
            ));
        }
        for t in &s {
            match t.typ {
                TokenType::Str => {
                    let text = serde_json::from_str::<String>(&t.text).map_err(|e| {
                        GronxError::new(
                            EXIT_PARSE_STATEMENTS,
                            format!("failed to parse string value in '{line}': {e}"),
                        )
                    })?;
                    emit(text)?;
                }
                TokenType::Number => {
                    // Validate that the number is a valid JSON number.
                    // This prevents emitting invalid numbers like "1x" verbatim.
                    serde_json::from_str::<serde_json::Number>(&t.text).map_err(|e| {
                        GronxError::new(
                            EXIT_PARSE_STATEMENTS,
                            format!("invalid number value in '{line}': {e}"),
                        )
                    })?;
                    emit(t.text.clone())?;
                }
                TokenType::True | TokenType::False | TokenType::Null => {
                    emit(t.text.clone())?;
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// Like [`gron_values_reader`], but applies a [`crate::filter::Filter`]:
/// the path query runs before the value is extracted, and the value filters
/// (`-F` / `-E`) run on the decoded value.
///
/// # Errors
///
/// Returns `GronxError` with `EXIT_PARSE_STATEMENTS` on empty/malformed lines.
///
/// # Examples
///
/// ```
/// use std::io::Cursor;
/// use gronx::{gron_values_reader_filtered, filter::Filter};
///
/// let filter = Filter::try_new(Some("user"), None, None).unwrap();
/// let mut out = Vec::new();
/// gron_values_reader_filtered(
///     Cursor::new("json.user = \"Tom\";\njson.other = 1;\n"),
///     &filter,
///     |v| { out.push(v); Ok(()) },
/// ).unwrap();
/// assert_eq!(out, ["Tom"]);
/// ```
pub fn gron_values_reader_filtered<R: BufRead, F>(
    mut reader: R,
    filter: &crate::filter::Filter,
    mut emit: F,
) -> Result<(), GronxError>
where
    F: FnMut(String) -> Result<(), GronxError>,
{
    let mut raw = Vec::new();
    let mut is_first = true;
    while let Some(line) = read_line_limited(&mut reader, &mut raw, EXIT_READ_INPUT, is_first)? {
        is_first = false;
        let mut s = crate::lexer::statement_from_string(&line);
        if s.is_empty() {
            return Err(GronxError::new(
                EXIT_PARSE_STATEMENTS,
                format!("failed to parse '{line}' as gron statement"),
            ));
        }
        // Every line must be an assignment `path = value`; a bare word or a
        // line without `=` is not a value statement.
        if !s.iter().any(|t| t.typ == TokenType::Equals) {
            return Err(GronxError::new(
                EXIT_PARSE_STATEMENTS,
                format!("failed to parse '{line}' as gron statement"),
            ));
        }
        // Reject malformed values after `=` (e.g. broken literals or unclosed strings)
        if s.last().is_some_and(|t| t.typ == TokenType::Error) {
            return Err(GronxError::new(
                EXIT_PARSE_STATEMENTS,
                format!("failed to parse '{line}' as gron statement"),
            ));
        }
        // Path filter applies before the value is extracted.
        if !filter.path_matches(&s) {
            continue;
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
            return Err(GronxError::new(
                EXIT_PARSE_STATEMENTS,
                format!("failed to parse '{line}' as gron statement"),
            ));
        }
        let Some(value) = crate::filter::decoded_value(&s) else {
            return Err(GronxError::new(
                EXIT_PARSE_STATEMENTS,
                format!("failed to parse '{line}' as gron statement"),
            ));
        };
        // Value filters (-F / -E) apply to the decoded value.
        if !filter.value_matches(value.as_ref()) {
            continue;
        }
        for t in &s {
            match t.typ {
                TokenType::Str => {
                    let text = serde_json::from_str::<String>(&t.text).map_err(|e| {
                        GronxError::new(
                            EXIT_PARSE_STATEMENTS,
                            format!("failed to parse string value in '{line}': {e}"),
                        )
                    })?;
                    emit(text)?;
                }
                TokenType::Number => {
                    serde_json::from_str::<serde_json::Number>(&t.text).map_err(|e| {
                        GronxError::new(
                            EXIT_PARSE_STATEMENTS,
                            format!("invalid number value in '{line}': {e}"),
                        )
                    })?;
                    emit(t.text.clone())?;
                }
                TokenType::True | TokenType::False | TokenType::Null => {
                    emit(t.text.clone())?;
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// The `values` action: prints just the scalar values from gron statements
/// (no quotes, like `jq -r`).
///
/// # Errors
///
/// Returns `GronxError` with `EXIT_PARSE_STATEMENTS` on empty/malformed lines.
///
/// # Examples
///
/// ```
/// use gronx::gron_values;
///
/// let out = gron_values("json = {};\njson.name = \"Tom\";\njson.likes[0] = \"code\";\n").unwrap();
/// assert_eq!(out, ["Tom", "code"]);
/// ```
pub fn gron_values(input: &str) -> Result<Vec<String>, GronxError> {
    let mut out = Vec::new();
    gron_values_reader(io::Cursor::new(input.as_bytes()), |v| {
        out.push(v);
        Ok(())
    })?;
    Ok(out)
}

/// Reconstructs pretty-printed JSON incrementally from statements read via
/// `reader` without buffering the whole input text in memory.
///
/// # Errors
///
/// Returns `GronxError` with `EXIT_READ_INPUT` on I/O errors, invalid UTF-8,
/// or lines exceeding 1 MiB. Returns `EXIT_PARSE_STATEMENTS` on malformed gron
/// statements or invalid JSON spec lines.
///
/// # Examples
///
/// ```
/// use std::io::Cursor;
/// use gronx::ungron_reader;
///
/// // gron input -> JSON output
/// let result = ungron_reader(Cursor::new("json.a = 1;\njson.b = [];\n"), false, false).unwrap();
/// assert_eq!(result, "{\n  \"a\": 1,\n  \"b\": []\n}");
/// ```
pub fn ungron_reader<R: BufRead>(
    mut reader: R,
    color: bool,
    json_spec: bool,
) -> Result<String, GronxError> {
    let mut builder = crate::ungron::UngronBuilder::new();
    let mut raw = Vec::new();
    let mut is_first = true;
    while let Some(line) = read_line_limited(&mut reader, &mut raw, EXIT_READ_INPUT, is_first)? {
        is_first = false;
        let s = if json_spec {
            crate::ungron::statement_from_json_spec(&line).map_err(|e| {
                GronxError::new(
                    EXIT_PARSE_STATEMENTS,
                    format!("failed to parse statements: {e}"),
                )
            })?
        } else {
            crate::lexer::statement_from_string(&line)
        };
        builder.push(&s).map_err(|e| {
            GronxError::new(
                EXIT_PARSE_STATEMENTS,
                format!("failed to parse statements: {e}"),
            )
        })?;
    }

    let merged = builder.finish().map_err(|e| {
        GronxError::new(
            EXIT_PARSE_STATEMENTS,
            format!("failed to parse statements: {e}"),
        )
    })?;

    Ok(crate::ungron::pretty_value(&merged, color))
}

/// The `ungron` action: reconstructs JSON from gron statements.
///
/// # Errors
///
/// Returns `GronxError` with `EXIT_PARSE_STATEMENTS` on unparseable lines.
///
/// # Examples
///
/// ```
/// use gronx::ungron;
///
/// let out = ungron("json.a = 1;\njson.b = [];\njson.b[0] = \"x\";\n", false, false).unwrap();
/// assert_eq!(out, ["{\n  \"a\": 1,\n  \"b\": [\n    \"x\"\n  ]\n}"]);
/// ```
pub fn ungron(input: &str, color: bool, json_spec: bool) -> Result<Vec<String>, GronxError> {
    let text = ungron_reader(io::Cursor::new(input.as_bytes()), color, json_spec)?;
    Ok(vec![text])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gron_str(input: &str, cfg: Config) -> Vec<String> {
        gron(input, &cfg).unwrap()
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
                Config {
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
                Config {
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
                Config {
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
                Config {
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
                Config {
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
                Config {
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
        assert_eq!(out, [] as [String; 0]);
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
            Config {
                color: false,
                sort: false,
                json: false,
            },
        );
        assert_eq!(lines, ["json = {};", "json.zeta = 1;", "json.alpha = 2;"]);
    }

    // --- Added tests for coverage gaps ---

    #[test]
    fn gron_json_mode_emits_json_stream() {
        let out = gron(
            r#"{"a":1}"#,
            &Config {
                color: false,
                sort: true,
                json: true,
            },
        )
        .unwrap();
        assert_eq!(out, ["[[],{}]", "[[\"a\"],1]"]);
    }

    #[test]
    fn gron_json_mode_with_color_works() {
        let out = gron(
            r#"{"a":1}"#,
            &Config {
                color: true,
                sort: true,
                json: true,
            },
        )
        .unwrap();
        // Should contain ANSI escape codes
        let joined = out.join("\n");
        assert!(joined.contains('\u{1b}'));
    }

    #[test]
    fn gron_stream_json_mode_emits_json_stream() {
        let out = gron_stream(
            "{\"a\":1}\n{\"b\":2}\n",
            &Config {
                color: false,
                sort: true,
                json: true,
            },
        )
        .unwrap();
        assert_eq!(
            out,
            [
                "[[],[]]",
                "[[0],{}]",
                "[[0,\"a\"],1]",
                "[[1],{}]",
                "[[1,\"b\"],2]",
            ]
        );
    }

    #[test]
    fn gron_stream_line_too_long_fails() {
        let long_line = "{\"x\":".to_string() + &"a".repeat(1024 * 1024) + "}";
        let result = gron_stream(
            &long_line,
            &Config {
                color: false,
                sort: true,
                json: false,
            },
        );
        assert!(result.is_err());
        assert!(result.unwrap_err().message.contains("1 MiB limit"));
    }

    #[test]
    fn gron_values_empty_line_between_statements_fails() {
        // Empty line in middle should fail
        assert!(gron_values("json.a = 1;\n\njson.b = 2;\n").is_err());
    }

    #[test]
    fn gron_values_bare_json_only_fails() {
        // "json" alone after stripping leaves empty statement
        assert!(gron_values("json\n").is_err());
    }

    #[test]
    fn gron_values_json_with_only_punctuation_returns_empty() {
        // "json;" keeps a Semi token after stripping `json`, so it does not
        // fail; it simply yields no scalar values.
        let out = gron_values("json;\n").unwrap();
        assert_eq!(out, [] as [String; 0]);
    }

    #[test]
    fn ungron_json_spec_mode_parses_correctly() {
        let input = "[[],{}]\n[[\"a\"],1]\n";
        let out = ungron(input, false, true).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&out[0]).unwrap();
        assert_eq!(parsed["a"], 1);
    }

    #[test]
    fn ungron_json_spec_with_color() {
        let input = "[[],{}]\n[[\"a\"],1]\n";
        let out = ungron(input, true, true).unwrap();
        assert!(out[0].contains('\u{1b}'));
    }

    #[test]
    fn ungron_empty_input_fails() {
        let result = ungron("", false, false);
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .message
            .contains("no statements were parsed"));
    }

    #[test]
    fn ungron_line_too_long_fails() {
        let long_line = "json.x = ".to_string() + &"a".repeat(1024 * 1024) + ";";
        let result = ungron(&long_line, false, false);
        assert!(result.is_err());
        assert!(result.unwrap_err().message.contains("1 MiB limit"));
    }

    #[test]
    fn gron_values_handles_minus_zero() {
        let out = gron_values("json.x = -0;\n").unwrap();
        assert_eq!(out, ["-0"]);
    }

    #[test]
    fn gron_values_handles_scientific_notation() {
        let out = gron_values("json.x = 1e5;\njson.y = -2.5e-3;\n").unwrap();
        assert_eq!(out, ["1e5", "-2.5e-3"]);
    }

    #[test]
    fn gron_values_handles_huge_numbers() {
        let out = gron_values("json.x = 123456789012345678901234567890;\n").unwrap();
        assert_eq!(out, ["123456789012345678901234567890"]);
    }

    #[test]
    fn gron_stream_handles_top_level_scalar() {
        let out = gron_stream(
            "42\n\"hello\"\n",
            &Config {
                color: false,
                sort: true,
                json: false,
            },
        )
        .unwrap();
        assert_eq!(out, ["json = [];", "json[0] = 42;", "json[1] = \"hello\";"]);
    }

    #[test]
    fn gron_stream_handles_null_top_level() {
        let out = gron_stream(
            "null\n[]\n{}\n",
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
                "json[0] = null;",
                "json[1] = [];",
                "json[2] = {};"
            ]
        );
    }

    #[test]
    fn cmp_statements_is_strictly_antisymmetric_and_compares_numeric_keys_without_overflow() {
        let short = crate::lexer::statement_from_string("json.a = 1;");
        let long = crate::lexer::statement_from_string("json.a.b = 2;");
        let short_key = crate::lexer::statement_from_string("json.a = {};");

        assert_eq!(cmp_statements(&short_key, &long), Ordering::Less);
        assert_eq!(cmp_statements(&long, &short_key), Ordering::Greater);
        assert_eq!(cmp_statements(&short, &short), Ordering::Equal);

        // Numeric keys beyond i64::MAX compare naturally without overflow
        let huge = vec![
            Token::new("json", TokenType::Bare),
            Token::new("[", TokenType::LBrace),
            Token::new("99999999999999999999", TokenType::NumericKey),
            Token::new("]", TokenType::RBrace),
        ];
        let small = vec![
            Token::new("json", TokenType::Bare),
            Token::new("[", TokenType::LBrace),
            Token::new("2", TokenType::NumericKey),
            Token::new("]", TokenType::RBrace),
        ];
        assert_eq!(cmp_statements(&small, &huge), Ordering::Less);
        assert_eq!(cmp_statements(&huge, &small), Ordering::Greater);

        // Two identical prefixes of different length (synthetic statements)
        let prefix = vec![Token::new("json", TokenType::Bare)];
        let longer = vec![
            Token::new("json", TokenType::Bare),
            Token::new(".", TokenType::Dot),
            Token::new("a", TokenType::Bare),
        ];
        assert_eq!(cmp_statements(&prefix, &longer), Ordering::Less);
        assert_eq!(cmp_statements(&longer, &prefix), Ordering::Greater);

        let mut list = vec![long.clone(), short_key.clone()];
        sort_statements(&mut list);
        assert_eq!(list, vec![short_key, long]);
    }

    #[test]
    fn gron_each_line_matches_gron_output() {
        let input = r#"{"b":[1,2],"a":{"x":true,"y":null}}"#;
        let cfg = Config::default();
        let mut lines = Vec::new();
        gron_each_line(input, &cfg, &Filter::default(), |line| {
            lines.push(line.to_string());
            Ok(())
        })
        .unwrap();
        assert_eq!(lines, gron(input, &cfg).unwrap());
    }

    #[test]
    fn gron_each_line_propagates_emitter_error_and_rejects_invalid_json() {
        let cfg = Config::default();
        let mut seen = 0usize;
        let err = gron_each_line(r#"{"a":1,"b":2}"#, &cfg, &Filter::default(), |_| {
            seen += 1;
            Err(GronxError::new(EXIT_FORM_STATEMENTS, "stop"))
        })
        .unwrap_err();
        assert_eq!(err.message, "stop");
        assert_eq!(seen, 1, "visitor should stop on the first emitter error");

        let err = gron_each_line("not json", &cfg, &Filter::default(), |_| Ok(())).unwrap_err();
        assert_eq!(err.code, EXIT_FORM_STATEMENTS);
    }
}
