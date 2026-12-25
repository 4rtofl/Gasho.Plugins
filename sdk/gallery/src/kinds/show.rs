// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What shows something.

use gasho_plugin::tree::{Gap, Icon, NodeRef, Press, Target, TimeFormat, Tone, Tree};

use crate::places::PAGE;
use crate::view::Scene;

/// A picture of 48 by 48 pixels, so that the gallery needs no network.
pub const PICTURE: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAADAAAAAwCAIAAADYYG7QAAAAUUlEQVR42u3XsQ0AIAgEQCdxCMdhJkd0GEdAEqPNJV8/1wGtj0gTc6W51dOAgICAgICKoJfDTnqAgICAgICqINseCAgICMhf5vwAAgICAvoK2gLE5pcEtw6EAAAAAElFTkSuQmCC";
/// Stands in the markdown for a picture and a link that the view gives.
const PICTURE_URL: &str = "https://example.com/picture.png";
const ISSUE_URL: &str = "https://example.com/issues/17";
const MINUTE: u64 = 60_000;
const DAY: u64 = 24 * 60 * MINUTE;

const TONES: [(Tone, &str); 6] = [
    (Tone::Neutral, "neutral"),
    (Tone::Accent, "accent"),
    (Tone::Success, "success"),
    (Tone::Warning, "warning"),
    (Tone::Danger, "danger"),
    (Tone::Merged, "merged"),
];

const RUST: &str = r#"/// 1 から n までの和。
fn sum(n: u64) -> u64 {
    (1..=n).sum()
}

fn main() {
    println!("{}", sum(10));
}"#;

const DIFF: &str = "diff --git a/src/main.rs b/src/main.rs
--- a/src/main.rs
+++ b/src/main.rs
@@ -1,4 +1,5 @@
 fn main() {
-    println!(\"こんにちは\");
+    let name = \"Gasho\";
+    println!(\"こんにちは、{name}\");
 }
";

pub fn draw<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    t.column([
        texts(t),
        markdown(t, s),
        code(t),
        pictures(t, s),
        times(t, s),
        t.section(
            "進み具合",
            [
                t.progress("40%").value(0.4),
                t.progress("失敗したもの").value(0.7).tone(Tone::Danger),
                t.progress("終わりが分からないもの"),
                t.spinner(),
            ],
        ),
        t.section(
            "まだ無いとき",
            [t.empty("Issue はありません")
                .body("足すと、ここに並びます。")
                .icon("circle-dot")
                .actions([
                    t.button("足す", "press").icon("plus").primary(),
                    t.button("読み直す", "press").ghost(),
                ])],
        ),
        callouts(t),
    ])
    .gap(Gap::Large)
}

fn texts<'t>(t: &'t Tree) -> NodeRef<'t> {
    let long = "長い文です。".repeat(40);
    let mut all = vec![
        t.text("ふつうの文\n改行はそのまま出ます"),
        t.text("薄い文").muted(),
        t.text("太い文").strong(),
        t.text("小さい文").small(),
        t.text("見出しの文").heading(),
        t.text("feat/471-parts-gallery").mono(),
        t.text("選んで写せる文").selectable(),
        t.text(long).max_lines(2),
    ];
    all.push(t.row(TONES.map(|(tone, name)| t.text(name).tone(tone))));
    t.section("文", all)
}

fn markdown<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let tasks = ["読む", "書く", "確かめる"].iter().zip(&s.state.tasks);
    let tasks: String = tasks
        .map(|(text, done)| format!("- [{}] {text}\n", if *done { 'x' } else { ' ' }))
        .collect();
    let text = format!(
        "## 見出し\n\n**太字**・*斜体*・~~消し線~~・`code`・https://example.com\n\n{tasks}\n\
         | 名前 | 数 |\n|---|--:|\n| りんご | 3 |\n| みかん | 12 |\n\n> 引用\n\n```rust\nlet x = 1;\n```\n\n\
         差し替えた画像：![図]({PICTURE_URL})\n\n行き先を替えたリンク：[#17]({ISSUE_URL})\n"
    );
    let shown = t
        .markdown(text)
        .swap_image(PICTURE_URL, PICTURE)
        .link_press(ISSUE_URL, Target::page(PAGE).param("kind", "lists"))
        .on_task("task")
        .key("markdown");
    let fixed = t.markdown("- [x] 変えられない項目\n- [ ] 変えられない項目");
    t.section("Markdown", [shown, fixed])
}

