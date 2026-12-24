// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The items of GitHub's task lists in a body or a comment ("- [ ] テストを足す"), which the app draws as checkboxes.

use gasho_plugin::PluginError;
use gasho_plugin::tree::TaskChange;
use pulldown_cmark::{Event, Options, Parser};

/// `text` with the box of one item checked or not, and nothing else of it changed.
pub fn with_task(text: &str, change: &TaskChange) -> Result<String, PluginError> {
    // As GitHub reads it: a "- [ ]" in code, or in an HTML comment, is no item.
    let options = Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES | Options::ENABLE_FOOTNOTES;
    let boxes = Parser::new_ext(text, options)
        .into_offset_iter()
        .filter_map(|(event, at)| match event {
            Event::TaskListMarker(checked) => Some((checked, at.start)),
            _ => None,
        });
    let found = boxes.skip(change.index as usize).map(Some).next().flatten();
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

    #[test]
    fn one_that_is_so_already_is_not_the_one_pressed() {
        assert_eq!(pressed("- [x] 直す", 0, true), None);
    }
}
