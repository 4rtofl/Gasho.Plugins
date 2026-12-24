// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The items of GitHub's task lists in a body or a comment ("- [ ] テストを足す"), which the app draws as checkboxes.

use std::ops::Range;

use gasho_plugin::PluginError;
use gasho_plugin::tree::TaskChange;
use pulldown_cmark::{Event, Options, Parser, Tag};

/// Whether each box of `text` is checked, and where its "[" is: those the apps draw a checkbox for, in the order they
/// count them. An item whose box nothing follows, and one written as "[\t]" or on the line after its bullet, has none.
fn boxes(text: &str) -> Vec<(bool, usize)> {
    // As GitHub reads it: a "- [ ]" in code, or in an HTML comment, is no item.
    let options = Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES | Options::ENABLE_FOOTNOTES;
    let events: Vec<_> = Parser::new_ext(text, options).into_offset_iter().collect();
    let markers = events.iter().enumerate().filter_map(|(i, (event, at))| match event {
        Event::TaskListMarker(checked) => Some((i, *checked, at.start)),
        _ => None,
    });
    markers
        .filter(|&(i, _, at)| {
            let is_written = matches!(text.as_bytes().get(at + 1), Some(b' ' | b'x' | b'X'));
            let before = text[..at].trim_end_matches([' ', '\t']);
            let is_followed = events.get(i + 1).is_some_and(|(next, _)| is_inline(next));
            is_written
                && before.ends_with(['-', '+', '*', '.', ')'])
                && (is_followed || goes_on(text, at + 3, &events[i + 1..]))
        })
        .map(|(_, checked, at)| (checked, at))
        .collect()
}