fn code<'t>(t: &'t Tree) -> NodeRef<'t> {
    let log: Vec<_> = (0..40)
        .map(|n| match n {
            37 => "error: 見つかりません".to_owned(),
            38 => "warning: 使っていません".to_owned(),
            _ => format!("{n}: 進んでいます"),
        })
        .collect();
    let log = t.code(log.join("\n")).max_lines(8).from_end();
    t.section(
        "コードと差分",
        [
            t.code(RUST).language("rust"),
            t.code(RUST.repeat(5)).language("rust").max_lines(6).key("folded"),
            log.line_tone(37, Tone::Danger).line_tone(38, Tone::Warning).key("log"),
            t.diff(DIFF),
        ],
    )
}

fn pictures<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let images = t.row([
        t.image(PICTURE, "市松模様"),
        t.image(PICTURE, "幅を 24 にした市松模様").max_width(24),
        t.image(PICTURE, "丸く切った市松模様").round(),
        t.image(PICTURE, "押せる市松模様").press("picture").key("picture"),
    ]);
    let tones = t.row(TONES.map(|(tone, name)| t.badge(name).tone(tone)));
    let removed = s
        .state
        .badges
        .iter()
        .map(|b| t.badge(b.as_str()).on_remove("remove-badge").key(b.as_str()));
    let mut labels: Vec<_> = removed.collect();
    labels.push(t.button("戻す", "badges").ghost());
    let badges = t.row([
        t.badge("アイコン").icon("tag"),
        t.badge("画像").image(PICTURE),
        t.badge("色 #d73a4a").color("#d73a4a"),
        t.badge("色 #fef2c0").color("#fef2c0"),
        t.badge("説明").tooltip("指したときに出る説明"),
        t.badge("押せる").press("badge").key("badge"),
    ]);
    let icons = t.row(TONES.map(|(tone, name)| t.icon(Icon::new("circle-dot").tone(tone).label(name))));
    t.section("画像・バッジ・図", [images, tones, badges, t.row(labels), icons])
}

fn times<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let since = s.state.since;
    let all = [
        (
            "relative（3 分前）",
            since.saturating_sub(3 * MINUTE),
            TimeFormat::Relative,
        ),
        (
            "relative（2 日前）",
            since.saturating_sub(2 * DAY),
            TimeFormat::Relative,
        ),
        ("date", since, TimeFormat::Date),
        ("date-time", since, TimeFormat::DateTime),
        ("time-of-day", since, TimeFormat::TimeOfDay),
        ("remaining（10 分）", since + 10 * MINUTE, TimeFormat::Remaining),
        ("remaining（過ぎたもの）", since, TimeFormat::Remaining),
        ("elapsed", since, TimeFormat::Elapsed),
    ];
    t.section(
        "時刻",
        all.map(|(name, at, format)| t.row([t.text(name).muted(), t.time(at, format)])),
    )
}

fn callouts<'t>(t: &'t Tree) -> NodeRef<'t> {
    let none: [NodeRef; 0] = [];
    let mut all = TONES
        .map(|(tone, name)| t.callout(tone, format!("{name} の知らせです。"), none))
        .to_vec();
    let open = t.button("詳しく", Press::Copy("知らせの文".into())).icon("copy");
    all.push(
        t.callout(
            Tone::Danger,
            "接続が切れました。",
            [t.button("やり直す", "press"), open],
        )
        .title("読めませんでした")
        .icon("zap")
        .children([t.code("error: connection reset")]),
    );
    t.section("知らせ", all)
}
