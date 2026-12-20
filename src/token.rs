//! Tokens that make up a gron-format statement.
//!
//! A statement is a sequence of tokens. For example:
//! `json.city = "Leeds";` becomes the tokens
//! `json` (bare) + `.` (dot) + `city` (bare) + `=` (equals) + `"Leeds"` (string) + `;` (semi).
//!
//! Statements are stored as tokens to make sorting more efficient and so the
//! same type can easily be used when gronning and ungronning (like the original).

use serde_json::Value;
use std::fmt::Write as _;

/// ANSI color codes used in output (approximation of the original gron's
/// scheme, which uses `github.com/fatih/color`).
pub mod colors {
    /// bare key: bold blue
    pub const BARE: &str = "1;34";
    /// numeric key / number: red
    pub const NUM: &str = "31";
    /// quoted key / string: yellow
    pub const STR: &str = "33";
    /// `[` `]` `{}` `[]`: magenta
    pub const BRACE: &str = "35";
    /// true / false / null: cyan
    pub const BOOL: &str = "36";
}

/// The type of a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenType {
    /// An unquoted key; like `foo` in `json.foo = 1;`
    Bare,
    /// A numeric key; like `2` in `json[2] = "foo";`
    NumericKey,
    /// A quoted key; like `"foo bar"` in `json["foo bar"] = 2;`
    QuotedKey,
    /// A dot `.`
    Dot,
    /// A left bracket `[`
    LBrace,
    /// A right bracket `]`
    RBrace,
    /// An equals sign `=`
    Equals,
    /// A semicolon `;`
    Semi,
    /// A comma `,`
    Comma,
    /// A string value (already quoted and escaped)
    Str,
    /// A numeric value
    Number,
    /// `true`
    True,
    /// `false`
    False,
    /// `null`
    Null,
    /// An empty array `[]`
    EmptyArray,
    /// An empty object `{}`
    EmptyObject,
    /// An ignored token (from `--` lines added by `grep -A` and friends)
    Ignored,
    /// An error token (lexical failure)
    Error,
}

/// A chunk of text from a statement with a type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub text: String,
    pub typ: TokenType,
}

impl Token {
    /// Creates a new token from text and a type.
    ///
    /// # Examples
    ///
    /// ```
    /// use gronx::token::{Token, TokenType};
    ///
    /// let t = Token::new("foo", TokenType::Bare);
    /// assert_eq!(t.text, "foo");
    /// assert_eq!(t.typ, TokenType::Bare);
    /// ```
    pub fn new(text: impl Into<String>, typ: TokenType) -> Self {
        Token {
            text: text.into(),
            typ,
        }
    }

    /// Returns true if the token is a valid value type.
    #[must_use]
    pub fn is_value(&self) -> bool {
        matches!(
            self.typ,
            TokenType::Str
                | TokenType::Number
                | TokenType::True
                | TokenType::False
                | TokenType::Null
                | TokenType::EmptyArray
                | TokenType::EmptyObject
        )
    }

    /// Returns true if the token is a punctuation type.
    #[must_use]
    pub fn is_punct(&self) -> bool {
        matches!(
            self.typ,
            TokenType::Dot
                | TokenType::LBrace
                | TokenType::RBrace
                | TokenType::Equals
                | TokenType::Semi
                | TokenType::Comma
        )
    }

    /// ANSI color sequence for the token, or `None` if it has no color.
    #[must_use]
    pub fn color_code(&self) -> Option<&'static str> {
        match self.typ {
            TokenType::Bare => Some(colors::BARE),
            TokenType::NumericKey | TokenType::Number => Some(colors::NUM),
            TokenType::QuotedKey | TokenType::Str => Some(colors::STR),
            TokenType::LBrace
            | TokenType::RBrace
            | TokenType::EmptyArray
            | TokenType::EmptyObject => Some(colors::BRACE),
            TokenType::True | TokenType::False | TokenType::Null => Some(colors::BOOL),
            _ => None,
        }
    }

    /// The formatted (uncolored) version of the token text.
    ///
    /// The `=` token gets a space on each side, just like the original gron.
    ///
    /// # Examples
    ///
    /// ```
    /// use gronx::token::{Token, TokenType};
    ///
    /// assert_eq!(Token::new("=", TokenType::Equals).format(), " = ");
    /// assert_eq!(Token::new(".", TokenType::Dot).format(), ".");
    /// ```
    #[must_use]
    pub fn format(&self) -> String {
        if self.typ == TokenType::Equals {
            format!(" {} ", self.text)
        } else {
            self.text.clone()
        }
    }

    /// The colored (ANSI-escaped) formatted version of the token text.
    #[must_use]
    pub fn format_color(&self) -> String {
        let text = self.format();
        match self.color_code() {
            Some(code) => format!("\u{1b}[{code}m{text}\u{1b}[0m"),
            None => text,
        }
    }
}

