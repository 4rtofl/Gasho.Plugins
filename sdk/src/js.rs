// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What JavaScript means by white space, a number, a time and the order of texts, for the parts whose answers stay those
//! of their TypeScript: Rust's own `trim`, `parse` and the like take a little more or less.

use std::cmp::Ordering;

/// Whether `c` is white space to JavaScript (`\s`, `trim`): U+FEFF is, and U+0085 is not, unlike `char::is_whitespace`.
pub fn is_space(c: char) -> bool {
    c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace())
}

/// `text.trim()`.
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// Whether `c` ends a line to a regular expression (`.`, and `^` and `$` with the flag m).
pub(crate) fn ends_line(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `Number(text)`: NaN for what is no number. "" is 0, and "0x10" 16.
pub fn number(text: &str) -> f64 {
    let t = trim(text);
    if t.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
        if let Some(digits) = t.strip_prefix(prefix) {
            if digits.is_empty() {
                return f64::NAN;
            }
            return digits
                .chars()
                .try_fold(0.0, |n, c| {
                    c.to_digit(radix).map(|d| n * f64::from(radix) + f64::from(d))
                })
                .unwrap_or(f64::NAN);
        }
    }
    match t.strip_prefix(['+', '-']).unwrap_or(t) {
        "Infinity" if t.starts_with('-') => f64::NEG_INFINITY,
        "Infinity" => f64::INFINITY,
        // Rust also reads "inf" and "nan", in any case.
        _ if t.chars().all(|c| c.is_ascii_digit() || "+-.eE".contains(c)) => t.parse().unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

/// `Date.parse(text)` of a time as GitHub writes it ("2026-12-22T16:47:39Z"; the forms of ISO 8601 that JavaScript's
/// standard names), in milliseconds since 1970; None for NaN, and for the other forms Node.js reads. A time without an
/// offset is taken as UTC: a part does not know the time zone.
pub fn time(text: &str) -> Option<i64> {
    let (date, clock) = match text.split_once('T') {
        Some((d, c)) => (d, Some(c)),
        None => (text, None),
    };
    let mut parts = date.split('-');
    let year = digits(parts.next()?, 4)?;
    let month = parts.next().map_or(Some(1), |p| digits(p, 2))?;
    let day = parts.next().map_or(Some(1), |p| digits(p, 2))?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let ms = clock.map_or(Some(0), clock_ms)?;
    Some(days(year, month, day) * 86_400_000 + ms)
}

/// `text` as a number of exactly `len` digits.
fn digits(text: &str, len: usize) -> Option<i64> {
    (text.len() == len && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok())?
}

/// The milliseconds of HH:mm[:ss[.sss]][Z|±HH:mm] since midnight UTC.
fn clock_ms(text: &str) -> Option<i64> {
    let (clock, offset) = match text.find(['Z', '+', '-']) {
        Some(at) => text.split_at(at),
        None => (text, "Z"),
    };
    let offset = match offset.strip_prefix('Z') {
        Some("") => 0,
        Some(_) => return None,
        None => {
            let (h, m) = offset.get(1..)?.split_once(':')?;
            let (h, m) = (digits(h, 2)?, digits(m, 2)?);
            if h > 23 || m > 59 {
                return None;
            }
            (h * 60 + m) * if offset.starts_with('-') { -1 } else { 1 }
        }
    };
    let mut parts = clock.split(':');
    let hour = digits(parts.next()?, 2)?;
    let minute = digits(parts.next()?, 2)?;
    let (second, ms) = match parts.next().map(|s| s.split_once('.').unwrap_or((s, "0"))) {
        None => (0, 0),
        Some((_, "")) => return None,
        Some((s, fraction)) if fraction.bytes().all(|b| b.is_ascii_digit()) => {
            (digits(s, 2)?, digits(&format!("{fraction:0<3}")[..3], 3)?)
        }
        Some(_) => return None,
    };
    let midnight = hour == 24 && minute == 0 && second == 0 && ms == 0;
    if parts.next().is_some() || (hour > 23 && !midnight) || minute > 59 || second > 59 {
        return None;
    }
    Some((((hour * 60 + minute - offset) * 60) + second) * 1000 + ms)
}

/// The days from 1970-01-01 to a day of the Gregorian calendar; a day past the month's end is one of the next month.
fn days(year: i64, month: i64, day: i64) -> i64 {
    // Years from March, so that a leap day is the last of its year.
    let year = if month <= 2 { year - 1 } else { year };
    let from_march = (month + 9) % 12;
    365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + (153 * from_march + 2) / 5 + day
        - 1
        - 719_468
}

/// The signs of ASCII in the order of [`locale_compare`]; the digits and the letters come after them.
const SIGNS: &str = "\t\n\u{b}\u{c}\r _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// Where a character comes, and which of two at the same place is first (a before A, あ before ア); None for one that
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

/// `a.localeCompare(b)` as Node.js has it, without the data of ICU: the letters, digits and signs of ASCII and kana come
/// in the order of the Unicode Collation Algorithm, and any other character after them by its number: kanji and letters
/// with accents (é) may come elsewhere than in Node.js.
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    let places = |text: &str| -> (Vec<u32>, Vec<u8>) { text.chars().filter_map(place).unzip() };
    // The case tells two apart only when all their letters are the same.
    places(a).cmp(&places(b))
}
