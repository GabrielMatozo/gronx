//! Statements in the gron format: building, flattening JSON, natural sorting
//! and conversion to text/JSON-stream.

use serde_json::Value;
use std::cmp::Ordering;

use crate::cmp_statements;
use crate::identifier::valid_identifier;
use crate::token::{quote_string, Token, TokenType};

/// A statement is a list of tokens representing an assignment, such as
/// `json.city = "Leeds";`.
pub type Statement = Vec<Token>;

/// Maximum nesting depth for flattening.
pub const MAX_DEPTH: usize = 512;

/// Appends a new bare word token to a path (e.g. `json` becomes `json.foo`).
#[must_use]
pub fn with_bare(path: &Statement, key: &str) -> Statement {
    let mut out = path.clone();
    out.push(Token::new(".", TokenType::Dot));
    out.push(Token::new(key, TokenType::Bare));
    out
}

/// Appends a new quoted key token to a path (e.g. `json` becomes `json["foo bar"]`).
#[must_use]
pub fn with_quoted_key(path: &Statement, key: &str) -> Statement {
    let mut out = path.clone();
    out.push(Token::new("[", TokenType::LBrace));
    out.push(Token::new(quote_string(key), TokenType::QuotedKey));
    out.push(Token::new("]", TokenType::RBrace));
    out
}

/// Appends a new numeric key token to a path (e.g. `json` becomes `json[0]`).
#[must_use]
pub fn with_numeric_key(path: &Statement, key: usize) -> Statement {
    let mut out = path.clone();
    out.push(Token::new("[", TokenType::LBrace));
    out.push(Token::new(key.to_string(), TokenType::NumericKey));
    out.push(Token::new("]", TokenType::RBrace));
    out
}

/// Builds a complete statement: path + `=` + value + `;`.
fn add_with_value(path: &Statement, value: Token) -> Statement {
    let mut out = path.clone();
    out.push(Token::new("=", TokenType::Equals));
    out.push(value);
    out.push(Token::new(";", TokenType::Semi));
    out
}

/// Recursively fills the statement list from a JSON value.
///
/// Same logic as the original's `fill`: one statement is added per path;
/// objects and arrays (empty or not) are represented by `{}`/`[]` while their
/// children are emitted as separate statements.
///
/// # Errors
///
/// Returns an error if an array index exceeds `MAX_ARRAY_INDEX` (1,000,000),
/// preventing generation of statements that cannot be ungronned.
///
/// # Examples
///
/// ```
/// use gronx::flatten::{fill, statement_to_string};
/// use gronx::token::{Token, TokenType};
///
/// let value: serde_json::Value = serde_json::from_str(r#"{"a": [1]}"#).unwrap();
/// let prefix = vec![Token::new("json", TokenType::Bare)];
/// let mut statements = Vec::new();
/// fill(&mut statements, &prefix, &value).unwrap();
///
/// let lines: Vec<String> = statements.iter().map(statement_to_string).collect();
/// assert_eq!(
///     lines,
///     ["json = {};", "json.a = [];", "json.a[0] = 1;"]
/// );
/// ```
pub fn fill(ss: &mut Vec<Statement>, prefix: &Statement, v: &Value) -> Result<(), String> {
    fill_recursive(ss, prefix, v, 0)
}

