//! Ungron: turns gron statements back into JSON.
//!
//! Same logic as the original `ungron.go`: each line is turned into a
//! structure (`ungron_tokens`), and all are merged recursively
//! (`recursive_merge`), padding arrays with `null` when there are gaps.

use serde_json::{Map, Value};

use crate::flatten::Statement;
use crate::token::{number_to_string, quote_string, Token, TokenType};

/// Maximum nesting depth accepted by `ungron_tokens` / `recursive_merge`.
///
/// The recursive implementation would overflow the default 8 MiB thread stack
/// at a few hundred to a couple of thousand frames depending on optimization.
/// Rather than crashing, we fail with a clean error once this depth is
/// exceeded. 512 stays safely below the debug-build overflow point (~700)
/// while covering real-world JSON nesting.
pub const MAX_UNGRON_DEPTH: usize = 512;

/// Maximum numeric array index accepted when ungronning.
///
/// `json[N]` with a huge `N` would attempt to allocate a `Vec` of `N + 1`
/// elements (e.g. `json[100000000]` wants ~1.6 GB). This caps a single index.
/// It does not bound total memory by itself: repeated nested indices multiply
/// (each level resizes its parent), so [`MAX_UNGRON_CELLS`] caps the product.
pub const MAX_ARRAY_INDEX: usize = 1_000_000;

/// Maximum total container slots/nodes the ungron builder may allocate.
///
/// A single index is capped by [`MAX_ARRAY_INDEX`], but nesting multiplies:
/// `json[999999][999999]...` resizes an array at every level. This caps the
/// total allocated slots across the document so hostile nesting fails with a
/// clean error instead of exhausting memory / aborting the allocator.
pub const MAX_UNGRON_CELLS: usize = 5_000_000;

/// Tracks total container slots allocated while building one document, so
/// nesting cannot multiply a single index cap into unbounded memory.
#[derive(Debug, Default)]
struct Budget {
    cells: usize,
}

impl Budget {
    fn charge(&mut self, cells: usize) -> Result<(), UngronError> {
        self.cells = self.cells.saturating_add(cells);
        if self.cells > MAX_UNGRON_CELLS {
            return Err(fatal(format!(
                "ungron output exceeds the maximum of {MAX_UNGRON_CELLS} allocated cells"
            )));
        }
        Ok(())
    }
}

/// Ungron error. Recoverable errors (blank lines, `--` from grep) cause the
/// line to be ignored; fatal errors stop execution.
#[derive(Debug, Clone, PartialEq, Eq)]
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

enum PathKey {
    Object(String),
    Array(usize),
}

/// Validates and parses one statement into its path segments and leaf value
/// without allocating intermediate container `Vec`s.
fn parse_statement(ts: &[Token]) -> Result<(Vec<PathKey>, Value), UngronError> {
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
    // The trailing `;` is optional, so a statement may end on its value.
    // When it is present, the token before it must be the value.
    if ts.last().is_some_and(|t| t.typ == TokenType::Semi)
        && (ts.len() < 2 || !ts[ts.len() - 2].is_value())
    {
        return Err(fatal("statement has no value"));
    }

    // Parse the path iteratively (not recursively) so malicious paths with
    // hundreds of thousands of nested indices fail at MAX_UNGRON_DEPTH with
    // O(1) stack space.
    let mut ts = ts;
    // Skip leading punctuation (`.`, `[`, `]`) between path keys.
    while !ts.is_empty() && ts[0].is_punct() {
        ts = &ts[1..];
    }
    if ts.is_empty() {
        return Err(fatal("invalid statement"));
    }

    let mut keys: Vec<PathKey> = Vec::new();
    loop {
        if ts.is_empty() {
            // We consumed the whole path without finding a value; this is not
            // a valid assignment (e.g. just "not" or "json.a" with no `= value`).
            return Err(fatal("statement has no value"));
        }
        let t = &ts[0];
        match t.typ {
            TokenType::Bare => {
                if keys.len() >= MAX_UNGRON_DEPTH {
                    return Err(fatal(format!(
                        "maximum ungron depth of {MAX_UNGRON_DEPTH} exceeded"
                    )));
                }
                keys.push(PathKey::Object(t.text.clone()));
                ts = &ts[1..];
            }
            TokenType::QuotedKey => {
                if keys.len() >= MAX_UNGRON_DEPTH {
                    return Err(fatal(format!(
                        "maximum ungron depth of {MAX_UNGRON_DEPTH} exceeded"
                    )));
                }
                let key: String = serde_json::from_str(&t.text)
                    .map_err(|e| fatal(format!("invalid quoted key `{}` ({e})", t.text)))?;
                keys.push(PathKey::Object(key));
                ts = &ts[1..];
            }
            TokenType::NumericKey => {
                if keys.len() >= MAX_UNGRON_DEPTH {
                    return Err(fatal(format!(
                        "maximum ungron depth of {MAX_UNGRON_DEPTH} exceeded"
                    )));
                }
                let key: usize = t
                    .text
                    .parse()
                    .map_err(|_| fatal(format!("invalid integer key `{}`", t.text)))?;
                if key >= MAX_ARRAY_INDEX {
                    return Err(fatal(format!(
                        "array index {key} is too large (maximum is {MAX_ARRAY_INDEX})"
                    )));
                }
                keys.push(PathKey::Array(key));
                ts = &ts[1..];
            }
            // path punctuation: just skip it
            _ if t.is_punct() => {
                ts = &ts[1..];
            }
            _ if t.is_value() => {
                let v: Value = serde_json::from_str(&t.text)
                    .map_err(|e| fatal(format!("invalid value `{}` ({e})", t.text)))?;
                // Only path punctuation (the optional `;`) may follow a value.
                if ts[1..].iter().any(|t| !t.is_punct()) {
                    return Err(fatal("trailing tokens after value"));
                }
                return Ok((keys, v));
            }
            other => return Err(fatal(format!("unexpected token `{other:?}`"))),
        }
    }
}

