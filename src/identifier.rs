//! Checks for valid JavaScript identifiers (same rules as the original gron).

/// JavaScript reserved words that cannot be used as unquoted keys.
const RESERVED_WORDS: &[&str] = &[
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "new",
    "null",
    "return",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
];

/// Returns true for runes that are valid as the first rune in an identifier.
///
/// This approximates the Go categories `Lu Ll Lm Lo Nl` plus `$` and `_`
/// using the Rust standard library (Rust does not expose the Unicode general
/// category directly; the practical difference is titlecase characters, which
/// are vanishingly rare as the first rune of a key).
pub(crate) fn valid_first_rune(c: char) -> bool {
    c == '$' || c == '_' || c.is_alphabetic()
}

/// Returns true for runes that are valid as any rune other than the first.
///
/// Approximates the Go categories `Lu Ll Lm Lo Nl Mn Mc Nd Pc` plus `$` and `_`.
pub(crate) fn valid_secondary_rune(c: char) -> bool {
    valid_first_rune(c) || c.is_numeric() || c == '$'
}

/// Checks whether a string is a valid JavaScript identifier.
///
/// Keys that are *not* valid identifiers are emitted in bracket notation,
/// e.g. `User-Agent` becomes `json["User-Agent"]`.
///
/// # Examples
///
/// ```
/// use gronx::identifier::valid_identifier;
///
/// assert!(valid_identifier("justLettersAndNumbers1"));
/// assert!(!valid_identifier("a key with spaces"));
/// assert!(!valid_identifier("1startsWithANumber"));
/// assert!(!valid_identifier("class")); // reserved word
/// assert!(!valid_identifier(""));      // empty
/// ```
#[must_use]
pub fn valid_identifier(s: &str) -> bool {
    if RESERVED_WORDS.contains(&s) || s.is_empty() {
        return false;
    }
    for (i, c) in s.chars().enumerate() {
        if i == 0 && !valid_first_rune(c) {
            return false;
        }
        if i != 0 && !valid_secondary_rune(c) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_common_identifiers() {
        for k in [
            "foo",
            "user_id",
            "$obj",
            "_priv",
            "coop",
            "name",
            "a1",
            "caf\u{e9}",
        ] {
            assert!(valid_identifier(k), "should be valid: {k}");
        }
        assert!(valid_identifier("名前"));
    }

    #[test]
    fn rejects_non_identifiers() {
        for k in [
            "",
            "1startsWithANumber",
            "a key with spaces",
            "User-Agent",
            "foo.bar",
            "a[b",
            "true",
            "false",
            "null",
            "for",
            "class",
            "import",
            "var",
            "delete",
        ] {
            assert!(!valid_identifier(k), "should be invalid: {k}");
        }
    }

    #[test]
    fn reserved_words_are_rejected() {
        for k in RESERVED_WORDS {
            assert!(!valid_identifier(k), "reserved word should be invalid: {k}");
        }
    }
}