fn fill_recursive(
    ss: &mut Vec<Statement>,
    prefix: &Statement,
    v: &Value,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err(format!("maximum flatten depth of {MAX_DEPTH} exceeded"));
    }
    ss.push(add_with_value(
        prefix,
        crate::token::value_token_from_value(v),
    ));
    match v {
        Value::Object(map) => {
            for (k, sub) in map {
                if valid_identifier(k) {
                    let path = with_bare(prefix, k);
                    fill_recursive(ss, &path, sub, depth + 1)?;
                } else {
                    let path = with_quoted_key(prefix, k);
                    fill_recursive(ss, &path, sub, depth + 1)?;
                }
            }
        }
        Value::Array(arr) => {
            for (i, sub) in arr.iter().enumerate() {
                if i >= crate::ungron::MAX_ARRAY_INDEX {
                    return Err(format!(
                        "array index {i} exceeds maximum of {}",
                        crate::ungron::MAX_ARRAY_INDEX
                    ));
                }
                let path = with_numeric_key(prefix, i);
                fill_recursive(ss, &path, sub, depth + 1)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Natural comparison of two statements, identical to the original's `Less`:
///
/// - shorter statements come first when one is a prefix of the other;
/// - `=` (the node's own statement) comes before its children, so
///   `json.a = 1` sorts before `json.a.b = 2`;
/// - numeric keys compare as integers (`json[2]` before `json[10]`);
/// - two numeric values compare as floats; everything else by text.
#[must_use]
pub fn less(a: &Statement, b: &Statement) -> bool {
    cmp_statements(a, b) == Ordering::Less
}

/// Converts an assignment statement to its JSON representation
/// (`[path, value]`), same as the original's `jsonify`.
///
/// # Errors
///
/// Returns an error if the statement is not a valid assignment (missing `=` or `;`,
/// or doesn't start with a bare key).
pub fn jsonify(s: &Statement) -> Result<Statement, String> {
    if s.len() < 4
        || s[0].typ != TokenType::Bare
        || s[s.len() - 3].typ != TokenType::Equals
        || s[s.len() - 1].typ != TokenType::Semi
    {
        return Err("not an assignment statement".to_string());
    }

    let mut j: Statement = Vec::with_capacity(s.len() + 1);
    j.push(Token::new("[", TokenType::LBrace));
    j.push(Token::new("[", TokenType::LBrace));
    for t in &s[1..s.len() - 3] {
        match t.typ {
            TokenType::NumericKey | TokenType::QuotedKey => {
                j.push(t.clone());
                j.push(Token::new(",", TokenType::Comma));
            }
            TokenType::Bare => {
                j.push(Token::new(quote_string(&t.text), TokenType::QuotedKey));
                j.push(Token::new(",", TokenType::Comma));
            }
            _ => {}
        }
    }
    if j.last().is_some_and(|t| t.typ == TokenType::Comma) {
        j.pop();
    }
    j.push(Token::new("]", TokenType::LBrace));
    j.push(Token::new(",", TokenType::Comma));
    j.push(s[s.len() - 2].clone());
    j.push(Token::new("]", TokenType::LBrace));
    Ok(j)
}

/// The string form of a statement (no color).
#[must_use]
pub fn statement_to_string(s: &Statement) -> String {
    let mut out = String::new();
    for t in s {
        out.push_str(&t.format());
    }
    out
}

/// The string form of a statement with ANSI color codes.
#[must_use]
pub fn statement_to_color_string(s: &Statement) -> String {
    let mut out = String::new();
    for t in s {
        out.push_str(&t.format_color());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    fn flatten_lines(input: &str) -> Vec<String> {
        let v: Value = serde_json::from_str(input).unwrap();
        let prefix = vec![Token::new("json", TokenType::Bare)];
        let mut ss = Vec::new();
        fill(&mut ss, &prefix, &v).unwrap();
        ss.sort_by(|a, b| {
            if less(a, b) {
                std::cmp::Ordering::Less
            } else if less(b, a) {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        });
        ss.iter().map(statement_to_string).collect()
    }

    #[test]
    fn flatten_sorts_nested_object_like_original() {
        let lines = flatten_lines(
            r#"{"contact":{"email":"mail@tomnomnom.com","twitter":"@TomNomNom"},"name":"Tom","likes":["code","cheese","meat"]}"#,
        );
        assert_eq!(
            lines,
            [
                "json = {};",
                "json.contact = {};",
                "json.contact.email = \"mail@tomnomnom.com\";",
                "json.contact.twitter = \"@TomNomNom\";",
                "json.likes = [];",
                "json.likes[0] = \"code\";",
                "json.likes[1] = \"cheese\";",
                "json.likes[2] = \"meat\";",
                "json.name = \"Tom\";",
            ]
        );
    }

    #[test]
    fn flatten_indexes_nested_arrays_and_objects() {
        let lines = flatten_lines(r#"{"arr":[[1,2],{"x":null}]}"#);
        assert_eq!(
            lines,
            [
                "json = {};",
                "json.arr = [];",
                "json.arr[0] = [];",
                "json.arr[0][0] = 1;",
                "json.arr[0][1] = 2;",
                "json.arr[1] = {};",
                "json.arr[1].x = null;",
            ]
        );
    }

    #[test]
    fn flatten_emits_empty_containers() {
        assert_eq!(
            flatten_lines(r#"{"o":{},"a":[]}"#),
            ["json = {};", "json.a = [];", "json.o = {};",]
        );
    }

    #[test]
    fn flatten_prints_numbers_and_booleans_raw() {
        let lines = flatten_lines(
            r#"{"int":42,"neg":-1,"f":1.5,"zr":0.10,"big":123456789012345678901234567890,"t":true,"f_":false}"#,
        );
        assert_eq!(
            lines,
            [
                "json = {};",
                "json.big = 123456789012345678901234567890;",
                "json.f = 1.5;",
                "json.f_ = false;",
                "json.int = 42;",
                "json.neg = -1;",
                "json.t = true;",
                "json.zr = 0.10;",
            ]
        );
    }

    #[test]
    fn flatten_normalizes_exponents_like_original() {
        let lines = flatten_lines(r#"{"e":1e5,"n":1.5e10}"#);
        assert_eq!(lines, ["json = {};", "json.e = 1e5;", "json.n = 1.5e10;"]);
    }

    #[test]
    fn flatten_keeps_unicode_and_emoji_in_values() {
        let lines = flatten_lines(r#"{"emoji":"🎉 ok","ä":1}"#);
        assert_eq!(
            lines,
            ["json = {};", "json.emoji = \"🎉 ok\";", "json.ä = 1;"]
        );
    }

    #[test]
    fn flatten_quotes_non_identifier_keys() {
        let lines = flatten_lines(r#"{"User-Agent":"gron/0.1","1x":2,"a b":3,"class":4,"":5}"#);
        // the natural sort compares token text, which includes the quotes
        assert_eq!(
            lines,
            [
                "json = {};",
                "json[\"\"] = 5;",
                "json[\"1x\"] = 2;",
                "json[\"User-Agent\"] = \"gron/0.1\";",
                "json[\"a b\"] = 3;",
                "json[\"class\"] = 4;",
            ]
        );
    }

    #[test]
    fn flatten_quotes_emoji_keys() {
        let lines = flatten_lines(r#"{"🎉":"party"}"#);
        assert_eq!(lines, ["json = {};", "json[\"🎉\"] = \"party\";"]);
    }

    #[test]
    fn flatten_escapes_strings_in_values() {
        let lines = flatten_lines(r#"{"s":"line\n\t\"a\"\\ b"}"#);
        assert_eq!(lines[1], "json.s = \"line\\n\\t\\\"a\\\"\\\\ b\";");
    }

    #[test]
    fn flatten_rejects_array_exceeding_max_index() {
        // Array with > MAX_ARRAY_INDEX elements should fail with a clean error
        // rather than silently overflow or produce ungronnable output.
        let mut big = String::from("[");
        for i in 0..=crate::ungron::MAX_ARRAY_INDEX {
            if i > 0 {
                big.push(',');
            }
            let _ = write!(big, "\"item{i}\"");
        }
        big.push(']');
        let v: Value = serde_json::from_str(&big).unwrap();
        let prefix = vec![Token::new("json", TokenType::Bare)];
        let mut ss = Vec::new();
        let result = fill(&mut ss, &prefix, &v);
        // Should error out before producing >1M statements
        assert!(result.is_err());
    }

    #[test]
    fn flatten_handles_deep_nesting() {
        let mut deep = String::new();
        for i in 0..50 {
            let _ = write!(deep, "{{\"k{i}\":");
        }
        deep.push_str("{\"leaf\":1}");
        deep.push_str(&"}".repeat(50));
        let lines = flatten_lines(&deep);
        // root + 50 intermediate objects + leaf
        assert_eq!(lines.len(), 52);
        assert_eq!(lines[0], "json = {};");
        let mut path = String::from("json");
        for i in 0..50 {
            let _ = write!(path, ".k{i}");
        }
        assert_eq!(lines[50], format!("{path} = {{}};"));
        assert_eq!(lines[51], format!("{path}.leaf = 1;"));
    }

    #[test]
    fn flatten_rejects_deep_nesting() {
        let mut v = Value::Object(serde_json::Map::new());
        for _ in 0..600 {
            let mut map = serde_json::Map::new();
            map.insert("k".to_string(), v);
            v = Value::Object(map);
        }
        let prefix = vec![Token::new("json", TokenType::Bare)];
        let mut ss = Vec::new();
        let result = fill(&mut ss, &prefix, &v);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("depth"));
    }

    #[test]
    fn natural_sort_keeps_array_indices_in_order() {
        let input = (0..12u32)
            .map(|i| format!("\"{i}\""))
            .collect::<Vec<_>>()
            .join(",");
        let lines = flatten_lines(&format!("[{input}]"));
        assert_eq!(lines[0], "json = [];");
        assert_eq!(lines[1], "json[0] = \"0\";");
        assert_eq!(lines[2], "json[1] = \"1\";");
        assert_eq!(lines[12], "json[11] = \"11\";");
        // numeric comparison, not lexicographic: json[10] comes after json[9]
        let idx9 = lines
            .iter()
            .position(|l| l.starts_with("json[9] "))
            .unwrap();
        let idx10 = lines
            .iter()
            .position(|l| l.starts_with("json[10] "))
            .unwrap();
        assert!(idx9 < idx10);
    }

    #[test]
    fn fill_preserves_document_order_before_sorting() {
        // used by --no-sort
        let v: Value = serde_json::from_str(r#"{"z":1,"a":2,"m":{"y":1,"b":2}}"#).unwrap();
        let prefix = vec![Token::new("json", TokenType::Bare)];
        let mut ss = Vec::new();
        fill(&mut ss, &prefix, &v).unwrap();
        let lines: Vec<String> = ss.iter().map(statement_to_string).collect();
        assert_eq!(
            lines,
            [
                "json = {};",
                "json.z = 1;",
                "json.a = 2;",
                "json.m = {};",
                "json.m.y = 1;",
                "json.m.b = 2;",
            ]
        );
    }

    #[test]
    fn jsonify_matches_original_format() {
        let v: Value = serde_json::from_str(r#"{"User-Agent":"x","likes":["a"]}"#).unwrap();
        let prefix = vec![Token::new("json", TokenType::Bare)];
        let mut ss = Vec::new();
        fill(&mut ss, &prefix, &v).unwrap();
        ss.sort_by(|a, b| {
            if less(a, b) {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            }
        });
        let rendered: Vec<String> = ss
            .iter()
            .map(|s| statement_to_string(&jsonify(s).unwrap()))
            .collect();
        assert_eq!(
            rendered,
            [
                "[[],{}]",
                "[[\"likes\"],[]]",
                "[[\"likes\",0],\"a\"]",
                "[[\"User-Agent\"],\"x\"]",
            ]
        );
    }

    #[test]
    fn jsonify_handles_root_scalar() {
        let v: Value = Value::Bool(true);
        let prefix = vec![Token::new("json", TokenType::Bare)];
        let mut ss = Vec::new();
        fill(&mut ss, &prefix, &v).unwrap();
        let rendered: Vec<String> = ss
            .iter()
            .map(|s| statement_to_string(&jsonify(s).unwrap()))
            .collect();
        assert_eq!(rendered, ["[[],true]"]);
    }

    #[test]
    fn jsonify_rejects_non_assignment() {
        let not_assignment = vec![Token::new("json", TokenType::Bare)];
        assert!(jsonify(&not_assignment).is_err());
    }

    #[test]
    fn statement_renders_with_and_without_color() {
        let s = crate::lexer::statement_from_string("json.a = \"x\";");
        assert_eq!(statement_to_string(&s), "json.a = \"x\";");
        let colored = statement_to_color_string(&s);
        // tokens with color get escape codes; punctuation stays plain,
        // so the line still ends with the semicolon
        assert!(colored.contains('\u{1b}'));
        assert!(colored.ends_with(';'));
    }
}