fn fold_path(
    keys: impl DoubleEndedIterator<Item = PathKey>,
    mut value: Value,
    budget: &mut Budget,
) -> Result<Value, UngronError> {
    // The leaf value may itself be a container (e.g. `--json --ungron` specs):
    // charge its slots too, not just the path wrappers.
    budget.charge(value_cells(&value))?;
    for k in keys.rev() {
        value = match k {
            PathKey::Object(key) => {
                budget.charge(1)?;
                let mut map = Map::new();
                map.insert(key, value);
                Value::Object(map)
            }
            PathKey::Array(index) => {
                budget.charge(index + 1)?;
                let mut out = vec![Value::Null; index + 1];
                out[index] = value;
                Value::Array(out)
            }
        };
    }
    Ok(value)
}

/// Converts the tokens of one statement into a JSON structure.
///
/// Corresponds to the original's `ungronTokens`: a path like
/// `json.a[0]` becomes `{"a": [value]}`, with arrays padded up to the
/// maximum index.
///
/// # Errors
///
/// Returns a fatal `UngronError` if the path exceeds [`MAX_UNGRON_DEPTH`],
/// if a numeric array index overflows or exceeds [`MAX_ARRAY_INDEX`], or if
/// any token is malformed.
pub fn ungron_tokens(ts: &[Token]) -> Result<Value, UngronError> {
    let (keys, value) = parse_statement(ts)?;
    let mut budget = Budget::default();
    fold_path(keys.into_iter(), value, &mut budget)
}

/// Counts container slots in a JSON value so merge can charge the budget.
/// Capped at `MAX_UNGRON_CELLS + 1` to avoid walking absurd trees.
fn value_cells(v: &Value) -> usize {
    fn walk(v: &Value, n: &mut usize) {
        if *n > MAX_UNGRON_CELLS {
            return;
        }
        match v {
            Value::Array(a) => {
                *n += a.len().max(1);
                for x in a {
                    walk(x, n);
                }
            }
            Value::Object(m) => {
                *n += m.len().max(1);
                for (_, x) in m {
                    walk(x, n);
                }
            }
            _ => {}
        }
    }
    let mut n = 0usize;
    walk(v, &mut n);
    n
}

/// Merges two JSON structures recursively in place (same semantics as
/// original's `recursiveMerge`).
///
/// Objects merge key by key; arrays grow to the larger length and fill
/// gaps with `null`; scalar values: the second one wins.
///
/// # Errors
///
/// Returns an error if the nesting depth exceeds `MAX_UNGRON_DEPTH` (512),
/// or if attempting to merge incompatible types (object with non-object, or
/// array with non-array).
pub fn recursive_merge(mut a: Value, b: Value) -> Result<Value, UngronError> {
    let mut budget = Budget::default();
    merge_in_place(&mut a, b, 0, &mut budget)?;
    Ok(a)
}

fn merge_in_place(
    target: &mut Value,
    incoming: Value,
    depth: usize,
    budget: &mut Budget,
) -> Result<(), UngronError> {
    if depth > MAX_UNGRON_DEPTH {
        return Err(fatal(format!(
            "maximum ungron depth of {MAX_UNGRON_DEPTH} exceeded"
        )));
    }
    match target {
        Value::Object(a_map) => {
            let Value::Object(b_map) = incoming else {
                return Err(fatal("cannot merge object with non-object"));
            };
            for (k, vb) in b_map {
                if let Some(va) = a_map.get_mut(&k) {
                    merge_in_place(va, vb, depth + 1, budget)?;
                } else {
                    budget.charge(value_cells(&vb))?;
                    a_map.insert(k, vb);
                }
            }
            Ok(())
        }
        Value::Array(a_arr) => {
            let Value::Array(b_arr) = incoming else {
                return Err(fatal("cannot merge array with non-array"));
            };
            if b_arr.len() > a_arr.len() {
                budget.charge(b_arr.len() - a_arr.len())?;
                a_arr.resize(b_arr.len(), Value::Null);
            }
            for (k, vb) in b_arr.into_iter().enumerate() {
                if a_arr[k].is_null() {
                    budget.charge(value_cells(&vb))?;
                    a_arr[k] = vb;
                } else if !vb.is_null() {
                    merge_in_place(&mut a_arr[k], vb, depth + 1, budget)?;
                }
            }
            Ok(())
        }
        _ => {
            budget.charge(value_cells(&incoming))?;
            *target = incoming;
            Ok(())
        }
    }
}

