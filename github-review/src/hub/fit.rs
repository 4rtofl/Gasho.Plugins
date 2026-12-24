// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Long texts, cut so that a view's tree stays small enough for the apps: 4 MiB as JSON, or it is not shown at all. A pull
//! request has up to 31 texts of 65,536 characters.

use std::borrow::Cow;

use gasho_plugin::gh::cut;

/// What the texts of a panel take together, in bytes of JSON: the rest of the tree has what is left of the 4 MiB.
pub const TEXTS_MAX: usize = 3 << 20;

/// What a character takes in JSON.
fn weight(c: char) -> usize {
    match c {
        '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
        c if (c as u32) < 0x20 => 6,
        c => c.len_utf8(),
    }
}

/// How much each of `texts` may take, so that they take `max` together: the short ones are left whole, and the long ones
/// share what those leave.
pub fn share<'a>(texts: impl IntoIterator<Item = &'a str>, max: usize) -> usize {
    let mut weights: Vec<usize> = texts.into_iter().map(|t| t.chars().map(weight).sum()).collect();
    weights.sort_unstable();
    let mut left = max;
    for (i, w) in weights.iter().enumerate() {
        let each = left / (weights.len() - i);
        if *w > each {
            return each;
        }
        left -= w;
    }
    max
}

/// `text`, or its start when it takes more than `max`, and whether it was cut.
pub fn fitted(text: &str, max: usize) -> (Cow<'_, str>, bool) {
    let mut taken = 0;
    let end = text.char_indices().find(|(_, c)| {
        taken += weight(*c);
        taken > max
    });
    match end {
        // Between characters as shown: an emoji is never cut in two.
        Some((end, _)) => (cut(text, text[..end].encode_utf16().count(), "").into(), true),
        None => (text.into(), false),
    }
}