/// Takes any valid JSON value and returns a value token to represent it.
///
/// Non-empty objects and arrays are represented by their empty form (`{}`
/// / `[]`), exactly like the original: the recursion emits their children as
/// separate statements.
#[must_use]
pub fn value_token_from_value(v: &Value) -> Token {
    match v {
        Value::Object(_) => Token::new("{}", TokenType::EmptyObject),
        Value::Array(_) => Token::new("[]", TokenType::EmptyArray),
        Value::Number(n) => Token::new(number_to_string(n), TokenType::Number),
        Value::String(s) => Token::new(quote_string(s), TokenType::Str),
        Value::Bool(true) => Token::new("true", TokenType::True),
        Value::Bool(false) => Token::new("false", TokenType::False),
        Value::Null => Token::new("null", TokenType::Null),
    }
}

/// Converts a `serde_json::Number` into its textual representation.
///
/// With the `arbitrary_precision` feature `serde_json` preserves the original
/// number lexeme, except that it normalizes positive exponents to the `e+...`
/// form (e.g. `1e5` becomes `1e+5`). The original gron (Go `json.Number`)
/// keeps the raw text, so we drop the `+` right after `e`/`E` to stay close
/// to it.
#[must_use]
pub fn number_to_string(n: &serde_json::Number) -> String {
    let mut out = String::new();
    write_number(n, &mut out);
    out
}

/// Appends the textual representation of a `serde_json::Number` to `out`
/// without allocating an intermediate string.
///
/// Same normalization as [`number_to_string`]: the `+` after a positive
/// exponent is dropped to stay close to Go's raw `json.Number` lexeme.
pub fn write_number(n: &serde_json::Number, out: &mut String) {
    let mut chars = n.as_str().chars().peekable();
    while let Some(c) = chars.next() {
        if (c == 'e' || c == 'E') && chars.peek() == Some(&'+') {
            out.push(c);
            chars.next(); // discard the '+'
        } else {
            out.push(c);
        }
    }
}

/// Quotes and escapes a string for use in gron output.
///
/// Same behavior as the original's `quoteString`: escapes `\`, `"`, the
/// common control characters (`\b \f \n \r \t`), the `\u2028`/`\u2029`
/// separators (invalid in JavaScript strings) and any other control
/// character as `\u00XX`.
///
/// # Examples
///
/// ```
/// use gronx::token::quote_string;
///
/// assert_eq!(quote_string("plain"), "\"plain\"");
/// assert_eq!(quote_string("say \"hi\""), "\"say \\\"hi\\\"\"");
/// assert_eq!(quote_string("line\nbreak"), "\"line\\nbreak\"");
/// ```
#[must_use]
pub fn quote_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    write_quoted(s, &mut out);
    out
}