/// Whether the words of the item whose box ends at `end` are on the next line without its indent: they are the item's to
/// the apps, and a paragraph after it to this parser.
fn goes_on(text: &str, end: usize, after: &[(Event<'_>, Range<usize>)]) -> bool {
    let next = after.iter().find(|(event, _)| !matches!(event, Event::End(_)));
    next.is_some_and(|(event, at)| {
        let between = text.get(end..at.start).unwrap_or("-");
        *event == Event::Start(Tag::Paragraph)
            && between.chars().all(|c| c.is_whitespace() || c == '>')
            && between.matches('\n').count() == 1
    })
}

fn is_inline(event: &Event<'_>) -> bool {
    match event {
        Event::Start(tag) => matches!(
            tag,
            Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. }
        ),
        Event::End(_) | Event::Rule | Event::Html(_) | Event::TaskListMarker(_) => false,
        _ => true,
    }
}

/// `text` with the box of one item checked or not, and nothing else of it changed.
pub fn with_task(text: &str, change: &TaskChange) -> Result<String, PluginError> {
    let found = boxes(text).into_iter().nth(change.index as usize);
    // Another one than was pressed, were it as the person wants it already.
    let (_, at) = found.filter(|(checked, _)| *checked != change.checked).ok_or_else(|| {
        PluginError::user(
            "押した項目が、いまの文に見つかりません。保存していません。読み直してから、もう一度押してください。",
        )
    })?;
    let mark = if change.checked { "x" } else { " " };
    Ok(format!("{}{mark}{}", &text[..at + 1], &text[at + 2..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pressed(text: &str, index: u32, checked: bool) -> Option<String> {
        with_task(text, &TaskChange { index, checked }).ok()
    }

    #[test]
    fn only_the_box_of_the_item_pressed_changes() {
        let text = "やること\r\n\r\n- [ ] テストを足す\r\n- [x] 直す [ ]\r\n  1. [ ] 中の\r\n\r\n> * [X] 引用の\r\n";
        let changed = |from: &str, to: &str| Some(text.replacen(from, to, 1));
        assert_eq!(pressed(text, 0, true), changed("[ ] テスト", "[x] テスト"));
        assert_eq!(pressed(text, 1, false), changed("[x] 直す", "[ ] 直す"));
        assert_eq!(pressed(text, 2, true), changed("[ ] 中の", "[x] 中の"));
        assert_eq!(pressed(text, 3, false), changed("[X] 引用", "[ ] 引用"));
    }

    #[test]
    fn what_looks_like_an_item_in_code_or_in_a_comment_is_not_counted() {
        let text = "<!--\n- [ ] ひな形の\n-->\n\n```md\n- [ ] 例\n```\n\n    - [ ] 字下げの例\n\n[ ] 項目でない\n\n- [ ] 本物\n";
        assert_eq!(
            pressed(text, 0, true).unwrap(),
            text.replace("- [ ] 本物", "- [x] 本物")
        );
        assert_eq!(pressed(text, 1, true), None);
    }

    /// Where Gasho.Web (its react-markdown with rehypeTaskItems) puts the boxes of each text, as it answered.
    #[test]
    fn the_boxes_are_those_the_app_draws() {
        let texts: [(&str, &[usize]); 40] = [
            ("- [ ]\n- [ ] A\n- [ ] B\n", &[8, 16]),
            ("- [ ] \n- [ ] A\n", &[9]),
            ("- [ ]\n  next line\n- [x] B\n", &[2, 20]),
            ("- [ ]\tA\n- [ ]A\n- [x]  B\n", &[2, 17]),
            ("- [ ]", &[]),
            ("- [ ] ", &[]),
            ("- [ ] A", &[2]),
            ("| a | b |\n| - | - |\n| [ ] A | - [ ] B |\n\n- [ ] C\n", &[43]),
            ("> - [ ] A\n>\n> - [x] B\n\n- [ ] C\n", &[4, 16, 25]),
            ("- [ ] A\n  - [ ]\n  - [x] B\n    1. [ ] C\n- [ ] D\n", &[2, 20, 33, 41]),
            ("1. [ ] A\n2) [x] B\n3) [ ]\n4) [ ] C\n", &[3, 12, 28]),
            ("- A\n\n  [ ] B\n- [ ] C\n", &[15]),
            ("-\n  [ ] A\n- [ ] B\n", &[12]),
            ("- [ ] # A\n- # [ ] B\n- [ ] C\n", &[2, 22]),
            ("- [\t] A\n- [X] B\n", &[10]),
            ("- [ ] A\n\n  [ ] B\n", &[2]),
            ("A[^1]\n\n[^1]: - [ ] B\n\n- [ ] C\n", &[15, 24]),
            ("```\n- [ ] A\n```\n- [ ] B\n", &[18]),
            ("<!--\n- [ ] A\n-->\n- [ ] B\n", &[19]),
            ("<details>\n\n- [ ] A\n\n</details>\n\n- [ ] B\n", &[13, 34]),
            ("* [ ] [ ] A\n+ [x] **B**\n", &[2, 14]),
            ("- [ ]\n\n  A\n- [ ] B\n", &[13]),
            ("- - [ ] A\n- [ ] B\n", &[4, 12]),
            ("- [ ] <!-- a -->\n- [ ] B\n", &[2, 19]),
            ("- [ ]\n\n- [ ] A\n", &[9]),
            ("- [ ](a) A\n- [x][b] B\n- [ ] C\n\n[b]: c\n", &[24]),
            ("- [ ] ![a](b)\n- [ ] `c`\n", &[2, 16]),
            ("- [ ]   \n  A\n- [ ] B\n", &[2, 15]),
            ("<ul><li>[ ] A</li></ul>\n\n- [ ] B\n", &[27]),
            ("- [ ] \u{a0}\n- [ ] B\n", &[2, 11]),
            ("- [ ] &nbsp;\n- [ ] B\n", &[2, 15]),
            ("[x]: a\n\n- [x] A\n- [ ] B\n", &[10, 18]),
            ("- [x] ---\n- [ ] B\n", &[2, 12]),
            ("- [ ] A\r\n- [ ]\r\n- [x] B\r\n", &[2, 18]),
            ("- [ ] a\n- [ ] > b\n- [ ] - c\n- [ ] d\n", &[2, 10, 20, 30]),
            ("- [ ] ~~A~~\n---\n- [ ] B\n", &[2, 18]),
            ("- [ ] A\n===\n- [ ] B\n", &[2, 14]),
            ("- [ ]\nA\n- [ ] B\n", &[2, 10]),
            ("> - [ ]\n> A\n", &[4]),
            ("- [ ] <div>A\n- [ ] B\n", &[2, 15]),
        ];
        for (text, there) in texts {
            let own: Vec<usize> = boxes(text).into_iter().map(|(_, at)| at).collect();
            assert_eq!(own, there, "{text:?}");
        }
    }

    #[test]
    fn the_box_of_an_item_without_words_is_not_counted() {
        let text = "- [ ]\n- [ ] A\n- [ ] B\n";
        assert_eq!(pressed(text, 1, true).unwrap(), "- [ ]\n- [ ] A\n- [x] B\n");
    }

    #[test]
    fn one_that_is_so_already_is_not_the_one_pressed() {
        assert_eq!(pressed("- [x] 直す", 0, true), None);
    }
}
