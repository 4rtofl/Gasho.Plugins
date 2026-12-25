// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Texts cut as JavaScript counts them (UTF-16), and the JSON JavaScript writes (text).

use gasho_plugin::js;
use gasho_plugin::text::{from_json, js_head, js_len, js_tail};
use serde_json::{Value, json};

#[test]
fn lengths_are_those_of_javascript() {
    assert_eq!(js_len(""), 0);
    assert_eq!(js_len("aあ"), 2);
    assert_eq!(js_len("a😀"), 3);
}

#[test]
fn a_cut_does_not_halve_a_surrogate_pair() {
    let text = "a😀b";
    let heads: Vec<String> = (0..=5).map(|n| js_head(text, n)).collect();
    assert_eq!(heads, ["", "a", "a", "a😀", "a😀b", "a😀b"]);
    let tails: Vec<String> = (0..=5).map(|n| js_tail(text, n)).collect();
    assert_eq!(tails, ["", "b", "b", "😀b", "a😀b", "a😀b"]);
    assert_eq!(js_head("あいう", 2), "あい");
    assert_eq!(js_tail("あいう", 2), "いう");
}

#[test]
fn half_a_surrogate_pair_in_json_is_a_replacement_character() {
    let read = |text: &str| from_json::<Value>(text).unwrap();
    assert_eq!(read(r#"{"a":"x\ud83d"}"#), json!({"a": "x\u{fffd}"}));
    assert_eq!(read(r#"["\ude00y"]"#), json!(["\u{fffd}y"]));
    assert_eq!(read(r#"["\ud83d\ud83d\ude00"]"#), json!(["\u{fffd}😀"]));
    assert_eq!(read(r#"["\uD83D\n"]"#), json!(["\u{fffd}\n"]));
    assert_eq!(read(r#"["\ud83dA"]"#), json!(["\u{fffd}A"]));
    // A whole pair, and a backslash before a "u", are left as they are.
    assert_eq!(read(r#"["\ud83d\ude00\ud83d"]"#), json!(["😀\u{fffd}"]));
    assert_eq!(read(r#"["\\ud83d","\ud83d"]"#), json!([r"\ud83d", "\u{fffd}"]));
}

#[test]
fn what_is_not_json_is_an_error() {
    for text in [
        "",
        "{",
        r#"["\ud8"#,
        r#"["\ud83d"#,
        r#"["\ud83d\"#,
        r#"["\uzzzz"]"#,
        "\u{feff}{}",
    ] {
        assert!(from_json::<Value>(text).is_err(), "{text}");
    }
}

// What Node.js 24 gives for the same.
#[test]
fn texts_are_in_the_order_of_node() {
    let order = [
        "", "_a", "-a", ".a", "10", "9", "a", "A", "a b", "a_b", "a-b", "a/b", "a1", "aa", "ab", "aB", "ab1", "b",
        "B2", "example", "Upper", "zoo", "あ", "ア", "い", "日本",
    ];
    let mut again = order;
    again.reverse();
    again.sort_by(|a, b| js::locale_compare(a, b));
    assert_eq!(again, order);
}