/// Appends `s` quoted and escaped to `out`, without allocating a new string.
///
/// Uses the same escaping as [`quote_string`].
pub fn write_quoted(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            // Any other control rune is escaped as \u00XX (like the original)
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04X}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_string_escapes_special_chars() {
        assert_eq!(quote_string("has \"quotes\""), "\"has \\\"quotes\\\"\"");
        assert_eq!(quote_string("back\\slash"), "\"back\\\\slash\"");
        assert_eq!(quote_string("line\nbreak"), "\"line\\nbreak\"");
        assert_eq!(quote_string("tab\there"), "\"tab\\there\"");
        assert_eq!(quote_string("carriage\rreturn"), "\"carriage\\rreturn\"");
        assert_eq!(quote_string("backsp\u{0008}ace"), "\"backsp\\bace\"");
        assert_eq!(quote_string("fe\u{000C}ed"), "\"fe\\fed\"");
        assert_eq!(quote_string("sep\u{2028}"), "\"sep\\u2028\"");
        assert_eq!(quote_string("\u{2029}sep"), "\"\\u2029sep\"");
        assert_eq!(quote_string("ctrl\u{0001}char"), "\"ctrl\\u0001char\"");
        assert_eq!(quote_string("del\u{007f}"), "\"del\\u007F\"");
    }

    #[test]
    fn quote_string_keeps_unicode_and_emoji_raw() {
        assert_eq!(quote_string("hello world 🌍"), "\"hello world 🌍\"");
        assert_eq!(quote_string("snowman ☃"), "\"snowman ☃\"");
    }

    #[test]
    fn number_to_string_preserves_lexeme() {
        for (raw, expected) in [
            ("1e5", "1e5"),
            ("1E5", "1e5"), // serde normalizes the capital E
            ("1.5e-3", "1.5e-3"),
            ("0.10", "0.10"),
            (
                "123456789012345678901234567890",
                "123456789012345678901234567890",
            ),
            ("-0.0", "-0.0"),
            ("42", "42"),
        ] {
            let n: serde_json::Number = serde_json::from_str(raw).unwrap();
            assert_eq!(number_to_string(&n), expected, "n={raw}");
        }
    }

    #[test]
    fn token_colors_match_original_gron() {
        assert_eq!(
            Token::new("key", TokenType::Bare).color_code(),
            Some("1;34")
        );
        assert_eq!(
            Token::new("0", TokenType::NumericKey).color_code(),
            Some("31")
        );
        assert_eq!(
            Token::new("\"q\"", TokenType::QuotedKey).color_code(),
            Some("33")
        );
        assert_eq!(Token::new("[", TokenType::LBrace).color_code(), Some("35"));
        assert_eq!(
            Token::new("[]", TokenType::EmptyArray).color_code(),
            Some("35")
        );
        assert_eq!(Token::new("null", TokenType::Null).color_code(), Some("36"));
        assert_eq!(Token::new(".", TokenType::Dot).color_code(), None);
        assert_eq!(Token::new("=", TokenType::Equals).color_code(), None);
        assert_eq!(Token::new(";", TokenType::Semi).color_code(), None);
    }

    // --- Added tests for coverage gaps ---

    #[test]
    fn number_to_string_normalizes_positive_exponent() {
        // serde_json produces e+5, we strip the +
        let n: serde_json::Number = serde_json::from_str("1e5").unwrap();
        assert_eq!(number_to_string(&n), "1e5");
        // Also test large positive exponent
        let n: serde_json::Number = serde_json::from_str("1e100").unwrap();
        assert_eq!(number_to_string(&n), "1e100");
    }

    #[test]
    fn number_to_string_preserves_negative_exponent() {
        let n: serde_json::Number = serde_json::from_str("1e-5").unwrap();
        assert_eq!(number_to_string(&n), "1e-5");
        let n: serde_json::Number = serde_json::from_str("1.5e-10").unwrap();
        assert_eq!(number_to_string(&n), "1.5e-10");
    }

    #[test]
    fn number_to_string_preserves_decimal_precision() {
        let n: serde_json::Number = serde_json::from_str("0.10").unwrap();
        assert_eq!(number_to_string(&n), "0.10");
        let n: serde_json::Number = serde_json::from_str("1.5000").unwrap();
        assert_eq!(number_to_string(&n), "1.5000");
        let n: serde_json::Number = serde_json::from_str("0.0").unwrap();
        assert_eq!(number_to_string(&n), "0.0");
    }

    #[test]
    fn number_to_string_preserves_negative_zero() {
        let n: serde_json::Number = serde_json::from_str("-0.0").unwrap();
        assert_eq!(number_to_string(&n), "-0.0");
        let n: serde_json::Number = serde_json::from_str("-0").unwrap();
        assert_eq!(number_to_string(&n), "-0");
    }

    #[test]
    fn quote_string_escapes_all_control_chars() {
        // Test various control characters
        assert_eq!(quote_string("\u{0000}"), "\"\\u0000\"");
        assert_eq!(quote_string("\u{0007}"), "\"\\u0007\""); // bell
        assert_eq!(quote_string("\u{000B}"), "\"\\u000B\""); // vertical tab
        assert_eq!(quote_string("\u{001F}"), "\"\\u001F\""); // unit separator
        assert_eq!(quote_string("\u{007F}"), "\"\\u007F\""); // DEL
    }

    #[test]
    fn quote_string_escapes_unicode_separators() {
        assert_eq!(quote_string("\u{2028}"), "\"\\u2028\"");
        assert_eq!(quote_string("\u{2029}"), "\"\\u2029\"");
    }

    #[test]
    fn quote_string_keeps_unicode_raw() {
        // Unicode characters including emoji should remain raw
        assert_eq!(quote_string("café"), "\"café\"");
        assert_eq!(quote_string("😀🎉"), "\"😀🎉\"");
        assert_eq!(quote_string("中文"), "\"中文\"");
        assert_eq!(quote_string("العربية"), "\"العربية\"");
    }

    #[test]
    fn token_format_handles_all_types() {
        assert_eq!(Token::new("key", TokenType::Bare).format(), "key");
        assert_eq!(Token::new("0", TokenType::NumericKey).format(), "0");
        assert_eq!(Token::new("\"q\"", TokenType::QuotedKey).format(), "\"q\"");
        assert_eq!(Token::new(".", TokenType::Dot).format(), ".");
        assert_eq!(Token::new("[", TokenType::LBrace).format(), "[");
        assert_eq!(Token::new("]", TokenType::RBrace).format(), "]");
        assert_eq!(Token::new("=", TokenType::Equals).format(), " = ");
        assert_eq!(Token::new(";", TokenType::Semi).format(), ";");
        assert_eq!(Token::new(",", TokenType::Comma).format(), ",");
        assert_eq!(Token::new("true", TokenType::True).format(), "true");
        assert_eq!(Token::new("false", TokenType::False).format(), "false");
        assert_eq!(Token::new("null", TokenType::Null).format(), "null");
        assert_eq!(Token::new("[]", TokenType::EmptyArray).format(), "[]");
        assert_eq!(Token::new("{}", TokenType::EmptyObject).format(), "{}");
    }

    #[test]
    fn token_format_color_adds_ansi() {
        // Tokens with color codes should have ANSI escapes
        let t = Token::new("key", TokenType::Bare);
        let colored = t.format_color();
        assert!(colored.contains('\u{1b}'));
        assert!(colored.contains("1;34"));

        // Tokens without color codes should NOT have ANSI escapes
        let t = Token::new(".", TokenType::Dot);
        let colored = t.format_color();
        assert!(!colored.contains('\u{1b}'));
        assert_eq!(colored, ".");
    }
}