fn insert_path(
    root: &mut Option<Value>,
    keys: Vec<PathKey>,
    value: Value,
    budget: &mut Budget,
) -> Result<(), UngronError> {
    if root.is_none() {
        *root = Some(fold_path(keys.into_iter(), value, budget)?);
        return Ok(());
    }

    let mut node = root.as_mut().expect("checked non-none root");
    let mut iter = keys.into_iter();
    let mut depth = 0usize;
    // Track if the last key we descended into was an array index
    // so we can apply gron's null-skip semantics at the leaf:
    // null never overwrites an already-defined array element.
    let mut last_was_array = false;

    while let Some(key) = iter.next() {
        match key {
            PathKey::Object(k) => match node {
                Value::Object(map) => {
                    if map.contains_key(&k) {
                        node = map.get_mut(&k).expect("checked key present");
                        depth += 1;
                        last_was_array = false;
                    } else {
                        map.insert(k, fold_path(iter, value, budget)?);
                        return Ok(());
                    }
                }
                Value::Array(_) => return Err(fatal("cannot merge array with non-array")),
                _ => {
                    return Err(fatal(format!(
                        "cannot merge object key `{k}` into a scalar value"
                    )));
                }
            },
            PathKey::Array(idx) => match node {
                Value::Array(arr) => {
                    if idx >= arr.len() {
                        budget.charge(idx + 1 - arr.len())?;
                        arr.resize(idx + 1, Value::Null);
                    }
                    if arr[idx].is_null() {
                        arr[idx] = fold_path(iter, value, budget)?;
                        return Ok(());
                    }
                    node = &mut arr[idx];
                    depth += 1;
                    last_was_array = true;
                }
                Value::Object(_) => return Err(fatal("cannot merge object with non-object")),
                _ => {
                    return Err(fatal(format!(
                        "cannot merge array index `{idx}` into a scalar value"
                    )));
                }
            },
        }
    }

    // gron semantics: null does NOT overwrite an already-defined array element.
    // For objects, "last wins" is correct (null overwrites).
    if last_was_array && value.is_null() {
        return Ok(());
    }
    merge_in_place(node, value, depth, budget)
}

/// Incremental ungron builder that folds statements directly into one JSON tree
/// in O(N) memory without allocating N intermediate trees.
#[derive(Debug, Default)]
pub struct UngronBuilder {
    root: Option<Value>,
    budget: Budget,
}

impl UngronBuilder {
    /// Creates an empty builder.
    #[must_use]
    pub fn new() -> Self {
        Self {
            root: None,
            budget: Budget::default(),
        }
    }

    /// Parses and inserts a single statement into the accumulated JSON tree.
    ///
    /// # Errors
    ///
    /// Returns an error if the statement cannot be parsed (invalid syntax), or
    /// if the JSON depth exceeds `MAX_UNGRON_DEPTH` (512), or if attempting to
    /// merge incompatible types (object with non-object, or array with non-array).
    pub fn push(&mut self, s: &Statement) -> Result<(), UngronError> {
        match parse_statement(s) {
            Ok((keys, value)) => insert_path(&mut self.root, keys, value, &mut self.budget),
            Err(UngronError::Recoverable(_)) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Consumes the builder, unwrapping the top-level `"json"` key when it is
    /// the sole root entry.
    ///
    /// # Errors
    ///
    /// Returns an error if no statements were parsed.
    ///
    /// # Panics
    ///
    /// Panics if the `json` key is missing from the object (this is impossible
    /// because the condition `map.len() == 1 && map.contains_key("json")` is
    /// checked just before).
    pub fn finish(self) -> Result<Value, UngronError> {
        let mut merged = self
            .root
            .ok_or_else(|| fatal("no statements were parsed"))?;
        if let Value::Object(mut map) = merged {
            if map.len() == 1 && map.contains_key("json") {
                return Ok(map.remove("json").expect("checked json root key"));
            }
            merged = Value::Object(map);
        }
        Ok(merged)
    }
}

/// Turns the list of statements into a single JSON structure.
///
/// If the final structure is an object with exactly the key `json`, that
/// value becomes the root (same behavior as the original).
///
/// # Errors
///
/// Returns an error if parsing any statement fails (see [`UngronBuilder::push`]).
pub fn to_interface(ss: &[Statement]) -> Result<Value, UngronError> {
    let mut builder = UngronBuilder::new();
    for s in ss {
        builder.push(s)?;
    }
    builder.finish()
}

/// Builds a statement from the JSON representation `[path, value]`
/// (used by `--json --ungron`). Same as the original's
/// `statementFromJSONSpec`.
///
/// # Errors
///
/// Returns an error if the input is not valid JSON, if the top-level value
/// is not a 2-element array, or if the first element is not an array (path).
pub fn statement_from_json_spec(line: &str) -> Result<Statement, String> {
    let v: Value =
        serde_json::from_str(line).map_err(|e| format!("invalid JSON representation: {e}"))?;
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
                // Reject negative indices for consistency with ungron_tokens
                // which parses as usize and fails on negatives.
                if let Some(i) = n.as_i64() {
                    if i < 0 {
                        return Err(format!(
                            "array index {i} is negative; only non-negative indices are supported"
                        ));
                    }
                    let key = i.to_string();
                    s.push(Token::new(key, TokenType::NumericKey));
                } else if let Some(u) = n.as_u64() {
                    let key = u.to_string();
                    s.push(Token::new(key, TokenType::NumericKey));
                } else {
                    return Err(format!(
                        "invalid JSON layout: path numeric key not an integer `{n}`"
                    ));
                }
            }
            _ => {
                return Err(
                    "invalid JSON layout: path elements must be string or number".to_string(),
                )
            }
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
                "invalid JSON layout: value must be a scalar or empty container".to_string(),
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
/// use gronx::ungron::pretty_value;
/// use serde_json::json;
///
/// let v = json!({"a": 1});
/// assert_eq!(pretty_value(&v, false), "{\n  \"a\": 1\n}");
/// ```
#[must_use]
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

fn push_indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("  ");
    }
}

