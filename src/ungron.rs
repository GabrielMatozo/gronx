//! Ungron: turns gron statements back into JSON.
//!
//! Same logic as the original `ungron.go`: each line is turned into a
//! structure (`ungron_tokens`), and all are merged recursively
//! (`recursive_merge`), padding arrays with `null` when there are gaps.

use serde_json::{Map, Value};

use crate::flatten::Statement;
use crate::token::{number_to_string, quote_string, Token, TokenType};

/// Ungron error. Recoverable errors (blank lines, `--` from grep) cause the
/// line to be ignored; fatal errors stop execution.
#[derive(Debug)]
pub enum UngronError {
    Recoverable(&'static str),
    Fatal(String),
}

impl std::fmt::Display for UngronError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UngronError::Recoverable(m) => write!(f, "{m}"),
            UngronError::Fatal(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for UngronError {}

fn fatal(msg: impl Into<String>) -> UngronError {
    UngronError::Fatal(msg.into())
}

/// Converts the tokens of one statement into a JSON structure.
///
/// Corresponds to the original's `ungronTokens`: a path like
/// `json.a[0]` becomes `{"a": [value]}`, with arrays padded up to the
/// maximum index.
pub fn ungron_tokens(ts: &[Token]) -> Result<Value, UngronError> {
    if ts.is_empty() {
        return Err(UngronError::Recoverable("empty input"));
    }
    if ts[0].typ == TokenType::Ignored {
        return Err(UngronError::Recoverable("ignored token"));
    }
    if let Some(last) = ts.last() {
        if last.typ == TokenType::Error {
            return Err(fatal("invalid statement"));
        }
    }
    if ts.len() > 1 && !ts[ts.len() - 2].is_value() {
        return Err(fatal("statement has no value"));
    }

    let t = &ts[0];
    match t.typ {
        // leading punctuation (like `.`): skip the token and continue
        _ if t.is_punct() => ungron_tokens(&ts[1..]),
        _ if t.is_value() => {
            let v: Value = serde_json::from_str(&t.text).map_err(|e| {
                fatal(format!("invalid value `{}` ({e})", t.text))
            })?;
            Ok(v)
        }
        TokenType::Bare => {
            let inner = ungron_tokens(&ts[1..])?;
            let mut map = Map::new();
            map.insert(t.text.clone(), inner);
            Ok(Value::Object(map))
        }
        TokenType::QuotedKey => {
            let key: String = serde_json::from_str(&t.text)
                .map_err(|e| fatal(format!("invalid quoted key `{}` ({e})", t.text)))?;
            let inner = ungron_tokens(&ts[1..])?;
            let mut map = Map::new();
            map.insert(key, inner);
            Ok(Value::Object(map))
        }
        TokenType::NumericKey => {
            let key: usize = t
                .text
                .parse()
                .map_err(|_| fatal(format!("invalid integer key `{}`", t.text)))?;
            let inner = ungron_tokens(&ts[1..])?;
            let mut out = vec![Value::Null; key + 1];
            out[key] = inner;
            Ok(Value::Array(out))
        }
        other => Err(fatal(format!("unexpected token `{other:?}`"))),
    }
}

/// Merges two JSON structures recursively (same as original's
/// `recursiveMerge`).
///
/// Objects merge key by key; arrays grow to the larger length and fill
/// gaps with `null`; scalar values: the second one wins.
pub fn recursive_merge(a: Value, b: Value) -> Result<Value, UngronError> {
    match &a {
        Value::Object(a_map) => {
            let b_map = b
                .as_object()
                .ok_or_else(|| fatal("cannot merge object with non-object"))?;
            let mut a_map = a_map.clone();
            for (k, vb) in b_map {
                match a_map.get(k) {
                    None => {
                        a_map.insert(k.clone(), vb.clone());
                    }
                    Some(va) => {
                        let merged = recursive_merge(va.clone(), vb.clone())?;
                        a_map.insert(k.clone(), merged);
                    }
                }
            }
            Ok(Value::Object(a_map))
        }
        Value::Array(a_arr) => {
            let b_arr = b
                .as_array()
                .ok_or_else(|| fatal("cannot merge array with non-array"))?;
            let mut out = a_arr.clone();
            let out_len = out.len().max(b_arr.len());
            out.resize(out_len, Value::Null);
            for (k, vb) in b_arr.iter().enumerate() {
                let cur = &out[k];
                if *cur == Value::Null {
                    out[k] = vb.clone();
                } else if *vb != Value::Null {
                    out[k] = recursive_merge(cur.clone(), vb.clone())?;
                }
            }
            Ok(Value::Array(out))
        }
        _ => Ok(b),
    }
}

/// Turns the list of statements into a single JSON structure.
///
/// If the final structure is an object with exactly the key `json`, that
/// value becomes the root (same behavior as the original).
pub fn to_interface(ss: &[Statement]) -> Result<Value, UngronError> {
    let mut parsed: Vec<Value> = Vec::new();
    for s in ss {
        match ungron_tokens(s) {
            Ok(v) => parsed.push(v),
            Err(UngronError::Recoverable(_)) => continue,
            Err(e) => return Err(e),
        }
    }
    if parsed.is_empty() {
        return Err(fatal("no statements were parsed"));
    }

    let mut merged = parsed.remove(0);
    for p in parsed {
        merged = recursive_merge(merged, p)?;
    }

    if let Value::Object(map) = &merged {
        if map.len() == 1 && map.contains_key("json") {
            if let Some(root) = map.get("json") {
                merged = root.clone();
            }
        }
    }
    Ok(merged)
}

/// Builds a statement from the JSON representation `[path, value]`
/// (used by `--json --ungron`). Same as the original's
/// `statementFromJSONSpec`.
pub fn statement_from_json_spec(line: &str) -> Result<Statement, String> {
    let v: Value = serde_json::from_str(line)
        .map_err(|e| format!("invalid JSON representation: {e}"))?;
    let arr = v
        .as_array()
        .ok_or_else(|| "invalid JSON layout: expected [path, value]".to_string())?;
    if arr.len() != 2 {
        return Err("invalid JSON layout: expected array with 2 elements".to_string());
    }
    let path = arr[0]
        .as_array()
        .ok_or_else(|| "invalid JSON layout: path must be an array".to_string())?;
    let val = &arr[1];

    let mut s: Statement = Vec::with_capacity(3 * path.len() + 4);
    s.push(Token::new("json", TokenType::Bare));
    for e in path {
        s.push(Token::new("[", TokenType::LBrace));
        match e {
            Value::String(k) => s.push(Token::new(quote_string(k), TokenType::QuotedKey)),
            Value::Number(n) => {
                let key = n
                    .as_u64()
                    .map(|u| u.to_string())
                    .or_else(|| n.as_i64().map(|i| i.to_string()))
                    .ok_or_else(|| {
                        format!("invalid JSON layout: path numeric key not an integer `{n}`")
                    })?;
                s.push(Token::new(key, TokenType::NumericKey));
            }
            _ => return Err("invalid JSON layout: path elements must be string or number".to_string()),
        }
        s.push(Token::new("]", TokenType::RBrace));
    }
    s.push(Token::new("=", TokenType::Equals));

    let vt = match val {
        Value::Bool(true) => Token::new("true", TokenType::True),
        Value::Bool(false) => Token::new("false", TokenType::False),
        Value::Number(n) => Token::new(number_to_string(n), TokenType::Number),
        Value::String(k) => Token::new(quote_string(k), TokenType::Str),
        Value::Array(a) if a.is_empty() => Token::new("[]", TokenType::EmptyArray),
        Value::Object(m) if m.is_empty() => Token::new("{}", TokenType::EmptyObject),
        Value::Null => Token::new("null", TokenType::Null),
        _ => {
            return Err(
                "invalid JSON layout: value must be a scalar or empty container".to_string()
            )
        }
    };
    s.push(vt);
    s.push(Token::new(";", TokenType::Semi));
    Ok(s)
}

/// ANSI color codes for JSON pretty output (approximation of the original's
/// `jsoncolor` formatter).
const COLOR_BRACE: &str = "\u{1b}[35m";
const COLOR_KEY: &str = "\u{1b}[1;34m";
const COLOR_STR: &str = "\u{1b}[33m";
const COLOR_NUM: &str = "\u{1b}[31m";
const COLOR_BOOL: &str = "\u{1b}[36m";
const RESET: &str = "\u{1b}[0m";

/// Renders a JSON value as pretty JSON (2-space indent), like the original's
/// encoder with `SetIndent("", "  ")`.
///
/// # Examples
///
/// ```
/// use grust::ungron::pretty_value;
/// use serde_json::json;
///
/// let v = json!({"a": 1});
/// assert_eq!(pretty_value(&v, false), "{\n  \"a\": 1\n}");
/// ```
pub fn pretty_value(v: &Value, color: bool) -> String {
    let mut out = String::new();
    write_pretty(&mut out, v, 0, color);
    out
}

fn paint(out: &mut String, text: &str, code: &str) {
    out.push_str(code);
    out.push_str(text);
    out.push_str(RESET);
}

fn brace(out: &mut String, c: char, color: bool) {
    if color {
        out.push_str(COLOR_BRACE);
        out.push(c);
        out.push_str(RESET);
    } else {
        out.push(c);
    }
}

fn write_pretty(out: &mut String, v: &Value, level: usize, color: bool) {
    let indent = |lvl: usize| "  ".repeat(lvl);
    match v {
        Value::Object(map) => {
            if map.is_empty() {
                brace(out, '{', color);
                brace(out, '}', color);
                return;
            }
            brace(out, '{', color);
            let n = map.len();
            for (i, (k, val)) in map.iter().enumerate() {
                out.push('\n');
                out.push_str(&indent(level + 1));
                if color {
                    paint(out, &quote_string(k), COLOR_KEY);
                } else {
                    out.push_str(&quote_string(k));
                }
                out.push_str(": ");
                write_pretty(out, val, level + 1, color);
                if i + 1 < n {
                    out.push(',');
                }
            }
            out.push('\n');
            out.push_str(&indent(level));
            brace(out, '}', color);
        }
        Value::Array(arr) => {
            if arr.is_empty() {
                brace(out, '[', color);
                brace(out, ']', color);
                return;
            }
            brace(out, '[', color);
            let n = arr.len();
            for (i, val) in arr.iter().enumerate() {
                out.push('\n');
                out.push_str(&indent(level + 1));
                write_pretty(out, val, level + 1, color);
                if i + 1 < n {
                    out.push(',');
                }
            }
            out.push('\n');
            out.push_str(&indent(level));
            brace(out, ']', color);
        }
        Value::String(s) => {
            let text = quote_string(s);
            if color {
                paint(out, &text, COLOR_STR);
            } else {
                out.push_str(&text);
            }
        }
        Value::Number(n) => {
            let text = number_to_string(n);
            if color {
                paint(out, &text, COLOR_NUM);
            } else {
                out.push_str(&text);
            }
        }
        Value::Bool(b) => {
            let text = if *b { "true" } else { "false" };
            if color {
                paint(out, text, COLOR_BOOL);
            } else {
                out.push_str(text);
            }
        }
        Value::Null => {
            if color {
                paint(out, "null", COLOR_BOOL);
            } else {
                out.push_str("null");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::statement_from_string;

    fn ungron_str(input: &str) -> String {
        let ss: Vec<Statement> = input
            .lines()
            .map(statement_from_string)
            .collect();
        let v = to_interface(&ss).unwrap();
        pretty_value(&v, false)
    }

    #[test]
    fn ungron_reconstructs_object() {
        let out = ungron_str(
            "json = {};\njson.contact = {};\njson.contact.email = \"mail@tomnomnom.com\";\njson.name = \"Tom\";\n",
        );
        assert_eq!(
            out,
            "{\n  \"contact\": {\n    \"email\": \"mail@tomnomnom.com\"\n  },\n  \"name\": \"Tom\"\n}"
        );
    }

    #[test]
    fn ungron_pads_arrays_with_null() {
        let out = ungron_str("json = [];\njson[0] = \"code\";\njson[2] = \"meat\";\n");
        assert_eq!(out, "[\n  \"code\",\n  null,\n  \"meat\"\n]");
    }

    #[test]
    fn ungron_reconstructs_nested_structures() {
        let out = ungron_str("json.arr = [];\njson.arr[0] = [];\njson.arr[0][0] = 1;\n");
        assert_eq!(out, "{\n  \"arr\": [\n    [\n      1\n    ]\n  ]\n}");
    }

    #[test]
    fn ungron_handles_all_scalar_types() {
        let out = ungron_str(
            "json.i = 42;\njson.f = 1.5;\njson.t = true;\njson.f2 = false;\njson.n = null;\n",
        );
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["i"], 42);
        assert_eq!(v["f"], 1.5);
        assert_eq!(v["t"], true);
        assert_eq!(v["f2"], false);
        assert_eq!(v["n"], Value::Null);
    }

    #[test]
    fn ungron_round_trip_flatten() {
        let src =
            r#"{"name":"Tom","likes":["code","cheese"],"meta":{"a":1e5,"b":null},"user-agent":"x"}"#;
        let v: Value = serde_json::from_str(src).unwrap();
        let prefix = vec![Token::new("json", TokenType::Bare)];
        let mut ss = Vec::new();
        crate::flatten::fill(&mut ss, &prefix, &v);
        ss.sort_by(|a, b| {
            if crate::flatten::less(a, b) {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            }
        });
        let lines: String = ss
            .iter()
            .map(crate::flatten::statement_to_string)
            .collect::<Vec<_>>()
            .join("\n");
        // back to original
        let ss2: Vec<Statement> = lines.lines().map(statement_from_string).collect();
        let back = to_interface(&ss2).unwrap();
        assert_eq!(back, v);
    }

    #[test]
    fn ungron_round_trip_quoted_keys_and_empty_containers() {
        let v: Value = serde_json::from_str(
            r#"{"a b":1,"":2,"User-Agent":"u","o":{},"e":[],"🎉":"p"}"#,
        )
        .unwrap();
        let prefix = vec![Token::new("json", TokenType::Bare)];
        let mut ss = Vec::new();
        crate::flatten::fill(&mut ss, &prefix, &v);
        let lines: String = ss
            .iter()
            .map(crate::flatten::statement_to_string)
            .collect::<Vec<_>>()
            .join("\n");
        let ss2: Vec<Statement> = lines.lines().map(statement_from_string).collect();
        let back = to_interface(&ss2).unwrap();
        assert_eq!(back, v);
    }

    #[test]
    fn ungron_skips_blank_and_dash_lines() {
        let out = ungron_str("json.a = 1;\n\n--\njson.b = 2;\n");
        assert_eq!(out, "{\n  \"a\": 1,\n  \"b\": 2\n}");
    }

    #[test]
    fn ungron_duplicate_keys_last_wins() {
        let out = ungron_str("json.a = 1;\njson.a = 2;\n");
        assert_eq!(out, "{\n  \"a\": 2\n}");
    }

    #[test]
    fn ungron_invalid_statement_is_fatal() {
        // "json.. = 1;" produces an Error token at the end of the statement
        let ss = [statement_from_string("json.. = 1;")];
        assert!(to_interface(&ss).is_err());
    }

    #[test]
    fn ungron_empty_input_is_fatal() {
        let ss: Vec<Statement> = vec![];
        match to_interface(&ss) {
            Err(UngronError::Fatal(_)) => {}
            other => panic!("expected fatal error, got {other:?}"),
        }
    }

    #[test]
    fn pretty_value_prints_empty_containers_in_document_order() {
        // preserve_order: iteration follows document order
        let v: Value = serde_json::from_str(r#"{"o":{},"a":[]}"#).unwrap();
        assert_eq!(
            pretty_value(&v, false),
            "{\n  \"o\": {},\n  \"a\": []\n}"
        );
    }

    #[test]
    fn pretty_value_keeps_big_numbers_and_raw_lexemes() {
        let v: Value = serde_json::from_str(r#"{"n":123456789012345678901234567890,"e":1e5}"#)
            .unwrap();
        // preserve_order: document order (n first)
        assert_eq!(
            pretty_value(&v, false),
            "{\n  \"n\": 123456789012345678901234567890,\n  \"e\": 1e5\n}"
        );
    }

    #[test]
    fn spec_round_trip_with_jsonify() {
        // gron --json --> ungron --json should recover the original value
        let v: Value = serde_json::from_str(r#"{"likes":["code","cheese"],"x":{"y":2}}"#).unwrap();
        let prefix = vec![Token::new("json", TokenType::Bare)];
        let mut ss = Vec::new();
        crate::flatten::fill(&mut ss, &prefix, &v);
        ss.sort_by(|a, b| {
            if crate::flatten::less(a, b) {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            }
        });
        let spec_lines: Vec<String> = ss
            .iter()
            .map(|s| {
                let js = crate::flatten::jsonify(s).unwrap();
                crate::flatten::statement_to_string(&js)
            })
            .collect();

        let mut parsed: Vec<Statement> = Vec::new();
        for line in &spec_lines {
            let s = statement_from_json_spec(line).expect("spec valid");
            parsed.push(s);
        }
        let back = to_interface(&parsed).unwrap();
        assert_eq!(back, v);
    }

    #[test]
    fn spec_rejects_bad_layout() {
        assert!(statement_from_json_spec("[[],{}]").is_ok());
        assert!(statement_from_json_spec("[]").is_err());
        assert!(statement_from_json_spec("[1,2,3]").is_err());
        assert!(statement_from_json_spec("nope").is_err());
        assert!(statement_from_json_spec("[[\"a\"],{\"x\":1}]").is_err());
    }
}