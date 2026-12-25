// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Texts as JavaScript has them: their lengths counted in UTF-16 (an emoji is two), as the web parts and the daemon.js
//! of plugin API 1 count them, and the JSON they write.

use std::borrow::Cow;

use serde::de::DeserializeOwned;

fn is_high_surrogate(c: u16) -> bool {
    (0xd800..=0xdbff).contains(&c)
}

fn is_low_surrogate(c: u16) -> bool {
    (0xdc00..=0xdfff).contains(&c)
}

/// The length of a text in JavaScript's characters (UTF-16 code units).
pub fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The last `n` characters of `text` (UTF-16), without half of a surrogate pair.
pub fn js_tail(text: &str, n: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut from = units.len().saturating_sub(n);
    if units.get(from).is_some_and(|c| is_low_surrogate(*c)) {
        from += 1;
    }
    String::from_utf16_lossy(&units[from..])
}

/// The first `n` characters of `text` (UTF-16), without half of a surrogate pair.
pub fn js_head(text: &str, n: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().take(n).collect();
    let whole = match units.last() {
        // The end of the text is never half of a pair: there, the low one was left out.
        Some(c) if is_high_surrogate(*c) => units.len() - 1,
        _ => units.len(),
    };
    String::from_utf16_lossy(&units[..whole])
}

/// A JSON text, as serde_json reads it, but for half of a surrogate pair (`"\ud83d"`), which is read as U+FFFD.
/// JavaScript writes one when it cut a text in the middle of an emoji, and serde_json refuses the whole text for it.
pub fn from_json<T: DeserializeOwned>(text: &str) -> serde_json::Result<T> {
    serde_json::from_str(text).or_else(|e| match whole_surrogates(text) {
        Cow::Owned(text) => serde_json::from_str(&text),
        Cow::Borrowed(_) => Err(e),
    })
}

/// The code unit of the escape `\uXXXX` that `bytes` starts with.
fn unit_of(bytes: &[u8]) -> Option<u16> {
    let hex = bytes.strip_prefix(b"\\u")?.get(..4)?;
    hex.iter().try_fold(0, |n, b| {
        Some(n << 4 | u16::try_from(char::from(*b).to_digit(16)?).ok()?)
    })
}

/// `json` with `\ufffd` in place of each escape that is half of a surrogate pair.
fn whole_surrogates(json: &str) -> Cow<'_, str> {
    let bytes = json.as_bytes();
    let mut out = String::new();
    // Up to where `json` is in `out`.
    let mut copied = 0;
    let mut at = 0;
    while let Some(n) = bytes[at..].iter().position(|b| *b == b'\\') {
        at += n;
        match unit_of(&bytes[at..]) {
            Some(c) if is_high_surrogate(c) && unit_of(&bytes[at + 6..]).is_some_and(is_low_surrogate) => at += 12,
            Some(c) if is_high_surrogate(c) || is_low_surrogate(c) => {
                out.push_str(&json[copied..at]);
                out.push_str("\\ufffd");
                at += 6;
                copied = at;
            }
            // Another escape: what follows the backslash is part of it (`\\`, `\"`).
            _ => at = (at + 2).min(bytes.len()),
        }
    }
    if copied == 0 {
        return Cow::Borrowed(json);
    }
    out.push_str(&json[copied..]);
    Cow::Owned(out)
}
