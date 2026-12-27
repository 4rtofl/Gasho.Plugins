// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Looking for words in what the CLIs say, as the regular expressions of the TypeScript did (`/\bquota\b/i`).

/// `\w`.
pub fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Where `phrase`, which starts and ends with a letter or a digit, is in `text` as words of its own.
#[cfg(feature = "daemon")]
pub fn find_words<'a>(text: &'a str, phrase: &'a str) -> impl Iterator<Item = usize> + 'a {
    text.match_indices(phrase)
        .map(|(at, _)| at)
        .filter(move |at| !text[..*at].ends_with(is_word) && !text[at + phrase.len()..].starts_with(is_word))
}

#[cfg(feature = "daemon")]
pub fn has_words(text: &str, phrase: &str) -> bool {
    find_words(text, phrase).next().is_some()
}
