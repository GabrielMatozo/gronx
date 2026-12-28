//! Lexer for gron statements (same semantics as the original's `ungron.go`).
//!
//! It converts one line of statement text, e.g. `json.city = "Leeds";`, into
//! tokens. The accepted grammar is the same as the original:
//!
//! ```text
//! Statement ::= Path Space* "=" Space* Value ";"?
//! Path      ::= (BareWord) ("." BareWord | ("[" Key "]"))*
//! Value     ::= String | Number | "true" | "false" | "null" | "[]" | "{}"
//! Key       ::= [0-9]+ | String
//! ```

use crate::identifier::{valid_first_rune, valid_secondary_rune};
use crate::token::{Token, TokenType};

/// Rune returned at end of input (equivalent to Go's `utf8.RuneError`).
const RUNE_ERROR: char = '\u{FFFD}';

/// Converts a line of text into a statement (a list of tokens).
///
/// Like the original, the lexer is lenient: it never fails; failures are
/// represented by an `Error` token at the end of the list.
///
/// # Examples
///
/// ```
/// use gronx::lexer::statement_from_string;
///
/// let tokens = statement_from_string("json.city = \"Leeds\";");
/// let text: Vec<&str> = tokens.iter().map(|t| t.text.as_str()).collect();
/// assert_eq!(text, ["json", ".", "city", "=", "\"Leeds\"", ";"]);
/// ```
#[must_use]
pub fn statement_from_string(text: &str) -> Vec<Token> {
    Lexer::new(text).lex()
}

/// Lexer state (equivalent to the Go `lexFn` functions returning the next one).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LexState {
    Statement,
    BareWord,
    Braces,
    NumericKey,
    QuotedKey,
    Value,
    Ignore,
    Stop,
}

struct Lexer<'a> {
    input: &'a str,
    pos: usize,
    token_start: usize,
    tokens: Vec<Token>,
    last_width: usize,
}

impl<'a> Lexer<'a> {
    fn new(text: &'a str) -> Self {
        Lexer {
            input: text,
            pos: 0,
            token_start: 0,
            tokens: Vec::new(),
            last_width: 0,
        }
    }

