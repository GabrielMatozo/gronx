//! Path-query and value filtering for gron output.
//!
//! Two orthogonal, composable filters, inspired by `fastgron -p` and
//! `fastgron -F` / `Gronify search`:
//!
//! - **Path queries** (`-p`/`--path`): keep only the subtree at a given path,
//!   e.g. `.user.name`, `.items[0].id`, or `..` for "match anywhere". A `..`
//!   segment matches any number (including zero) of path levels.
//! - **Value filters** (`-F` fixed string, `-E` regular expression): keep only
//!   statements whose value contains / matches the pattern.
//!
//! The `-E`/`--regex` filter requires the `regex` feature. Without it, only
//! `-F`/`--filter` (fixed string) and `-p`/`--path` are available.

use crate::flatten::Statement;
use crate::token::{Token, TokenType};
use crate::GronxError;
use std::borrow::Cow;

#[cfg(feature = "regex")]
use regex::Regex;

/// Maximum number of segments a path query may contain, so a pathological
/// query cannot blow up matching time or memory.
const MAX_QUERY_SEGMENTS: usize = 4096;

/// One concrete path segment (a key or an array index).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathSeg {
    /// An object key (bare or quoted), stored unquoted.
    Key(String),
    /// An array index.
    Index(usize),
}

/// A path-query segment: either an exact key/index or a `..` wildcard.
#[derive(Debug, Clone)]
enum QuerySeg {
    Exact(PathSeg),
    Wild,
}

/// A parsed path query (`.user.name`, `.items[0].id`, `..user..name`, …).
#[derive(Debug, Clone)]
pub struct PathQuery {
    segments: Vec<QuerySeg>,
}

impl PathQuery {
    /// Parses a path query string into segments.
    ///
    /// `"."` (the root) is accepted and matches every statement; `""` is not.
    ///
    /// # Errors
    ///
    /// Returns an error on an empty query, an unclosed `[`, a malformed quoted
    /// key, or more than 4096 segments.
    pub fn parse(input: &str) -> Result<Self, String> {
        let bytes = input.as_bytes();
        let mut segments = Vec::new();
        let mut i = 0;
        let n = bytes.len();

        // skip a single leading `.` (but not the `..` recursive marker)
        if input.starts_with('.') && !input.starts_with("..") {
            i = 1;
        }

        while i < n {
            if input[i..].starts_with("..") {
                push_seg(&mut segments, QuerySeg::Wild, input)?;
                i += 2;
                continue;
            }
            if input[i..].starts_with('.') {
                i += 1;
                continue;
            }
            if bytes[i] == b'[' {
                let rel = bracket_end(&input[i + 1..])
                    .ok_or_else(|| format!("unclosed '[' in path query '{input}'"))?;
                let inner = input[i + 1..i + 1 + rel].trim();
                if !inner.is_empty() && inner.bytes().all(|c| c.is_ascii_digit()) {
                    let idx: usize = inner.parse().map_err(|_| {
                        format!("invalid array index '{inner}' in path query '{input}'")
                    })?;
                    if idx >= crate::ungron::MAX_ARRAY_INDEX {
                        return Err(format!(
                            "array index {idx} is too large (maximum is {}) in path query '{input}'",
                            crate::ungron::MAX_ARRAY_INDEX
                        ));
                    }
                    push_seg(&mut segments, QuerySeg::Exact(PathSeg::Index(idx)), input)?;
                } else {
                    // A quoted key must be a valid JSON string; a bare word is
                    // taken verbatim.
                    let key = if inner.starts_with('"') {
                        if inner.len() < 2 || !inner.ends_with('"') {
                            return Err(format!(
                                "invalid quoted key '{inner}' in path query '{input}'"
                            ));
                        }
                        serde_json::from_str::<String>(inner).map_err(|e| {
                            format!("invalid quoted key '{inner}' in path query '{input}': {e}")
                        })?
                    } else {
                        inner.to_string()
                    };
                    push_seg(&mut segments, QuerySeg::Exact(PathSeg::Key(key)), input)?;
                }
                i = i + rel + 2; // past the closing ']'
                continue;
            }
            // bare word until '.' or '['
            let start = i;
            while i < n && bytes[i] != b'.' && bytes[i] != b'[' {
                i += 1;
            }
            let word = &input[start..i];
            if !word.is_empty() {
                push_seg(
                    &mut segments,
                    QuerySeg::Exact(PathSeg::Key(word.to_string())),
                    input,
                )?;
            }
        }

        if segments.is_empty() {
            // "." means the root: an empty query matches every statement.
            if input == "." {
                return Ok(PathQuery { segments });
            }
            return Err(format!("empty path query '{input}'"));
        }
        Ok(PathQuery { segments })
    }
}

