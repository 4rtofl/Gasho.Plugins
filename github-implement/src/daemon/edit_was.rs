// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What an edit started from (`was`), as the screen says it (src/edit-was.ts): for a text, its hash rather than the text,
//! as the params of a call are limited and the new text is in them too.

/// `Math.imul` of cyrb53's two 32-bit lanes, with the length: not for secrets, only to tell two texts apart.
pub fn text_hash(text: &str) -> String {
    let (mut h1, mut h2) = (0xdead_beef_u32, 0x41c6_ce57_u32);
    let mut len = 0;
    for c in text.encode_utf16().map(u32::from) {
        h1 = (h1 ^ c).wrapping_mul(2_654_435_761);
        h2 = (h2 ^ c).wrapping_mul(1_597_334_677);
        len += 1;
    }
    let mix =
        |a: u32, b: u32| (a ^ (a >> 16)).wrapping_mul(2_246_822_507) ^ (b ^ (b >> 13)).wrapping_mul(3_266_489_909);
    h1 = mix(h1, h2);
    h2 = mix(h2, h1);
    format!("{len}:{h2:08x}{h1:08x}")
}

/// Whether `text` has the form of [`text_hash`].
pub fn is_hash(text: &str) -> bool {
    let is_hex = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    text.split_once(':').is_some_and(|(len, hash)| {
        (1..=7).contains(&len.len())
            && len.bytes().all(|b| b.is_ascii_digit())
            && hash.len() == 16
            && hash.bytes().all(is_hex)
    })
}