    /// Remaining unconsumed input slice.
    fn rest(&self) -> &'a str {
        &self.input[self.pos..]
    }

    /// Gets the next rune (`\u{FFFD}` at end of input, without advancing).
    fn next(&mut self) -> char {
        if let Some(c) = self.rest().chars().next() {
            let w = c.len_utf8();
            self.pos += w;
            self.last_width = w;
            c
        } else {
            self.last_width = 0;
            RUNE_ERROR
        }
    }

    /// Moves the lexer back one rune (only valid right after a consuming `next`).
    fn backup(&mut self) {
        if self.last_width > 0 && self.pos >= self.last_width {
            self.pos -= self.last_width;
            self.last_width = 0;
        }
    }

    /// Peeks at the next rune without consuming it.
    fn peek(&self) -> char {
        self.rest().chars().next().unwrap_or(RUNE_ERROR)
    }

    /// Skips the current (in-progress) token.
    fn ignore(&mut self) {
        self.token_start = self.pos;
    }

    /// Emits the token covering `token_start..pos` and starts a new one.
    fn emit(&mut self, typ: TokenType) {
        let text = &self.input[self.token_start..self.pos];
        self.token_start = self.pos;
        self.tokens.push(Token::new(text, typ));
    }

    fn is_value_boundary(ch: Option<char>) -> bool {
        matches!(ch, None | Some(' ' | '\t' | ';'))
    }

    /// Consumes `kw` only when it matches completely and ends at whitespace, `;`, or EOF.
    fn accept_exact_keyword(&mut self, kw: &str) -> bool {
        let rest = self.rest();
        if rest.starts_with(kw) && Self::is_value_boundary(rest[kw.len()..].chars().next()) {
            self.pos += kw.len();
            self.last_width = 0;
            true
        } else {
            false
        }
    }

    /// Consumes the current rune if it is in `valid`, backs up otherwise.
    fn accept(&mut self, valid: &str) -> bool {
        let r = self.next();
        if valid.contains(r) {
            true
        } else {
            self.backup();
            false
        }
    }

    /// Consumes runes for as long as they are in `valid`.
    fn accept_run(&mut self, valid: &str) {
        loop {
            let r = self.next();
            if !valid.contains(r) {
                self.backup();
                return;
            }
        }
    }

    /// Consumes the current rune if `f` returns true for it.
    fn accept_func(&mut self, f: fn(char) -> bool) -> bool {
        let r = self.next();
        if f(r) {
            true
        } else {
            self.backup();
            false
        }
    }

    /// Consumes runes for as long as `f` returns true for them.
    fn accept_run_func(&mut self, f: fn(char) -> bool) {
        loop {
            let r = self.next();
            if !f(r) {
                self.backup();
                return;
            }
        }
    }

    /// Consumes runes until one of the delimiters (or end of input).
    fn accept_until(&mut self, delims: &str) {
        loop {
            let r = self.next();
            if delims.contains(r) {
                self.backup();
                return;
            }
            if r == RUNE_ERROR {
                return;
            }
        }
    }

    /// Consumes runes until an unescaped delimiter, honoring `\` escapes.
    fn accept_until_unescaped(&mut self, delims: &str) {
        let mut in_escape = false;
        loop {
            let r = self.next();
            if r == '\\' && !in_escape {
                in_escape = true;
                continue;
            }
            if delims.contains(r) && !in_escape {
                self.backup();
                return;
            }
            if r == RUNE_ERROR {
                return;
            }
            in_escape = false;
        }
    }

    fn lex(mut self) -> Vec<Token> {
        let mut state = LexState::Statement;
        loop {
            match state {
                LexState::Statement => state = self.lex_statement(),
                LexState::BareWord => state = self.lex_bare_word(),
                LexState::Braces => state = self.lex_braces(),
                LexState::NumericKey => state = self.lex_numeric_key(),
                LexState::QuotedKey => state = self.lex_quoted_key(),
                LexState::Value => state = self.lex_value(),
                LexState::Ignore => state = self.lex_ignore(),
                LexState::Stop => break,
            }
        }
        self.tokens
    }

    /// Decides which lexing function to use next (the Go `lexStatement`).
    fn lex_statement(&mut self) -> LexState {
        let r = self.peek();
        if r == '.' || valid_first_rune(r) {
            LexState::BareWord
        } else if r == '[' {
            LexState::Braces
        } else if r == ' ' || r == '\t' || r == '=' {
            LexState::Value
        } else if r == '-' {
            // `grep -A` etc. can add `--` lines to output; we ignore them
            LexState::Ignore
        } else if r == RUNE_ERROR {
            LexState::Stop
        } else {
            self.emit(TokenType::Error);
            LexState::Stop
        }
    }

    /// Reads bare identifiers (e.g. the `foo` in `foo.bar` or `foo[0]`).
    fn lex_bare_word(&mut self) -> LexState {
        if self.accept(".") {
            self.emit(TokenType::Dot);
        }
        if !self.accept_func(valid_first_rune) {
            self.emit(TokenType::Error);
            return LexState::Stop;
        }
        self.accept_run_func(valid_secondary_rune);
        self.emit(TokenType::Bare);
        LexState::Statement
    }

    /// Reads keys contained within square braces.
    fn lex_braces(&mut self) -> LexState {
        self.accept("[");
        self.emit(TokenType::LBrace);
        let p = self.peek();
        if p.is_ascii_digit() {
            LexState::NumericKey
        } else if p == '"' {
            LexState::QuotedKey
        } else {
            self.emit(TokenType::Error);
            LexState::Stop
        }
    }

    /// Reads numeric keys between square braces (e.g. `[2]`).
    fn lex_numeric_key(&mut self) -> LexState {
        self.accept("["); // quirk kept from the original (a no-op here)
        self.ignore();
        self.accept_run_func(|c| c.is_ascii_digit());
        self.emit(TokenType::NumericKey);
        if self.accept("]") {
            self.emit(TokenType::RBrace);
        } else {
            self.emit(TokenType::Error);
            return LexState::Stop;
        }
        self.ignore();
        LexState::Statement
    }

    /// Reads quoted keys between square braces (e.g. `["foo bar"]`).
    fn lex_quoted_key(&mut self) -> LexState {
        self.accept("["); // quirk kept from the original (a no-op here)
        self.ignore();
        self.accept("\"");
        self.accept_until_unescaped("\"");
        self.accept("\"");
        self.emit(TokenType::QuotedKey);
        if self.accept("]") {
            self.emit(TokenType::RBrace);
        } else {
            self.emit(TokenType::Error);
            return LexState::Stop;
        }
        self.ignore();
        LexState::Statement
    }

    /// Reads the value at the end of a statement.
    fn lex_value(&mut self) -> LexState {
        self.accept_run(" \t");
        self.ignore();
        if !self.accept("=") {
            return LexState::Stop;
        }
        self.emit(TokenType::Equals);
        self.accept_run(" \t");
        self.ignore();

        if self.accept("\"") {
            self.accept_until_unescaped("\"");
            if !self.accept("\"") {
                self.emit(TokenType::Error);
                return LexState::Stop;
            }
            self.emit(TokenType::Str);
        } else if self.accept_exact_keyword("true") {
            self.emit(TokenType::True);
        } else if self.accept_exact_keyword("false") {
            self.emit(TokenType::False);
        } else if self.accept_exact_keyword("null") {
            self.emit(TokenType::Null);
        } else if self.accept_exact_keyword("[]") {
            self.emit(TokenType::EmptyArray);
        } else if self.accept_exact_keyword("{}") {
            self.emit(TokenType::EmptyObject);
        } else if matches!(self.peek(), '-' | '0'..='9') {
            self.accept_until(";");
            let trimmed_len = self.input[self.token_start..self.pos]
                .trim_end_matches([' ', '\t'])
                .len();
            self.pos = self.token_start + trimmed_len;
            self.last_width = 0;
            self.emit(TokenType::Number);
        } else {
            self.accept_until(";");
            self.emit(TokenType::Error);
            return LexState::Stop;
        }

        self.accept_run(" \t");
        self.ignore();
        if self.accept(";") {
            self.emit(TokenType::Semi);
        }
        self.accept_run(" \t");
        self.ignore();
        if self.pos < self.input.len() {
            // Trailing garbage after a complete value/statement (e.g.
            // `json.a = true json.b = 2;`, `json.a = 1;;`, `json.a = 1; x`):
            // reject instead of silently dropping it.
            self.accept_run_func(|c| c != RUNE_ERROR);
            self.emit(TokenType::Error);
        }
        LexState::Stop
    }

    /// Consumes the rest of the input and emits an `Ignored` token.
    fn lex_ignore(&mut self) -> LexState {
        self.accept_run_func(|c| c != RUNE_ERROR);
        self.emit(TokenType::Ignored);
        LexState::Stop
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn types(s: &str) -> Vec<TokenType> {
        statement_from_string(s).iter().map(|t| t.typ).collect()
    }

    #[test]
    fn lexes_simple_bare_path() {
        let s = statement_from_string("json.city = \"Leeds\";");
        let text: Vec<&str> = s.iter().map(|t| t.text.as_str()).collect();
        // the '=' token is raw; the spaces around it come from Token::format()
        assert_eq!(text, ["json", ".", "city", "=", "\"Leeds\"", ";"]);
        assert_eq!(
            types("json.city = \"Leeds\";"),
            [
                TokenType::Bare,
                TokenType::Dot,
                TokenType::Bare,
                TokenType::Equals,
                TokenType::Str,
                TokenType::Semi
            ]
        );
    }

    #[test]
    fn lexes_numeric_and_quoted_keys() {
        let s = statement_from_string(r#"json.likes[0].weird["User-Agent"] = 7;"#);
        let text: Vec<&str> = s.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(
            text,
            [
                "json",
                ".",
                "likes",
                "[",
                "0",
                "]",
                ".",
                "weird",
                "[",
                "\"User-Agent\"",
                "]",
                "=",
                "7",
                ";"
            ]
        );
        assert_eq!(
            s.iter().map(|t| t.typ).collect::<Vec<_>>(),
            [
                TokenType::Bare,
                TokenType::Dot,
                TokenType::Bare,
                TokenType::LBrace,
                TokenType::NumericKey,
                TokenType::RBrace,
                TokenType::Dot,
                TokenType::Bare,
                TokenType::LBrace,
                TokenType::QuotedKey,
                TokenType::RBrace,
                TokenType::Equals,
                TokenType::Number,
                TokenType::Semi
            ]
        );
    }

    #[test]
    fn lexes_all_value_types() {
        assert_eq!(
            types("json.a = true;"),
            [Bare, Dot, Bare, Equals, True, Semi]
        );
        assert_eq!(
            types("json.a = false;"),
            [Bare, Dot, Bare, Equals, False, Semi]
        );
        assert_eq!(
            types("json.a = null;"),
            [Bare, Dot, Bare, Equals, Null, Semi]
        );
        assert_eq!(
            types("json.a = {};"),
            [Bare, Dot, Bare, Equals, EmptyObject, Semi]
        );
        assert_eq!(
            types("json.a = [];"),
            [Bare, Dot, Bare, Equals, EmptyArray, Semi]
        );
        assert_eq!(
            types("json.a = 42;"),
            [Bare, Dot, Bare, Equals, Number, Semi]
        );
        assert_eq!(
            types("json.a = -1.5e10;"),
            [Bare, Dot, Bare, Equals, Number, Semi]
        );
    }

    use TokenType::*;

    #[test]
    fn lexes_string_with_escapes() {
        let s = statement_from_string("json.s = \"a\\\"b\\\\c\\nd\";");
        // the value token is second to last (right before the semicolon)
        assert_eq!(s[s.len() - 2].typ, TokenType::Str);
        assert_eq!(s[s.len() - 2].text, "\"a\\\"b\\\\c\\nd\"");
    }

    #[test]
    fn lexes_leading_dot_path() {
        // `.foo = 1` (e.g. produced by other tools) still lexes
        assert_eq!(types(".foo = 1;"), [Dot, Bare, Equals, Number, Semi]);
    }

    #[test]
    fn ignores_dash_lines() {
        let s = statement_from_string("--");
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].typ, TokenType::Ignored);
        assert_eq!(s[0].text, "--");
    }

    #[test]
    fn empty_statement_produces_no_tokens() {
        assert_eq!(statement_from_string(""), [] as [Token; 0]);
        assert_eq!(statement_from_string("   "), [] as [Token; 0]);
    }

    #[test]
    fn value_without_semicolon_is_accepted() {
        assert_eq!(types("json.a = 1"), [Bare, Dot, Bare, Equals, Number]);
    }

    #[test]
    fn rejects_broken_literals_and_unclosed_strings() {
        assert_eq!(types("json.a = tree;").last(), Some(&TokenType::Error));
        assert_eq!(types("json.a = tru;").last(), Some(&TokenType::Error));
        assert_eq!(types("json.a = faaa;").last(), Some(&TokenType::Error));
        assert_eq!(types("json.a = nu;").last(), Some(&TokenType::Error));
        assert_eq!(types("json.a = \"unclosed").last(), Some(&TokenType::Error));
    }

    #[test]
    fn rejects_trailing_garbage_after_value() {
        // No semicolon: garbage after a keyword/string value must not be dropped.
        assert_eq!(
            types("json.a = true false;").last(),
            Some(&TokenType::Error)
        );
        assert_eq!(
            types("json.a = true json.b = 2;").last(),
            Some(&TokenType::Error)
        );
        assert_eq!(types("json.a = null x").last(), Some(&TokenType::Error));
        assert_eq!(types("json.a = \"hi\" x").last(), Some(&TokenType::Error));
        // Valid cases still parse.
        assert_eq!(types("json.a = true"), [Bare, Dot, Bare, Equals, True]);
        assert_eq!(
            types("json.a = true;"),
            [Bare, Dot, Bare, Equals, True, Semi]
        );
    }

    #[test]
    fn handles_tab_whitespace_around_equals_and_semicolon() {
        let s = statement_from_string("json.a\t=\t42\t;");
        assert_eq!(
            s.iter().map(|t| t.typ).collect::<Vec<_>>(),
            [Bare, Dot, Bare, Equals, Number, Semi]
        );
        assert_eq!(s[4].text, "42");
    }
}
