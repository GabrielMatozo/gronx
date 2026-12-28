//! Streaming flatten: emit gron statements straight from the `serde_json`
//! token stream, without materializing the whole `Value` tree.
//!
//! [`flatten_str`] runs two passes over the input:
//!
//! 1. a validation pass that discards every value ([`IgnoredAny`]) while
//!    enforcing the same depth and array-index limits as the flatten itself;
//! 2. an emit pass that builds the statements.
//!
//! Two passes keep the "no partial output on invalid input" guarantee: nothing
//! is emitted before the whole document is known to be well-formed. The first
//! pass keeps no data, so peak memory is still `O(depth)`.
//!
//! Sorted objects buffer their own entries (a sort needs them all), each value
//! as a [`RawValue`] borrowed from the input, never the whole document.
//!
//! [`IgnoredAny`]: serde::de::IgnoredAny
//! [`RawValue`]: serde_json::value::RawValue

use serde::de::{self, DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::value::RawValue;
use std::fmt;
use std::str::FromStr;

use crate::flatten::{VisitError, MAX_DEPTH};
use crate::token::{Token, TokenType};

/// serde_json's private key for an arbitrary-precision number.
///
/// With the `arbitrary_precision` feature a number is deserialized as a map
/// with this single key whose value is the number's original text. This is
/// how serde_json exposes the lexeme, and it is the only way to keep `1.50`,
/// `-0` and huge integers exactly as written. If serde_json ever renames it,
/// the number tests fail loudly.
const NUMBER_TOKEN: &str = "$serde_json::private::Number";

/// Flattens the first JSON value in `input`, streaming statements to `emit`.
///
/// Trailing content after the first value is ignored, like Go's
/// `json.Decoder`. Statements come out in gron order (or document order when
/// `sort` is false).
///
/// # Errors
///
/// Returns [`VisitError::Flatten`] on invalid JSON or a limit violation, or
/// [`VisitError::Emit`] when the callback fails.
///
/// # Examples
///
/// ```
/// use gronx::stream::flatten_str;
/// use gronx::token::TokenType;
///
/// let mut lines = Vec::new();
/// flatten_str(r#"{"a":1}"#, true, &mut |s: &[gronx::token::Token]| {
///     lines.push(s.iter().map(|t| t.text.clone()).collect::<String>());
///     Ok::<(), ()>(())
/// })
/// .unwrap();
/// assert_eq!(lines, ["json={};", "json.a=1;"]);
/// ```
pub fn flatten_str<F, E>(input: &str, sort: bool, emit: &mut F) -> Result<(), VisitError<E>>
where
    F: FnMut(&[Token]) -> Result<(), E>,
{
    // Pass 1: validate structure and limits, discarding values.
    let mut check = CheckVisitor { depth: 0 };
    serde_json::Deserializer::from_str(input)
        .deserialize_any(&mut check)
        .map_err(|e| VisitError::Flatten(e.to_string()))?;

    // Pass 2: emit. The leading `json` is the root of every path.
    let mut path = vec![Token::new("json", TokenType::Bare)];
    let mut emit_err = None;
    {
        let mut visitor = EmitVisitor {
            path: &mut path,
            depth: 0,
            sort,
            emit,
            emit_err: &mut emit_err,
        };
        let mut de = serde_json::Deserializer::from_str(input);
        if let Err(e) = de.deserialize_any(&mut visitor) {
            return Err(match emit_err {
                Some(err) => VisitError::Emit(err),
                None => VisitError::Flatten(e.to_string()),
            });
        }
    }
    match emit_err {
        Some(err) => Err(VisitError::Emit(err)),
        None => Ok(()),
    }
}

/// First pass: enforce limits over the token stream, keeping nothing.
struct CheckVisitor {
    depth: usize,
}

impl CheckVisitor {
    fn enter<E: de::Error>(&mut self) -> Result<(), E> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(E::custom(format!(
                "maximum flatten depth of {MAX_DEPTH} exceeded"
            )));
        }
        Ok(())
    }
}