/// Pushes a segment, enforcing the `MAX_QUERY_SEGMENTS` cap with a clear error.
fn push_seg(segments: &mut Vec<QuerySeg>, seg: QuerySeg, input: &str) -> Result<(), String> {
    if segments.len() >= MAX_QUERY_SEGMENTS {
        return Err(format!(
            "path query '{input}' exceeds {MAX_QUERY_SEGMENTS} segments"
        ));
    }
    segments.push(seg);
    Ok(())
}

/// Strips surrounding quotes from a quoted key (e.g. `"User-Agent"` → `User-Agent`).
fn unquote(s: &str) -> String {
    if s.starts_with('"') {
        serde_json::from_str::<String>(s).unwrap_or_else(|_| s.to_string())
    } else {
        s.to_string()
    }
}

/// Returns the byte offset of the `]` that closes a `[` group whose inner
/// text starts at the beginning of `s`, skipping `]` inside a JSON string.
///
/// gron emits `json["a]b"]` for a key containing `]`, so a plain search for
/// the first `]` would split the key.
fn bracket_end(s: &str) -> Option<usize> {
    let mut in_string = false;
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
        } else if c == ']' {
            return Some(i);
        }
    }
    None
}

/// Extracts the path segments of a statement, ignoring the leading `json`
/// bare token (or a leading `.`), stopping at the `=` sign.
#[must_use]
pub fn statement_segments(s: &[Token]) -> Vec<PathSeg> {
    let mut i = 0;
    if s.first()
        .is_some_and(|t| t.typ == TokenType::Bare && t.text == "json")
    {
        i = 1;
    }
    let mut segs = Vec::new();
    let len = s.len();
    while i < len && s[i].typ != TokenType::Equals {
        match s[i].typ {
            TokenType::Dot => {
                if let Some(next) = s.get(i + 1) {
                    if next.typ == TokenType::Bare {
                        segs.push(PathSeg::Key(next.text.clone()));
                        i += 2;
                        continue;
                    }
                }
                i += 1;
            }
            TokenType::LBrace => {
                if let Some(next) = s.get(i + 1) {
                    match next.typ {
                        TokenType::NumericKey => {
                            segs.push(PathSeg::Index(next.text.parse().unwrap_or(usize::MAX)));
                            i += 3;
                            continue;
                        }
                        TokenType::QuotedKey => {
                            segs.push(PathSeg::Key(unquote(&next.text)));
                            i += 3;
                            continue;
                        }
                        _ => {}
                    }
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    segs
}

/// Returns true if the query matches the *prefix* of `path` (so the whole
/// subtree under the queried path is kept). `..` matches zero or more levels.
///
/// Iterative DP: a recursive matcher overflows the stack on long wildcard
/// queries (e.g. 50k `..` segments). `dp[j]` = "query[0..] matches path[j..]",
/// filled bottom-up so each step only reads the next cell.
fn match_prefix(q: &[QuerySeg], path: &[PathSeg]) -> bool {
    if q.is_empty() {
        return true;
    }
    // Two-row DP: prev = dp for rest of query, cur = dp for current query segment.
    // prev[j] = "q[i+1..] matches path[j..]"
    // cur[j]  = "q[i..]   matches path[j..]"
    let mut prev = vec![true; path.len() + 1]; // empty tail matches anything
    let mut cur = vec![false; path.len() + 1];
    for seg in q.iter().rev() {
        // Empty remaining path for this segment: Wild matches if rest matches empty.
        cur[path.len()] = matches!(seg, QuerySeg::Wild) && prev[path.len()];
        // Compute cur from prev. Iterate right-to-left so cur[j+1] (same row) is ready.
        for j in (0..path.len()).rev() {
            cur[j] = match seg {
                QuerySeg::Wild => prev[j] || cur[j + 1], // skip level, or consume one
                QuerySeg::Exact(e) => path[j] == *e && prev[j + 1],
            };
        }
        // Swap for next iteration.
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[0]
}

/// Filters a batch of statements in place by path, fixed string and regex.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    path: Option<PathQuery>,
    fixed: Option<String>,
    #[cfg(feature = "regex")]
    regex: Option<Regex>,
    #[cfg(not(feature = "regex"))]
    regex: Option<()>,
}

impl Filter {
    /// Builds a filter from the optional `-p`, `-F` and `-E` values.
    ///
    /// # Errors
    ///
    /// Returns an error if the path query is malformed or the regex does not
    /// compile.
    pub fn try_new(
        path: Option<&str>,
        fixed: Option<&str>,
        regex: Option<&str>,
    ) -> Result<Self, GronxError> {
        let path = match path {
            Some(p) => Some(PathQuery::parse(p).map_err(|e| {
                GronxError::new(
                    crate::EXIT_FORM_STATEMENTS,
                    format!("invalid path query: {e}"),
                )
            })?),
            None => None,
        };
        let fixed = fixed.map(str::to_string);
        #[cfg(feature = "regex")]
        let regex = match regex {
            Some(r) => Some(Regex::new(r).map_err(|e| {
                GronxError::new(crate::EXIT_FORM_STATEMENTS, format!("invalid regex: {e}"))
            })?),
            None => None,
        };
        #[cfg(not(feature = "regex"))]
        let regex = match regex {
            Some(_) => {
                return Err(GronxError::new(
                    crate::EXIT_FORM_STATEMENTS,
                    "regex filter requires regex support (compile with --features regex)",
                ));
            }
            None => None,
        };
        Ok(Filter { path, fixed, regex })
    }

    /// Returns true if no filter is configured.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.path.is_none() && self.fixed.is_none() && self.regex.is_none()
    }

    /// Returns true if a path filter is configured.
    #[must_use]
    pub fn path_is_set(&self) -> bool {
        self.path.is_some()
    }

    /// Checks only the value filters (fixed / regex) against a raw value.
    #[must_use]
    pub fn value_matches(&self, value: &str) -> bool {
        if let Some(f) = &self.fixed {
            if !value.contains(f.as_str()) {
                return false;
            }
        }
        #[cfg(feature = "regex")]
        if let Some(re) = &self.regex {
            if !re.is_match(value) {
                return false;
            }
        }
        true
    }

    /// Returns true if this statement's path matches the configured path query.
    ///
    /// A statement with no path filter always matches. Exposed so callers can
    /// apply the path part alone (e.g. the `--values` reader).
    #[must_use]
    pub fn path_matches(&self, s: &[Token]) -> bool {
        match &self.path {
            Some(q) => match_prefix(&q.segments, &statement_segments(s)),
            None => true,
        }
    }

    /// Returns true if this statement should be kept.
    #[must_use]
    pub fn matches(&self, s: &[Token]) -> bool {
        if !self.path_matches(s) {
            return false;
        }
        self.value_passes(s)
    }

    /// Returns true if this statement should be kept in stream mode.
    ///
    /// In stream mode, each JSON object is wrapped in `json[i]` (e.g. `json[0].a`).
    /// The leading synthetic index is skipped when matching, so `.a` matches
    /// `json[0].a`; a query that includes the index (`.[0].a`) matches too.
    #[must_use]
    pub fn matches_stream(&self, s: &[Token]) -> bool {
        if let Some(q) = &self.path {
            let segs = statement_segments(s);
            // Match the full path, or the path without the leading synthetic
            // stream index. Slices avoid cloning the path for every statement.
            let matched = match_prefix(&q.segments, &segs)
                || (!segs.is_empty()
                    && matches!(segs[0], PathSeg::Index(_))
                    && match_prefix(&q.segments, &segs[1..]));
            if !matched {
                return false;
            }
        }
        self.value_passes(s)
    }

    /// Applies the `-F`/`-E` value filters to a statement's value.
    ///
    /// String values are matched after JSON decoding, so `"ada"` matches a
    /// raw `"\"ada\""` value without the quotes getting in the way.
    fn value_passes(&self, s: &[Token]) -> bool {
        let Some(value) = decoded_value(s) else {
            return false;
        };
        if let Some(f) = &self.fixed {
            if !value.contains(f.as_str()) {
                return false;
            }
        }
        #[cfg(feature = "regex")]
        if let Some(re) = &self.regex {
            if !re.is_match(value.as_ref()) {
                return false;
            }
        }
        true
    }

    /// Retains in place only the statements that match.
    pub fn apply(&self, ss: &mut Vec<Statement>) {
        if self.is_empty() {
            return;
        }
        ss.retain(|s| self.matches(s));
    }

    /// Retains in place only the statements that match (stream mode).
    pub fn apply_stream(&self, ss: &mut Vec<Statement>) {
        if self.is_empty() {
            return;
        }
        ss.retain(|s| self.matches_stream(s));
    }
}

/// Returns the statement's value with string values JSON-decoded.
///
/// `"ada"` becomes `ada`, numbers/bools/null stay as written. `None` when the
/// statement carries no value token (e.g. a bare `json = ;` fragment).
#[must_use]
pub fn decoded_value(s: &[Token]) -> Option<Cow<'_, str>> {
    let t = s.iter().rev().find(|t| t.is_value())?;
    if t.typ == TokenType::Str {
        match serde_json::from_str::<String>(&t.text) {
            Ok(decoded) => Some(Cow::Owned(decoded)),
            Err(_) => Some(Cow::Borrowed(&t.text)),
        }
    } else {
        Some(Cow::Borrowed(&t.text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::statement_from_string;

    fn match_path(query: &str, stmt: &str) -> bool {
        let q = PathQuery::parse(query).unwrap();
        let s = statement_from_string(stmt);
        match_prefix(&q.segments, &statement_segments(&s))
    }

    #[test]
    fn parses_simple_bare_path() {
        assert_eq!(
            statement_segments(&statement_from_string("json.user.name = 1;")),
            vec![PathSeg::Key("user".into()), PathSeg::Key("name".into()),]
        );
    }

    #[test]
    fn parses_index_and_quoted_key() {
        let s = statement_from_string(r"json.items[0].id = 1;");
        assert_eq!(
            statement_segments(&s),
            vec![
                PathSeg::Key("items".into()),
                PathSeg::Index(0),
                PathSeg::Key("id".into()),
            ]
        );
        let s2 = statement_from_string(r#"json["User-Agent"] = "x";"#);
        assert_eq!(
            statement_segments(&s2),
            vec![PathSeg::Key("User-Agent".into())]
        );
    }

    #[test]
    fn parses_leading_dot_statement() {
        let s = statement_from_string(".foo = 1;");
        assert_eq!(statement_segments(&s), vec![PathSeg::Key("foo".into())]);
    }

    #[test]
    fn matches_exact_and_subtree_prefix() {
        assert!(match_path(".user.name", "json.user.name = 1;"));
        assert!(match_path(".user.name", "json.user.name.age = 1;"));
        assert!(!match_path(".user.name", "json.user = 1;"));
        assert!(!match_path(".user.name", "json.other = 1;"));
    }

    #[test]
    fn matches_array_index() {
        assert!(match_path(".items[0]", "json.items[0] = 1;"));
        assert!(match_path(".items[0]", "json.items[0].id = 1;"));
        assert!(!match_path(".items[1]", "json.items[0] = 1;"));
    }

    #[test]
    fn matches_recursive_wildcard() {
        assert!(match_path("..", "json.a.b.c = 1;"));
        assert!(match_path("..name", "json.a.b.name = 1;"));
        assert!(match_path("..name", "json.name = 1;"));
        assert!(!match_path("..name", "json.a.b = 1;"));
    }

    #[test]
    fn filter_combines_path_and_fixed() {
        let f = Filter::try_new(Some(".user"), Some("ada"), None).unwrap();
        assert!(f.matches(&statement_from_string("json.user.name = \"ada\";")));
        assert!(!f.matches(&statement_from_string("json.user.name = \"bob\";")));
        assert!(!f.matches(&statement_from_string("json.other.name = \"ada\";")));
    }

    #[test]
    #[cfg(feature = "regex")]
    fn filter_regex_on_value() {
        let f = Filter::try_new(None, None, Some(r"^[0-9]+$")).unwrap();
        assert!(f.matches(&statement_from_string("json.n = 12345;")));
        assert!(!f.matches(&statement_from_string("json.n = 12a45;")));
    }

    #[test]
    #[cfg(feature = "regex")]
    fn invalid_regex_is_error() {
        assert!(Filter::try_new(None, None, Some("([")).is_err());
    }

    #[test]
    fn invalid_path_is_error() {
        assert!(Filter::try_new(Some("[unclosed"), None, None).is_err());
        assert!(Filter::try_new(Some(""), None, None).is_err());
    }

    #[test]
    fn empty_filter_is_noop() {
        let f = Filter::default();
        assert!(f.is_empty());
        assert!(f.matches(&statement_from_string("json.a = 1;")));
    }

    #[test]
    fn value_filter_drops_value_less_statements() {
        // A path-only statement `json = {};` has no scalar value → dropped by -F
        let f = Filter::try_new(None, Some("ada"), None).unwrap();
        assert!(!f.matches(&statement_from_string("json = {};")));
    }

    #[test]
    fn root_dot_matches_everything() {
        let q = PathQuery::parse(".").unwrap();
        assert!(match_prefix(&q.segments, &[]));
        assert!(match_prefix(
            &q.segments,
            &[PathSeg::Key("a".into()), PathSeg::Index(0)]
        ));
        assert!(PathQuery::parse("").is_err());
    }

    #[test]
    fn unclosed_or_malformed_brackets_are_errors() {
        assert!(PathQuery::parse("[unclosed").is_err());
        assert!(PathQuery::parse("[\"a]").is_err()); // unterminated quoted key
        assert!(PathQuery::parse("[\"a\"x]").is_err()); // trailing junk inside quotes
        assert!(PathQuery::parse("[\"a\"]").is_ok());
        assert!(PathQuery::parse(".items[0]").is_ok());
    }

    #[test]
    fn quoted_key_with_bracket_is_parsed() {
        // gron emits json["a]b"] for this key, so the query must parse too.
        let q = PathQuery::parse("[\"a]b\"]").expect("quoted key with ] must parse");
        let s = statement_from_string("json[\"a]b\"] = 1;");
        assert!(match_prefix(&q.segments, &statement_segments(&s)));
    }

    #[test]
    fn overflowing_statement_index_never_matches_zero() {
        // A numeric key too large for usize must not collapse to Index(0).
        let s = statement_from_string("json[99999999999999999999] = 1;");
        let segs = statement_segments(&s);
        assert_eq!(segs, vec![PathSeg::Index(usize::MAX)]);
        let q = PathQuery::parse(".[0]").unwrap();
        assert!(!match_prefix(&q.segments, &segs));
    }

    #[test]
    fn many_wildcards_do_not_overflow_stack() {
        // 50k `..` segments: a recursive matcher would blow the stack here.
        let q: Vec<QuerySeg> = vec![QuerySeg::Wild; 50_000];
        let path = vec![PathSeg::Key("a".into()), PathSeg::Index(2)];
        assert!(match_prefix(&q, &path));
        let path: Vec<PathSeg> = (0..10_000).map(PathSeg::Index).collect();
        assert!(match_prefix(&q, &path));
    }

    #[test]
    fn dp_matches_recursive_reference() {
        // Reference recursive matcher, kept tiny and obviously correct.
        fn rec(q: &[QuerySeg], path: &[PathSeg]) -> bool {
            match q.split_first() {
                None => true,
                Some((seg, rest)) => match seg {
                    QuerySeg::Wild => rec(rest, path) || (!path.is_empty() && rec(q, &path[1..])),
                    QuerySeg::Exact(e) => path.first() == Some(e) && rec(rest, &path[1..]),
                },
            }
        }
        let cases: Vec<(Vec<QuerySeg>, Vec<PathSeg>)> = vec![
            (vec![], vec![]),
            (vec![], vec![PathSeg::Key("a".into())]),
            (vec![QuerySeg::Exact(PathSeg::Key("a".into()))], vec![]),
            (
                vec![QuerySeg::Exact(PathSeg::Key("a".into()))],
                vec![PathSeg::Key("a".into())],
            ),
            (
                vec![QuerySeg::Exact(PathSeg::Index(1))],
                vec![PathSeg::Index(1), PathSeg::Key("x".into())],
            ),
            (vec![QuerySeg::Wild], vec![]),
            (
                vec![QuerySeg::Wild, QuerySeg::Wild],
                vec![PathSeg::Index(0)],
            ),
            (
                vec![QuerySeg::Wild, QuerySeg::Exact(PathSeg::Key("a".into()))],
                vec![PathSeg::Key("b".into()), PathSeg::Key("a".into())],
            ),
            (
                vec![QuerySeg::Exact(PathSeg::Key("a".into())), QuerySeg::Wild],
                vec![PathSeg::Key("a".into()), PathSeg::Index(3)],
            ),
        ];
        for (q, path) in cases {
            assert_eq!(match_prefix(&q, &path), rec(&q, &path), "{q:?} vs {path:?}");
        }
    }

    #[test]
    fn stream_mode_accepts_index_and_index_less_queries() {
        let f = Filter::try_new(Some(".a"), None, None).unwrap();
        assert!(f.matches_stream(&statement_from_string("json[0].a = 1;")));
        let f = Filter::try_new(Some(".[0].a"), None, None).unwrap();
        assert!(f.matches_stream(&statement_from_string("json[0].a = 1;")));
        assert!(!f.matches_stream(&statement_from_string("json[1].a = 1;")));
    }

    #[test]
    fn path_matches_helper() {
        let f = Filter::try_new(Some(".user.name"), None, None).unwrap();
        assert!(f.path_matches(&statement_from_string("json.user.name = 1;")));
        assert!(!f.path_matches(&statement_from_string("json.other = 1;")));
    }

    #[test]
    #[cfg(feature = "regex")]
    fn regex_matches_decoded_string_values() {
        let f = Filter::try_new(None, None, Some(r"^Leeds$")).unwrap();
        assert!(f.matches(&statement_from_string("json.city = \"Leeds\";")));
        assert!(!f.matches(&statement_from_string("json.city = \"London\";")));
    }

    #[test]
    fn fixed_filter_matches_decoded_string_values() {
        let f = Filter::try_new(None, Some("Leeds"), None).unwrap();
        assert!(f.matches(&statement_from_string("json.city = \"Leeds\";")));
    }
}
