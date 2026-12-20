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

#[cfg(feature = "regex")]
use regex::Regex;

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
    /// # Errors
    ///
    /// Returns an error on an empty query or an unclosed `[`.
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
                segments.push(QuerySeg::Wild);
                i += 2;
                continue;
            }
            if input[i..].starts_with('.') {
                i += 1;
                continue;
            }
            if bytes[i] == b'[' {
                let rel = input[i + 1..]
                    .find(']')
                    .ok_or_else(|| format!("unclosed '[' in path query '{input}'"))?;
                let inner = input[i + 1..i + 1 + rel].trim();
                if !inner.is_empty() && inner.bytes().all(|c| c.is_ascii_digit()) {
                    let idx: usize = inner.parse().map_err(|_| {
                        format!("invalid array index '{inner}' in path query '{input}'")
                    })?;
                    segments.push(QuerySeg::Exact(PathSeg::Index(idx)));
                } else {
                    segments.push(QuerySeg::Exact(PathSeg::Key(unquote(inner))));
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
                segments.push(QuerySeg::Exact(PathSeg::Key(word.to_string())));
            }
        }

        if segments.is_empty() {
            return Err(format!("empty path query '{input}'"));
        }
        Ok(PathQuery { segments })
    }
}

/// Strips surrounding quotes from a quoted key (e.g. `"User-Agent"` → `User-Agent`).
fn unquote(s: &str) -> String {
    if s.starts_with('"') {
        serde_json::from_str::<String>(s).unwrap_or_else(|_| s.to_string())
    } else {
        s.to_string()
    }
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
                            segs.push(PathSeg::Index(next.text.parse().unwrap_or(0)));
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
fn match_prefix(q: &[QuerySeg], path: &[PathSeg]) -> bool {
    match q.split_first() {
        None => true, // query fully consumed → prefix matched
        Some((seg, rest)) => match seg {
            QuerySeg::Wild => {
                // match zero more path levels, or consume one and keep trying
                match_prefix(rest, path) || (!path.is_empty() && match_prefix(q, &path[1..]))
            }
            QuerySeg::Exact(e) => {
                if path.first() == Some(e) {
                    match_prefix(rest, &path[1..])
                } else {
                    false
                }
            }
        },
    }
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

    /// Returns true if this statement should be kept.
    #[must_use]
    pub fn matches(&self, s: &[Token]) -> bool {
        if let Some(q) = &self.path {
            let segs = statement_segments(s);
            if !match_prefix(&q.segments, &segs) {
                return false;
            }
        }
        if let Some(f) = &self.fixed {
            if let Some(v) = statement_value(s) {
                if !v.contains(f.as_str()) {
                    return false;
                }
            } else {
                return false;
            }
        }
        #[cfg(feature = "regex")]
        if let Some(re) = &self.regex {
            if let Some(v) = statement_value(s) {
                if !re.is_match(v) {
                    return false;
                }
            } else {
                return false;
            }
        }
        true
    }

    /// Returns true if this statement should be kept in stream mode.
    ///
    /// In stream mode, each JSON object is wrapped in `json[i]` (e.g. `json[0].a`).
    /// This method skips the leading array index when matching path queries,
    /// so `.a` matches `json[0].a`, `json[1].a`, etc.
    #[must_use]
    pub fn matches_stream(&self, s: &[Token]) -> bool {
        if let Some(q) = &self.path {
            let mut segs = statement_segments(s);
            // In stream mode, skip the leading array index (json[0], json[1], ...)
            if !segs.is_empty() && matches!(segs[0], PathSeg::Index(_)) {
                segs.remove(0);
            }
            if !match_prefix(&q.segments, &segs) {
                return false;
            }
        }
        if let Some(f) = &self.fixed {
            if let Some(v) = statement_value(s) {
                if !v.contains(f.as_str()) {
                    return false;
                }
            } else {
                return false;
            }
        }
        #[cfg(feature = "regex")]
        if let Some(re) = &self.regex {
            if let Some(v) = statement_value(s) {
                if !re.is_match(v) {
                    return false;
                }
            } else {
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

/// Returns the raw value text of a statement (the value token before `;`).
fn statement_value(s: &[Token]) -> Option<&str> {
    s.iter()
        .rev()
        .find(|t| t.is_value())
        .map(|t| t.text.as_str())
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
}
