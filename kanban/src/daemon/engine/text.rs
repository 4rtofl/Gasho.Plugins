// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! `a.localeCompare(b)` as Node.js has it, without the data of ICU: the letters, digits and signs of ASCII and kana in
//! the order of the Unicode Collation Algorithm, and any other character after them by its number.

use std::cmp::Ordering;

/// The signs of ASCII in their order; the digits and the letters come after them.
const SIGNS: &str = "\t\n\u{b}\u{c}\r _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// Where a character comes, and which of two at the same place is first (a before A, あ before ア); none for one that
/// does not count.
fn place(c: char) -> Option<(u32, u8)> {
    Some(match c {
        '0'..='9' => (100 + u32::from(c) - 0x30, 0),
        'a'..='z' => (200 + u32::from(c) - 0x61, 0),
        'A'..='Z' => (200 + u32::from(c) - 0x41, 1),
        '\u{30a1}'..='\u{30f6}' => (1000 + u32::from(c) - 0x60, 1),
        _ if c.is_ascii() => (u32::try_from(SIGNS.find(c)?).ok()?, 0),
        _ => (1000 + u32::from(c), 0),
    })
}

/// The places of a text; with `numeric`, a row of digits is one, by its number.
fn places(text: &str, numeric: bool) -> Vec<(u32, String, u8)> {
    let mut out: Vec<(u32, String, u8)> = Vec::new();
    let mut digits = false;
    for c in text.chars() {
        let digit = numeric && c.is_ascii_digit();
        if digit && digits {
            if let Some((_, number, _)) = out.last_mut() {
                number.push(c);
            }
        } else if digit {
            out.push((100, c.into(), 0));
        } else if let Some((at, case)) = place(c) {
            out.push((at, String::new(), case));
        }
        digits = digit;
    }
    for (_, number, _) in &mut out {
        let short = number.trim_start_matches('0').len();
        *number = number.split_off(number.len() - short);
    }
    out
}

/// `alike`: a and A are the same (`sensitivity` "base", "accent").
pub fn compare(a: &str, b: &str, numeric: bool, alike: bool) -> Ordering {
    let (a, b) = (places(a, numeric), places(b, numeric));
    let main = |all: &[(u32, String, u8)]| -> Vec<(u32, usize, String)> {
        all.iter().map(|(at, n, _)| (*at, n.len(), n.clone())).collect()
    };
    main(&a).cmp(&main(&b)).then_with(|| match alike {
        true => Ordering::Equal,
        false => a.iter().map(|p| p.2).cmp(b.iter().map(|p| p.2)),
    })
}

/// `a.localeCompare(b)`.
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    compare(a, b, false, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    // What Node.js 24 gives for the same.
    #[test]
    fn texts_are_in_the_order_of_node() {
        let order = [
            "", "_a", "-a", ".a", "10", "9", "a", "A", "a b", "a_b", "a-b", "a/b", "a1", "aa", "ab", "aB", "ab1", "b",
            "B2", "example", "Upper", "zoo", "あ", "ア", "い", "日本",
        ];
        let mut again = order;
        again.reverse();
        again.sort_by(|a, b| locale_compare(a, b));
        assert_eq!(again, order);
        assert_eq!(compare("a10", "a9", true, false), Ordering::Greater);
        assert_eq!(compare("a10", "a9", false, false), Ordering::Less);
        assert_eq!(compare("a010", "a10", true, false), Ordering::Equal);
        assert_eq!(compare("Ab", "aB", false, true), Ordering::Equal);
    }
}