impl<'de> Visitor<'de> for &mut CheckVisitor {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any JSON value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<(), E> {
        Ok(())
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<(), M::Error> {
        // An arbitrary-precision number arrives as a one-entry map; it is a
        // scalar, so it must not count as a nesting level.
        let first = map.next_key::<String>()?;
        let Some(key) = first else {
            return Ok(());
        };
        if key == NUMBER_TOKEN {
            let text = map.next_value::<String>()?;
            // Reject forged payloads: a real arbitrary-precision number is a
            // single-entry map whose value is a valid JSON number lexeme.
            serde_json::Number::from_str(&text).map_err(de::Error::custom)?;
            // There must be no sibling fields.
            if map.next_key::<IgnoredAny>()?.is_some() {
                return Err(de::Error::custom(
                    "invalid arbitrary-precision number: unexpected extra field",
                ));
            }
            return Ok(());
        }
        self.enter::<M::Error>()?;
        // Recurse through this visitor (not IgnoredAny) so serde_json's own
        // recursion limit fires here exactly as it will in the emit pass.
        map.next_value_seed(&mut *self)?;
        while let Some(_k) = map.next_key::<IgnoredAny>()? {
            map.next_value_seed(&mut *self)?;
        }
        self.depth -= 1;
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        self.enter::<A::Error>()?;
        let mut index = 0usize;
        while seq.next_element_seed(&mut *self)?.is_some() {
            if index >= crate::ungron::MAX_ARRAY_INDEX {
                return Err(de::Error::custom(format!(
                    "array index {index} exceeds maximum of {}",
                    crate::ungron::MAX_ARRAY_INDEX
                )));
            }
            index += 1;
        }
        self.depth -= 1;
        Ok(())
    }
}

impl<'de> DeserializeSeed<'de> for &mut CheckVisitor {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

/// Second pass: build and emit statements.
struct EmitVisitor<'a, F, E> {
    path: &'a mut Vec<Token>,
    depth: usize,
    sort: bool,
    emit: &'a mut F,
    /// Set when the callback fails; serde errors cannot carry `E`.
    emit_err: &'a mut Option<E>,
}

/// Emits `path = value;` through `emit`, recording a callback failure in
/// `emit_err` (serde errors cannot carry the callback's error type).
fn emit_statement<F, E, Er>(
    path: &mut Vec<Token>,
    emit: &mut F,
    emit_err: &mut Option<E>,
    value: Token,
) -> Result<(), Er>
where
    F: FnMut(&[Token]) -> Result<(), E>,
    Er: de::Error,
{
    path.push(Token::new("=", TokenType::Equals));
    path.push(value);
    path.push(Token::new(";", TokenType::Semi));
    let res = emit(path);
    path.truncate(path.len() - 3);
    match res {
        Ok(()) => Ok(()),
        Err(e) => {
            *emit_err = Some(e);
            Err(Er::custom("emit callback failed"))
        }
    }
}

/// Emits a number from its original text, normalizing like gron.
fn emit_number<F, E, Er>(
    path: &mut Vec<Token>,
    emit: &mut F,
    emit_err: &mut Option<E>,
    text: &str,
) -> Result<(), Er>
where
    F: FnMut(&[Token]) -> Result<(), E>,
    Er: de::Error,
{
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if (c == 'e' || c == 'E') && chars.peek() == Some(&'+') {
            out.push(c);
            chars.next(); // gron drops the '+'
        } else {
            out.push(c);
        }
    }
    emit_statement(path, emit, emit_err, Token::new(out, TokenType::Number))
}