fn write_pretty(out: &mut String, v: &Value, level: usize, color: bool) {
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
                push_indent(out, level + 1);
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
            push_indent(out, level);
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
                push_indent(out, level + 1);
                write_pretty(out, val, level + 1, color);
                if i + 1 < n {
                    out.push(',');
                }
            }
            out.push('\n');
            push_indent(out, level);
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
        let ss: Vec<Statement> = input.lines().map(statement_from_string).collect();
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
        let src = r#"{"name":"Tom","likes":["code","cheese"],"meta":{"a":1e5,"b":null},"user-agent":"x"}"#;
        let v: Value = serde_json::from_str(src).unwrap();
        let prefix = vec![Token::new("json", TokenType::Bare)];
        let mut ss = Vec::new();
        crate::flatten::fill(&mut ss, &prefix, &v).unwrap();
        ss.sort_by(|a, b| {
            if crate::flatten::less(a, b) {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            }
        });
        let lines: String = ss
            .iter()
            .map(|s| crate::flatten::statement_to_string(s))
            .collect::<Vec<_>>()
            .join("\n");
        // back to original
        let ss2: Vec<Statement> = lines.lines().map(statement_from_string).collect();
        let back = to_interface(&ss2).unwrap();
        assert_eq!(back, v);
    }

    #[test]
    fn ungron_round_trip_quoted_keys_and_empty_containers() {
        let v: Value =
            serde_json::from_str(r#"{"a b":1,"":2,"User-Agent":"u","o":{},"e":[],"🎉":"p"}"#)
                .unwrap();
        let prefix = vec![Token::new("json", TokenType::Bare)];
        let mut ss = Vec::new();
        crate::flatten::fill(&mut ss, &prefix, &v).unwrap();
        let lines: String = ss
            .iter()
            .map(|s| crate::flatten::statement_to_string(s))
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
    fn ungron_optional_semicolon_and_trailing_tokens() {
        // The trailing `;` is optional: a line ending on its value parses.
        assert_eq!(ungron_str("json.a = 1"), "{\n  \"a\": 1\n}");
        assert_eq!(ungron_str("json.a = 1;"), "{\n  \"a\": 1\n}");
        // A second value after the first is rejected instead of silently
        // dropped. The lexer stops at the first value, so build the tokens.
        let ss = [Statement::from(vec![
            Token::new("json", TokenType::Bare),
            Token::new(".", TokenType::Dot),
            Token::new("a", TokenType::Bare),
            Token::new("=", TokenType::Equals),
            Token::new("true", TokenType::True),
            Token::new("false", TokenType::False),
            Token::new(";", TokenType::Semi),
        ])];
        let err = to_interface(&ss).unwrap_err();
        assert!(
            err.to_string().contains("trailing tokens after value"),
            "{err}"
        );
    }

    #[test]
    fn ungron_charges_a_document_wide_cell_budget() {
        // Each nested index multiplies the parent's length; the per-index cap
        // alone would let this allocate gigabytes.
        let line = format!("json{} = 1;", "[999999]".repeat(12));
        let ss = [statement_from_string(&line)];
        let err = to_interface(&ss).unwrap_err();
        assert!(
            err.to_string().contains("allocated cells"),
            "expected a budget error, got {err}"
        );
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
        assert_eq!(pretty_value(&v, false), "{\n  \"o\": {},\n  \"a\": []\n}");
    }

    #[test]
    fn pretty_value_keeps_big_numbers_and_raw_lexemes() {
        let v: Value =
            serde_json::from_str(r#"{"n":123456789012345678901234567890,"e":1e5}"#).unwrap();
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
        crate::flatten::fill(&mut ss, &prefix, &v).unwrap();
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

    // -----------------------------------------------------------------------
    // Red tests: ungron depth limit, numeric-index overflow and array cap.
    // These fail against the current code (stack overflow / panics) and pass
    // after the defensive fixes are applied (green).
    // -----------------------------------------------------------------------

    #[test]
    fn ungron_too_deep_statement_fails_cleanly() {
        // Depth beyond the limit (plus the `json` root, which counts as one
        // more level) would previously overflow the stack. Run on a
        // large-stack thread so the guard triggers, not a stack overflow.
        let depth = super::MAX_UNGRON_DEPTH;
        let handle = std::thread::Builder::new()
            .name("depth-probe".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let mut path = String::from("json");
                for _ in 0..depth {
                    path.push_str("[0]");
                }
                path.push_str(" = 1;");
                let tokens = statement_from_string(&path);
                ungron_tokens(&tokens)
            })
            .expect("spawn depth probe thread");

        let result = handle.join().expect("depth probe thread should not panic");
        assert!(
            matches!(&result, Err(UngronError::Fatal(msg)) if msg.contains("depth")),
            "expected a clean depth error, got {result:?}"
        );
    }

    #[test]
    fn ungron_deep_input_on_small_stack_fails_cleanly_not_overflow() {
        // Windows child-process main thread has a ~1 MiB stack (Linux ~8 MiB).
        // A path with 100k nested `[0]` produced 300k recursive frames (one per
        // `[`, key and `]`) that overflowed that stack BEFORE the depth guard
        // triggered. Run ungron on a 1 MiB stack thread to reproduce: it must
        // fail with a clean depth error, not a stack overflow / abort.
        let handle = std::thread::Builder::new()
            .name("small-stack".into())
            .stack_size(1_000_000)
            .spawn(|| {
                let mut path = String::from("json");
                for _ in 0..100_000 {
                    path.push_str("[0]");
                }
                path.push_str(" = 1;");
                let tokens = statement_from_string(&path);
                ungron_tokens(&tokens)
            })
            .expect("spawn small-stack thread");

        let result = handle.join().expect("small-stack thread should not panic");
        assert!(
            matches!(&result, Err(UngronError::Fatal(msg)) if msg.contains("depth")),
            "expected a clean depth error on a 1 MiB stack, got {result:?}"
        );
    }

    #[test]
    fn ungron_max_index_overflow_fails_cleanly() {
        // json[18446744073709551615] = "x" used to panic with
        // "attempt to add with overflow" / index out of bounds.
        let tokens = statement_from_string(r#"json[18446744073709551615] = "x";"#);
        let result = ungron_tokens(&tokens);
        assert!(
            matches!(&result, Err(UngronError::Fatal(msg)) if msg.contains("index") || msg.contains("too large")),
            "expected a clean index error, got {result:?}"
        );
    }

    #[test]
    fn ungron_array_index_cap_fails_cleanly() {
        // json[100000000] = "x" would allocate ~1.6GB of memory.
        let tokens = statement_from_string(r#"json[100000000] = "x";"#);
        let result = ungron_tokens(&tokens);
        assert!(
            matches!(&result, Err(UngronError::Fatal(msg)) if msg.contains("too large")),
            "expected a clean array-cap error, got {result:?}"
        );
    }

    #[test]
    fn ungron_depth_just_at_limit_is_accepted() {
        // Exactly at the limit must still succeed (no off-by-one regression).
        // The `json` root counts as one level, so MAX-1 nested indices bring
        // the final depth to exactly MAX.
        let depth = super::MAX_UNGRON_DEPTH - 1;
        let handle = std::thread::Builder::new()
            .name("depth-limit".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let mut path = String::from("json");
                for _ in 0..depth {
                    path.push_str("[0]");
                }
                path.push_str(" = 1;");
                let tokens = statement_from_string(&path);
                ungron_tokens(&tokens)
            })
            .expect("spawn depth-limit thread");

        let result = handle.join().expect("depth-limit thread should not panic");
        assert!(
            result.is_ok(),
            "depth at the limit should be accepted, got {result:?}"
        );
    }

    // --- Added tests for coverage gaps ---

    #[test]
    fn ungron_tokens_quoted_key_with_escapes() {
        // Test quoted key parsing with escaped chars
        let tokens = statement_from_string(r#"json["a\"b"] = 1;"#);
        let result = ungron_tokens(&tokens).unwrap();
        assert_eq!(result["json"]["a\"b"], 1);
    }

    #[test]
    fn ungron_tokens_numeric_key_parsing() {
        let tokens = statement_from_string("json[42] = \"x\";");
        let result = ungron_tokens(&tokens).unwrap();
        assert_eq!(result["json"][42], "x");
    }

    #[test]
    fn ungron_tokens_path_with_bare_and_brackets() {
        let tokens = statement_from_string("json.foo[0].bar = 1;");
        let result = ungron_tokens(&tokens).unwrap();
        assert_eq!(result["json"]["foo"][0]["bar"], 1);
    }

    #[test]
    fn ungron_tokens_skips_leading_punctuation() {
        // Leading dots and brackets should be skipped; the leading dot is ignored
        let tokens = statement_from_string(".json.a = 1;");
        let result = ungron_tokens(&tokens).unwrap();
        // .json.a = 1; becomes path json.a (the leading dot is skipped)
        assert_eq!(result["json"]["a"], 1);
    }

    #[test]
    fn ungron_tokens_error_token_is_fatal() {
        let tokens = statement_from_string("json.. = 1;");
        let result = ungron_tokens(&tokens);
        assert!(matches!(result, Err(UngronError::Fatal(_))));
    }

    #[test]
    fn ungron_tokens_invalid_quoted_key_is_fatal() {
        // A quoted key whose content is not valid JSON (invalid escape) is a
        // fatal parse error, not a panic.
        let tokens = statement_from_string(r#"json["bad\x"] = 1;"#);
        let result = ungron_tokens(&tokens);
        assert!(
            matches!(&result, Err(UngronError::Fatal(msg)) if msg.contains("invalid quoted key")),
            "expected a clean quoted-key error, got {result:?}"
        );
    }

    #[test]
    fn ungron_tokens_dot_path_depth_overflow_is_fatal() {
        // A deeply nested dot path (`json.a.a.a...`) exceeds the depth limit via
        // the Bare-key branch, not just the numeric `[0]` branch.
        let depth = super::MAX_UNGRON_DEPTH + 1;
        let handle = std::thread::Builder::new()
            .name("dot-depth".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let mut path = String::from("json");
                for _ in 0..depth {
                    path.push_str(".a");
                }
                path.push_str(" = 1;");
                let tokens = statement_from_string(&path);
                ungron_tokens(&tokens)
            })
            .expect("spawn dot-depth thread");

        let result = handle.join().expect("dot-depth thread should not panic");
        assert!(
            matches!(&result, Err(UngronError::Fatal(msg)) if msg.contains("depth")),
            "expected a clean depth error, got {result:?}"
        );
    }

    #[test]
    fn ungron_tokens_quoted_path_depth_overflow_is_fatal() {
        // A deeply nested quoted-key path (`json["a"]["a"]...`) exceeds the
        // depth limit via the QuotedKey branch.
        let depth = super::MAX_UNGRON_DEPTH + 1;
        let handle = std::thread::Builder::new()
            .name("quoted-depth".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let mut path = String::from("json");
                for _ in 0..depth {
                    path.push_str("[\"a\"]");
                }
                path.push_str(" = 1;");
                let tokens = statement_from_string(&path);
                ungron_tokens(&tokens)
            })
            .expect("spawn quoted-depth thread");

        let result = handle.join().expect("quoted-depth thread should not panic");
        assert!(
            matches!(&result, Err(UngronError::Fatal(msg)) if msg.contains("depth")),
            "expected a clean depth error, got {result:?}"
        );
    }

    #[test]
    fn ungron_tokens_invalid_integer_key_is_fatal() {
        // A numeric path key that is not a valid unsigned integer is fatal.
        // Build the token stream by hand so the key text is non-numeric.
        let tokens = vec![
            Token::new("json", TokenType::Bare),
            Token::new("[", TokenType::LBrace),
            Token::new("12x", TokenType::NumericKey),
            Token::new("]", TokenType::RBrace),
            Token::new("=", TokenType::Equals),
            Token::new("1", TokenType::Number),
            Token::new(";", TokenType::Semi),
        ];
        let result = ungron_tokens(&tokens);
        assert!(
            matches!(&result, Err(UngronError::Fatal(msg)) if msg.contains("invalid integer key")),
            "expected a clean integer-key error, got {result:?}"
        );
    }

    #[test]
    fn ungron_tokens_empty_value_is_error() {
        // Statement with no value token
        let tokens = statement_from_string("json.a = ;");
        let result = ungron_tokens(&tokens);
        assert!(matches!(result, Err(UngronError::Fatal(_))));
    }

    #[test]
    fn ungron_error_display_for_recoverable() {
        // The Display impl for a Recoverable error renders just its message.
        let err = UngronError::Recoverable("empty input");
        assert_eq!(err.to_string(), "empty input");
        // And a Fatal error renders its message too.
        let err = UngronError::Fatal("boom".to_string());
        assert_eq!(err.to_string(), "boom");
    }

    #[test]
    fn ungron_tokens_path_only_without_value_fails_cleanly() {
        // A path with no value (e.g. just "not") must NOT panic; it should
        // fail with a clean fatal error.
        let tokens = statement_from_string("not");
        let result = ungron_tokens(&tokens);
        assert!(
            matches!(&result, Err(UngronError::Fatal(msg)) if msg.contains("no value")),
            "expected a clean 'no value' error, got {result:?}"
        );
    }

    #[test]
    fn ungron_tokens_nested_path_only_without_value_fails_cleanly() {
        // "json.a" (path only, no value) previously panicked on the empty tail.
        let tokens = statement_from_string("json.a");
        let result = ungron_tokens(&tokens);
        assert!(
            matches!(&result, Err(UngronError::Fatal(msg)) if msg.contains("no value")),
            "expected a clean 'no value' error, got {result:?}"
        );
    }

    #[test]
    fn ungron_tokens_unexpected_token_type() {
        // A token that doesn't fit any expected type
        let tokens = statement_from_string("json@ = 1;"); // @ is not valid
        let result = ungron_tokens(&tokens);
        assert!(matches!(result, Err(UngronError::Fatal(_))));
    }

    #[test]
    fn recursive_merge_objects() {
        let a = serde_json::json!({"a": 1, "b": {"x": 10}});
        let b = serde_json::json!({"b": {"y": 20}, "c": 3});
        let merged = recursive_merge(a, b).unwrap();
        assert_eq!(merged["a"], 1);
        assert_eq!(merged["b"]["x"], 10);
        assert_eq!(merged["b"]["y"], 20);
        assert_eq!(merged["c"], 3);
    }

    #[test]
    fn recursive_merge_arrays_pad_with_null() {
        let a = serde_json::json!([1, 2]);
        let b = serde_json::json!([null, 3, 4]);
        let merged = recursive_merge(a, b).unwrap();
        assert_eq!(merged[0], 1);
        assert_eq!(merged[1], 3);
        assert_eq!(merged[2], 4);
    }

    #[test]
    fn recursive_merge_array_with_nested_objects() {
        let a = serde_json::json!([{"x": 1}]);
        let b = serde_json::json!([{"y": 2}]);
        let merged = recursive_merge(a, b).unwrap();
        assert_eq!(merged[0]["x"], 1);
        assert_eq!(merged[0]["y"], 2);
    }

    #[test]
    fn recursive_merge_scalar_overwrites() {
        let a = serde_json::json!(42);
        let b = serde_json::json!("hello");
        let merged = recursive_merge(a, b).unwrap();
        assert_eq!(merged, "hello");
    }

    #[test]
    fn recursive_merge_object_with_non_object_is_fatal() {
        let a = serde_json::json!({"a": 1});
        let b = serde_json::json!(42); // object vs scalar mismatch
        let result = recursive_merge(a, b);
        assert!(
            matches!(&result, Err(UngronError::Fatal(msg)) if msg.contains("cannot merge object with non-object")),
            "expected a clean merge error, got {result:?}"
        );
    }

    #[test]
    fn recursive_merge_array_with_non_array_is_fatal() {
        let a = serde_json::json!([1, 2]);
        let b = serde_json::json!("x"); // array vs scalar mismatch
        let result = recursive_merge(a, b);
        assert!(
            matches!(&result, Err(UngronError::Fatal(msg)) if msg.contains("cannot merge array with non-array")),
            "expected a clean merge error, got {result:?}"
        );
    }

    #[test]
    fn recursive_merge_array_with_nested_objects_merges() {
        let a = serde_json::json!({"arr": [{"x": 1, "z": 9}]});
        let b = serde_json::json!({"arr": [{"y": 2}]});
        let merged = recursive_merge(a, b).unwrap();
        assert_eq!(merged["arr"][0]["x"], 1);
        assert_eq!(merged["arr"][0]["y"], 2);
        assert_eq!(merged["arr"][0]["z"], 9);
    }

    #[test]
    fn recursive_merge_depth_overflow_is_fatal() {
        // Merging values nested deeper than MAX_UNGRON_DEPTH must hit the depth
        // guard inside `recursive_merge_depth` and fail cleanly (not overflow).
        let depth = super::MAX_UNGRON_DEPTH + 4;
        let handle = std::thread::Builder::new()
            .name("merge-depth".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let mut a = serde_json::json!({"leaf": 1});
                let mut b = serde_json::json!({"other": 2});
                for _ in 0..depth {
                    a = serde_json::json!({"a": a});
                    b = serde_json::json!({"a": b});
                }
                recursive_merge(a, b)
            })
            .expect("spawn merge-depth thread");

        let result = handle.join().expect("merge-depth thread should not panic");
        assert!(
            matches!(&result, Err(UngronError::Fatal(msg)) if msg.contains("depth")),
            "expected a clean depth error from recursive_merge, got {result:?}"
        );
    }

    #[test]
    fn to_interface_strips_json_wrapper() {
        let ss: Vec<Statement> = vec![
            statement_from_string("json = {};"),
            statement_from_string("json.a = 1;"),
        ];
        let result = to_interface(&ss).unwrap();
        assert_eq!(result["a"], 1);
    }

    #[test]
    fn to_interface_keeps_other_root_keys() {
        let ss: Vec<Statement> = vec![
            statement_from_string("json = {};"),
            statement_from_string("other = 2;"),
        ];
        let result = to_interface(&ss).unwrap();
        // With more than just the "json" key, the root wrapper is kept as-is
        let obj = result.as_object().unwrap();
        assert!(obj.contains_key("json"));
        assert_eq!(result["other"], 2);
    }

    #[test]
    fn statement_from_json_spec_all_value_types() {
        // Test all value types in JSON spec
        let tests: Vec<(&str, Value)> = vec![
            ("[[\"a\"],true]", serde_json::json!(true)),
            ("[[\"a\"],false]", serde_json::json!(false)),
            ("[[\"a\"],null]", serde_json::json!(null)),
            ("[[\"a\"],42]", serde_json::json!(42)),
            ("[[\"a\"],1.5]", serde_json::json!(1.5)),
            ("[[\"a\"],\"hello\"]", serde_json::json!("hello")),
            ("[[\"a\"],[]]", serde_json::json!([])),
            ("[[\"a\"],{}]", serde_json::json!({})),
        ];

        for (spec, expected) in tests {
            let stmt = statement_from_json_spec(spec).unwrap();
            let tokens: Vec<Token> = stmt;
            let value = ungron_tokens(&tokens).unwrap();
            // ungron_tokens keeps the `json` wrapper; unwrap it first
            assert_eq!(value["json"]["a"], expected, "spec={spec}");
        }
    }

    #[test]
    fn statement_from_json_spec_rejects_complex_values() {
        // Non-scalar, non-empty-container values should be rejected
        assert!(statement_from_json_spec("[[\"a\"],[1,2]]").is_err());
        assert!(statement_from_json_spec("[[\"a\"],{\"b\":1}]").is_err());
    }

    #[test]
    fn statement_from_json_spec_rejects_invalid_layouts() {
        // Top-level must be a 2-element [path, value] array.
        assert_eq!(
            statement_from_json_spec(r#"{"a":1}"#),
            Err("invalid JSON layout: expected [path, value]".to_string())
        );
        assert_eq!(
            statement_from_json_spec(r"[1,2,3]"),
            Err("invalid JSON layout: expected array with 2 elements".to_string())
        );
        // path must itself be an array
        assert_eq!(
            statement_from_json_spec(r#"["a",1]"#),
            Err("invalid JSON layout: path must be an array".to_string())
        );
    }

    #[test]
    fn statement_from_json_spec_rejects_bad_path_elements() {
        // A numeric path element that is not an integer is rejected.
        assert_eq!(
            statement_from_json_spec(r#"[[1.5],"x"]"#),
            Err("invalid JSON layout: path numeric key not an integer `1.5`".to_string())
        );
        // A path element that is neither string nor number is rejected.
        assert_eq!(
            statement_from_json_spec(r#"[[true],"x"]"#),
            Err("invalid JSON layout: path elements must be string or number".to_string())
        );
    }

    #[test]
    fn statement_from_json_spec_rejects_negative_integer_path_key() {
        // A negative integer path key is rejected for consistency with
        // ungron_tokens which parses array indices as usize.
        let err = statement_from_json_spec(r#"[[-3],"x"]"#).unwrap_err();
        assert!(err.contains("negative"));
    }

    #[test]
    fn pretty_value_empty_object_and_array() {
        assert_eq!(pretty_value(&serde_json::json!({}), false), "{}");
        assert_eq!(pretty_value(&serde_json::json!([]), false), "[]");
    }

    #[test]
    fn pretty_value_colorizes_booleans_and_null() {
        // The colored forms of booleans/null go through `paint(.., COLOR_BOOL)`.
        assert!(pretty_value(&serde_json::json!(true), true).contains("\u{1b}[36m"));
        assert!(pretty_value(&serde_json::json!(false), true).contains("\u{1b}[36m"));
        assert!(pretty_value(&serde_json::json!(null), true).contains("\u{1b}[36m"));
        // Non-colored forms stay plain.
        assert_eq!(pretty_value(&serde_json::json!(true), false), "true");
        assert_eq!(pretty_value(&serde_json::json!(false), false), "false");
        assert_eq!(pretty_value(&serde_json::json!(null), false), "null");
    }

    #[test]
    fn pretty_value_with_color() {
        let v = serde_json::json!({"a": 1, "b": "hello"});
        let out = pretty_value(&v, true);
        assert!(out.contains('\u{1b}')); // Has ANSI codes
        assert!(out.contains('a'));
        assert!(out.contains("hello"));
    }

    #[test]
    fn pretty_value_nested_objects_and_arrays() {
        let v = serde_json::json!({"obj": {"nested": [1, 2, {"deep": true}]}});
        let out = pretty_value(&v, false);
        assert!(out.contains("obj"));
        assert!(out.contains("nested"));
        assert!(out.contains("deep"));
        assert!(out.contains("true"));
    }

    #[test]
    fn pretty_value_preserves_number_format() {
        // Use string parsing to keep huge integers and raw lexemes
        let v: Value =
            serde_json::from_str(r#"{"e":1e5,"f":0.10,"big":123456789012345678901234567890}"#)
                .unwrap();
        let out = pretty_value(&v, false);
        assert!(out.contains("1e5"));
        assert!(out.contains("0.10"));
        assert!(out.contains("123456789012345678901234567890"));
    }

    #[test]
    fn ungron_large_array_stays_linear_in_memory_and_fast() {
        let mut builder = UngronBuilder::new();
        builder.push(&statement_from_string("json = [];")).unwrap();
        for i in 0..100_000 {
            let line = format!("json[{i}] = 1;");
            builder.push(&statement_from_string(&line)).unwrap();
        }
        let val = builder.finish().unwrap();
        let arr = val.as_array().unwrap();
        assert_eq!(arr.len(), 100_000);
        assert_eq!(arr[0], 1);
        assert_eq!(arr[50_000], 1);
        assert_eq!(arr[99_999], 1);
    }

    #[test]
    fn ungron_out_of_order_type_conflicts_and_empty_containers() {
        // Out-of-order array indices pad gaps with null
        let out = ungron_str("json[3] = \"d\";\njson[1] = \"b\";\n");
        assert_eq!(out, "[\n  null,\n  \"b\",\n  null,\n  \"d\"\n]");

        // Object/array type mismatches fail cleanly
        let err_obj_arr = to_interface(&[
            statement_from_string("json = {};"),
            statement_from_string("json[0] = 1;"),
        ])
        .unwrap_err();
        assert!(err_obj_arr
            .to_string()
            .contains("cannot merge object with non-object"));

        let err_arr_obj = to_interface(&[
            statement_from_string("json = [];"),
            statement_from_string("json.a = 1;"),
        ])
        .unwrap_err();
        assert!(err_arr_obj
            .to_string()
            .contains("cannot merge array with non-array"));

        // A scalar and a container on the same path conflict, in either order.
        for (first, second) in [
            ("json.a = 1;", "json.a.b = 2;"),
            ("json.a.b = 2;", "json.a = 1;"),
        ] {
            let err = to_interface(&[statement_from_string(first), statement_from_string(second)])
                .unwrap_err();
            assert!(err.to_string().contains("cannot merge"), "{err}");
        }

        // Empty containers after children preserve accumulated children
        let v_obj = to_interface(&[
            statement_from_string("json.a.b = 1;"),
            statement_from_string("json.a = {};"),
        ])
        .unwrap();
        assert_eq!(v_obj["a"]["b"], 1);

        let v_arr = to_interface(&[
            statement_from_string("json[0] = 1;"),
            statement_from_string("json = [];"),
        ])
        .unwrap();
        assert_eq!(v_arr[0], 1);
    }

    #[test]
    fn ungron_array_element_not_overwritten_by_null() {
        // gron semantics: a defined array element is NOT overwritten by null
        // null only fills empty slots, never clobbers existing values
        let out = ungron_str("json.a[0] = 1;\njson.a[0] = null;\n");
        assert_eq!(out, "{\n  \"a\": [\n    1\n  ]\n}");
    }

    #[test]
    fn ungron_array_element_null_then_value_wins() {
        // null first, then a value: value wins
        let out = ungron_str("json.a[0] = null;\njson.a[0] = 1;\n");
        assert_eq!(out, "{\n  \"a\": [\n    1\n  ]\n}");
    }
}
