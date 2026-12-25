// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The selected word and the text around it, as the popup's view (view.rs) of both parts and the method meaning
//! (explain.rs) take them. The lengths are counted as JavaScript counts them (UTF-16), as gasho-plugin.json's
//! contextChars and the web part of plugin API 1 do: an emoji is two.

/// The longest text that is taken for a word, in code points: longer ones are sentences.
pub const MAX_WORD: usize = 40;
/// The most of the setting contextChars (gasho-plugin.json): the word and the text around it given to Claude Code.
pub const CONTEXT_MAX: usize = 4000;

/// Whether text selected in an answer (trimmed) is a word to look up.
pub fn is_word(text: &str) -> bool {
    !text.is_empty() && text.chars().count() <= MAX_WORD && !text.contains('\n')
}

/// The length of a text in JavaScript's characters (UTF-16 code units).
pub fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn is_high_surrogate(c: u16) -> bool {
    (0xd800..=0xdbff).contains(&c)
}

fn is_low_surrogate(c: u16) -> bool {
    (0xdc00..=0xdfff).contains(&c)
}

/// The last `n` characters of `text` (UTF-16), without half of a surrogate pair.
pub fn js_tail(text: &str, n: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut from = units.len().saturating_sub(n);
    if from < units.len() && is_low_surrogate(units[from]) {
        from += 1;
    }
    String::from_utf16_lossy(&units[from..])
}

/// The first `n` characters of `text` (UTF-16), without half of a surrogate pair.
pub fn js_head(text: &str, n: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut to = n.min(units.len());
    if to > 0 && to < units.len() && is_high_surrogate(units[to - 1]) {
        to -= 1;
    }
    String::from_utf16_lossy(&units[..to])
}