impl<'de, 'a, F, E> DeserializeSeed<'de> for &mut EmitVisitor<'a, F, E>
where
    F: FnMut(&[Token]) -> Result<(), E>,
{
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de, 'a, F, E> Visitor<'de> for &mut EmitVisitor<'a, F, E>
where
    F: FnMut(&[Token]) -> Result<(), E>,
{
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any JSON value")
    }

    fn visit_unit<Er: de::Error>(self) -> Result<(), Er> {
        let path = &mut *self.path;
        let emit = &mut *self.emit;
        let emit_err = &mut *self.emit_err;
        emit_statement(path, emit, emit_err, Token::new("null", TokenType::Null))
    }

    fn visit_bool<Er: de::Error>(self, v: bool) -> Result<(), Er> {
        let path = &mut *self.path;
        let emit = &mut *self.emit;
        let emit_err = &mut *self.emit_err;
        let t = if v {
            Token::new("true", TokenType::True)
        } else {
            Token::new("false", TokenType::False)
        };
        emit_statement(path, emit, emit_err, t)
    }

    fn visit_i64<Er: de::Error>(self, v: i64) -> Result<(), Er> {
        let path = &mut *self.path;
        let emit = &mut *self.emit;
        let emit_err = &mut *self.emit_err;
        emit_statement(
            path,
            emit,
            emit_err,
            Token::new(v.to_string(), TokenType::Number),
        )
    }

    fn visit_u64<Er: de::Error>(self, v: u64) -> Result<(), Er> {
        let path = &mut *self.path;
        let emit = &mut *self.emit;
        let emit_err = &mut *self.emit_err;
        emit_statement(
            path,
            emit,
            emit_err,
            Token::new(v.to_string(), TokenType::Number),
        )
    }

    fn visit_f64<Er: de::Error>(self, v: f64) -> Result<(), Er> {
        // Only reached without `arbitrary_precision`; keep a valid JSON form.
        let path = &mut *self.path;
        let emit = &mut *self.emit;
        let emit_err = &mut *self.emit_err;
        let mut buf = String::new();
        let n = serde_json::Number::from_f64(v).ok_or_else(|| Er::custom("not a JSON number"))?;
        crate::token::write_number(&n, &mut buf);
        emit_statement(path, emit, emit_err, Token::new(buf, TokenType::Number))
    }

    fn visit_str<Er: de::Error>(self, v: &str) -> Result<(), Er> {
        let path = &mut *self.path;
        let emit = &mut *self.emit;
        let emit_err = &mut *self.emit_err;
        let mut quoted = String::with_capacity(v.len() + 2);
        crate::token::write_quoted(v, &mut quoted);
        emit_statement(path, emit, emit_err, Token::new(quoted, TokenType::Str))
    }

    fn visit_string<Er: de::Error>(self, v: String) -> Result<(), Er> {
        let path = &mut *self.path;
        let emit = &mut *self.emit;
        let emit_err = &mut *self.emit_err;
        let mut quoted = String::with_capacity(v.len() + 2);
        crate::token::write_quoted(&v, &mut quoted);
        emit_statement(path, emit, emit_err, Token::new(quoted, TokenType::Str))
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<(), M::Error> {
        let depth = self.depth;
        let sort = self.sort;
        let path = &mut *self.path;
        let emit = &mut *self.emit;
        let emit_err = &mut *self.emit_err;

        // Arbitrary-precision numbers come as a one-entry map; handle them
        // before treating the map as an object.
        let first_key = map.next_key::<String>()?;
        let Some(first_key) = first_key else {
            // Empty object: still a statement, and a level for the path.
            if depth > MAX_DEPTH {
                return Err(de::Error::custom(format!(
                    "maximum flatten depth of {MAX_DEPTH} exceeded"
                )));
            }
            return emit_statement(
                path,
                emit,
                emit_err,
                Token::new("{}", TokenType::EmptyObject),
            );
        };
        if first_key == NUMBER_TOKEN {
            let text = map.next_value::<String>()?;
            // Reject forged payloads: must be a single-entry map with a valid
            // JSON number lexeme. (The check pass also rejects, but the emit
            // pass defends in depth.)
            if serde_json::Number::from_str(&text).is_err() {
                return Err(de::Error::custom("invalid arbitrary-precision number"));
            }
            if map.next_key::<IgnoredAny>()?.is_some() {
                return Err(de::Error::custom(
                    "invalid arbitrary-precision number: unexpected extra field",
                ));
            }
            return emit_number(path, emit, emit_err, &text);
        }

        if depth > MAX_DEPTH {
            return Err(de::Error::custom(format!(
                "maximum flatten depth of {MAX_DEPTH} exceeded"
            )));
        }
        emit_statement(
            path,
            emit,
            emit_err,
            Token::new("{}", TokenType::EmptyObject),
        )?;

        // Buffer this object's entries (values as raw text borrowed from the
        // input), then replay them. A full object is needed anyway to match
        // serde_json's `IndexMap`: a duplicate key keeps its first position
        // and its last value.
        let mut entries: Vec<(String, Box<RawValue>)> =
            vec![(first_key, map.next_value::<Box<RawValue>>()?)];
        while let Some(key) = map.next_key::<String>()? {
            entries.push((key, map.next_value::<Box<RawValue>>()?));
        }
        dedupe_last_wins(&mut entries);
        if sort {
            entries.sort_unstable_by(|a, b| compare_keys(&a.0, &b.0));
        }
        for (key, raw) in entries {
            push_child_path(path, &key);
            let path_len = path.len();
            let mut de = serde_json::Deserializer::from_str(raw.get());
            let mut child = EmitVisitor {
                path: &mut *path,
                depth: depth + 1,
                sort,
                emit: &mut *emit,
                emit_err: &mut *emit_err,
            };
            de.deserialize_any(&mut child)
                .map_err(|e| de::Error::custom(e.to_string()))?;
            path.truncate(path_len - child_tokens(&key));
        }
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let depth = self.depth;
        let sort = self.sort;
        let path = &mut *self.path;
        let emit = &mut *self.emit;
        let emit_err = &mut *self.emit_err;
        if depth > MAX_DEPTH {
            return Err(de::Error::custom(format!(
                "maximum flatten depth of {MAX_DEPTH} exceeded"
            )));
        }
        emit_statement(
            path,
            emit,
            emit_err,
            Token::new("[]", TokenType::EmptyArray),
        )?;
        // The validation pass already enforced MAX_ARRAY_INDEX, so this pass
        // just emits. Push `[index]` before the seed runs so the element emits
        // under its own index, then pop it.
        let mut index = 0usize;
        loop {
            path.push(Token::new("[", TokenType::LBrace));
            path.push(Token::new(index.to_string(), TokenType::NumericKey));
            path.push(Token::new("]", TokenType::RBrace));
            let mut child = EmitVisitor {
                path: &mut *path,
                depth: depth + 1,
                sort,
                emit: &mut *emit,
                emit_err: &mut *emit_err,
            };
            let more = seq.next_element_seed(&mut child)?.is_some();
            path.truncate(path.len() - 3);
            if !more {
                break;
            }
            index += 1;
        }
        Ok(())
    }
}

/// Number of tokens [`push_child_path`] appended for `key`.
fn child_tokens(key: &str) -> usize {
    if crate::identifier::valid_identifier(key) {
        2
    } else {
        3
    }
}

fn push_child_path(path: &mut Vec<Token>, key: &str) {
    if crate::identifier::valid_identifier(key) {
        path.push(Token::new(".", TokenType::Dot));
        path.push(Token::new(key, TokenType::Bare));
    } else {
        path.push(Token::new("[", TokenType::LBrace));
        let mut quoted = String::new();
        crate::token::write_quoted(key, &mut quoted);
        path.push(Token::new(quoted, TokenType::QuotedKey));
        path.push(Token::new("]", TokenType::RBrace));
    }
}

/// Keeps the first position and the last value of each key, like
/// `serde_json`'s `IndexMap` with `preserve_order` (which the legacy path uses).
fn dedupe_last_wins(entries: &mut Vec<(String, Box<RawValue>)>) {
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut out: Vec<(String, Box<RawValue>)> = Vec::with_capacity(entries.len());
    for (key, raw) in entries.drain(..) {
        match seen.get(&key) {
            Some(&i) => out[i].1 = raw,
            None => {
                seen.insert(key.clone(), out.len());
                out.push((key, raw));
            }
        }
    }
    *entries = out;
}

/// gron's key order: bare keys first by text, then quoted keys by quoted text.
fn compare_keys(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let a_bare = crate::identifier::valid_identifier(a);
    let b_bare = crate::identifier::valid_identifier(b);
    match (a_bare, b_bare) {
        (true, true) => a.cmp(b),
        (false, false) => {
            let mut qa = String::new();
            let mut qb = String::new();
            crate::token::write_quoted(a, &mut qa);
            crate::token::write_quoted(b, &mut qb);
            qa.cmp(&qb)
        }
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flatten::statement_to_string;
    use crate::flatten::{visit, Statement};

    fn legacy(input: &str, sort: bool) -> Vec<String> {
        let v: serde_json::Value = serde_json::from_str(input).unwrap();
        let prefix: Statement = vec![Token::new("json", TokenType::Bare)];
        let mut out = Vec::new();
        visit(&v, &prefix, sort, |s| {
            out.push(statement_to_string(s));
            Ok::<(), ()>(())
        })
        .unwrap();
        out
    }

    fn streaming(input: &str, sort: bool) -> Vec<String> {
        let mut out = Vec::new();
        flatten_str(input, sort, &mut |s: &[Token]| {
            out.push(statement_to_string(s));
            Ok::<(), ()>(())
        })
        .unwrap();
        out
    }

    fn same(input: &str) {
        for sort in [true, false] {
            assert_eq!(
                legacy(input, sort),
                streaming(input, sort),
                "input={input} sort={sort}"
            );
        }
    }

    #[test]
    fn matches_legacy_on_shapes() {
        for input in [
            r#"{"a":1}"#,
            r#"{"a":1,"b":{"c":2,"d":[1,2,{"e":null}]}}"#,
            r#"[1,2,3]"#,
            r#"{"":{},"x":[]}"#,
            r#"{"z":1,"a b":2,"a":3,"A":4,"a-b":5,"_x":6,"10":7,"2":8,"1":9}"#,
            r#"{"big":123456789012345678901234567890,"f":1.50,"e":1E5,"nz":-0}"#,
            r#"{"let":1,"class":2,"true":3}"#,
            r#""hello""#,
            r#"42"#,
            r#"null"#,
            r#"[{"a":1},{"a":2}]"#,
            r#"{"s":"line\nbreak \"q\" \\ back","u":"caf\u00e9 \ud83c\udf89"}"#,
            r#"{"caf\u00e9":"na\u00efve","\ud83c\udf89":"party"}"#,
            r#"{"dup":1,"dup":2,"o":{"k":1,"k":3}}"#,
            r#"[[],[[]],{"a":[]},[]]"#,
            r#"{"n":-0.0,"m":1e400,"h":1e-400,"i":18446744073709551616}"#,
            r#"{"esc":"\u0000\u001f\u007f\u2028\u2029"}"#,
        ] {
            same(input);
        }
    }

    #[test]
    fn ignores_trailing_garbage() {
        assert_eq!(
            streaming(r#"{"a":1} garbage"#, true),
            ["json = {};", "json.a = 1;"]
        );
    }

    #[test]
    fn rejects_invalid_json_without_emitting() {
        let mut n = 0;
        let r = flatten_str::<_, ()>("{\"a\":", true, &mut |_| {
            n += 1;
            Ok(())
        });
        assert!(r.is_err());
        assert_eq!(n, 0);
    }

    #[test]
    fn deep_input_fails_before_emitting() {
        // serde_json's recursion limit is hit in the validation pass, so the
        // error surfaces before any statement is emitted (no partial output).
        for n in [511usize, 512, 513, 600] {
            let input = format!("{}{}", "[".repeat(n), "]".repeat(n));
            let mut count = 0;
            let r = flatten_str(&input, true, &mut |_: &[Token]| {
                count += 1;
                Ok::<(), ()>(())
            });
            assert!(r.is_err(), "n={n} should fail");
            assert_eq!(count, 0, "n={n} must not emit before failing");
        }
    }

    #[test]
    fn shallow_nesting_still_works() {
        let input = format!("{}{}", "[".repeat(100), "]".repeat(100));
        let mut count = 0;
        flatten_str(&input, true, &mut |_: &[Token]| {
            count += 1;
            Ok::<(), ()>(())
        })
        .unwrap();
        assert_eq!(count, 100);
    }

    #[test]
    fn forged_arbitrary_precision_number_is_rejected() {
        // The internal serde_json key must not be accepted as a number when the
        // payload is not a real arbitrary-precision number.
        let bad = [
            r#"{"$serde_json::private::Number":"1;\njson.evil = true"}"#,
            r#"{"$serde_json::private::Number":"1x"}"#,
            r#"{"$serde_json::private::Number":"\u001b[31mred"}"#,
            r#"{"$serde_json::private::Number":"1","x":2}"#,
        ];
        for input in bad {
            let mut out = Vec::new();
            let r = flatten_str(input, true, &mut |s: &[Token]| {
                out.push(statement_to_string(s));
                Ok::<(), ()>(())
            });
            assert!(r.is_err(), "forged payload should be rejected: {input}");
            // For the "extra field" case the validation pass may accept structure
            // but emit must reject; ensure we never emit the forged number.
            assert!(
                !out.iter()
                    .any(|l| l.contains("json.evil") || l.starts_with("json = 1x")),
                "must not emit forged output for {input}: {out:?}"
            );
        }
    }
}
