//! Checks for valid JavaScript identifiers (same rules as the original gron).

/// JavaScript reserved words that cannot be used as unquoted keys.
///
/// This mirrors upstream gron's `reservedWords` map exactly (the ES5 reserved
/// set), because gronx promises byte-identical output with gron and the corpus
/// test diffs against the real Go binary. Newer words (`let`, `await`, `enum`,
/// `implements`, `package`, `interface`, `private`, `protected`, `public`,
/// `static`) are intentionally absent: gron emits them unquoted, and they are
/// valid in member access (`json.let`, `json.class`) anyway.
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
/// Mirrors gron's `validFirstRune`: Unicode `Lu Ll Lm Lo Nl`, plus `$` and `_`.
/// `unicode_ident::is_xid_start` covers the letter categories and `Nl`;
/// `is_alphabetic` fills any remaining `Other_ID_Start` letters.
pub(crate) fn valid_first_rune(c: char) -> bool {
    c == '$' || c == '_' || unicode_ident::is_xid_start(c) || c.is_alphabetic()
}

/// Returns true for runes that are valid as any rune other than the first.
///
/// Mirrors gron's `validSecondaryRune`: the first-rune set plus Unicode
/// `Mn Mc Nd Pc` (combining marks, digits, connector punctuation).
/// `unicode_ident::is_xid_continue` covers marks, decimal digits and connector
/// punctuation without pulling in `No` symbols like superscripts.
pub(crate) fn valid_secondary_rune(c: char) -> bool {
    valid_first_rune(c) || unicode_ident::is_xid_continue(c)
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
        // Combining marks (Mn/Mc) are valid after the first rune, matching gron.
        assert!(valid_identifier("e\u{301}"));
        assert!(valid_identifier("deva\u{93c}"));
        // Connector punctuation is valid in secondary position.
        assert!(valid_identifier("a\u{203f}b"));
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
