// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What Claude Code is told in the conversations about the board plugins.

use gasho_plugin::js::trim;

use crate::card::Problem;

/// The requests a new board plugin's panel offers, to put in the box.
pub const IDEAS: [&str; 3] = [
    "CI が落ちている PR のカードを「自分の番」に置く",
    "Draft の PR のカードを「自分の番」に置く",
    "PR のラベルで、カードを置く列を決める",
];

/// The first message of a conversation about a new board plugin: where it goes, and what it is for, then the request.
pub fn of_new_plugin(name: &str, repos: &[String], sample: bool, text: &str) -> String {
    let mut lines = vec![
        format!(
            "このフォルダー（カンバン用のプラグインの置き場）の {name}/ に、カンバン用のプラグイン「{name}」を作ってください。書き方は AGENTS.md にあります。"
        ),
        if sample {
            format!("{name}/ には、見本（example/）を写してあります。")
        } else {
            format!("{name}/ は空のフォルダーです。")
        },
    ];
    if !repos.is_empty() {
        let repos = repos.join("・");
        lines.push(format!("カンバンは、このプラグインを {repos} のカードに使います。"));
    }
    format!("{}\n\n{}", lines.join("\n"), trim(text))
}

/// A message about a board plugin there is, when its conversation may be a new one.
pub fn of_plugin(name: &str, text: &str) -> String {
    let what = format!(
        "このフォルダー（カンバン用のプラグインの置き場）の {name}/ にある、カンバン用のプラグイン「{name}」について頼みます。書き方は AGENTS.md にあります。"
    );
    format!("{what}\n\n{}", trim(text))
}

/// What 「Claude に直してもらう」 sends: the plugin's problems, each with its file and line, as the board shows them.
pub fn to_fix(name: &str, problems: &[Problem]) -> String {
    let line = |p: &Problem| {
        let line = p.line.map(|l| format!(":{l}")).unwrap_or_default();
        let file = p.file.as_ref().map(|f| format!("{f}{line}：")).unwrap_or_default();
        format!("- {file}{}", p.error)
    };
    let problems: Vec<String> = problems.iter().map(line).collect();
    format!(
        "このフォルダー（カンバン用のプラグインの置き場）の {name}/ にある、カンバン用のプラグイン「{name}」を、カンバンが読み込めません。読み込めるように直してください。書き方は AGENTS.md にあります。\n\nカンバンが出した理由：\n{}",
        problems.join("\n")
    )
}
