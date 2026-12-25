// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the person types in.

use gasho_plugin::tree::{ButtonStyle, FieldKind, Gap, NodeRef, SelectOption, Submit, SubmitOn, Tone, Tree};

use crate::view::Scene;

pub fn draw<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    t.column([form(t, s), sending(t), draft(t, s), alone(t)])
        .gap(Gap::Large)
}

/// A form with each kind of field, and each kind of value.
fn form<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let title = t
        .field("title", "題")
        .placeholder("短い文")
        .hint("20 字まで。空のまま送ると、欄の下にわけが出ます")
        .max_length(20)
        .key("title")
        .when(s.state.title_error, |f| f.error("題を書いてください"));
    let fields = [
        title,
        t.field("body", "本文").multiline().placeholder("何行でも").key("body"),
        t.field("count", "数（1 から 9.5）")
            .kind(FieldKind::Number)
            .value("3")
            .min(1.0)
            .max(9.5)
            .key("count"),
        t.field("query", "探す")
            .kind(FieldKind::Search)
            .placeholder("探す文")
            .key("query"),
        t.field("until", "日付")
            .kind(FieldKind::Date)
            .value("2026-12-24")
            .key("until"),
        t.field("fixed", "変えられない").value("変えられない値").disabled(),
        t.select(
            "kind",
            "種類",
            "bug",
            [SelectOption::new("bug", "不具合"), SelectOption::new("docs", "文書")],
        )
        .key("kind"),
        t.checkbox("closed", "閉じる", true).key("closed"),
    ];
    let submits = [
        Submit::new("送る", "send").icon("send"),
        Submit::new("確かめてから送る", "send")
            .style(ButtonStyle::Secondary)
            .confirm("送りますか"),
        Submit::new("送れない", "send").style(ButtonStyle::Ghost).disabled(),
    ];
    let form = t
        .form(fields, submits)
        .trailing([t.button("やめる", "cancel").ghost()])
        .submit_on(SubmitOn::ModEnter)
        .key("form");
    t.section("フォーム（⌘+Enter でも送る）", [form])
}

fn sending<'t>(t: &'t Tree) -> NodeRef<'t> {
    let field = |name: &str| t.field(name, "").placeholder("打って Enter").key(name);
    let submit = |action: &str| [Submit::new("送る", action)];
    t.section(
        "送ったあと",
        [
            t.form([field("emptied")], submit("sent"))
                .submit_on(SubmitOn::Enter)
                .reset()
                .key("emptied-form"),
            t.form([field("kept")], submit("sent"))
                .submit_on(SubmitOn::Enter)
                .key("kept-form"),
            t.form([field("failing")], submit("fail"))
                .submit_on(SubmitOn::Enter)
                .reset()
                .key("failing-form"),
            t.form([field("slow")], submit("slow"))
                .submit_on(SubmitOn::Enter)
                .reset()
                .key("slow-form"),
            t.form([field("busy")], submit("sent")).busy(),
            t.form([field("disabled")], submit("sent")).disabled(),
        ],
    )
}

/// A draft stays on the device, and `view-context.drafts` names it.
fn draft<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let drafts = match s.context.drafts.as_slice() {
        [] => "この端末に、この画面の下書きはありません。".to_owned(),
        all => format!("この端末にある下書き：{}", all.join("、")),
    };
    let field = t
        .field("draft", "閉じても残る欄")
        .multiline()
        .keep_draft()
        .on_edit("edited")
        .key("draft");
    let form = t.form([field], [Submit::new("送る", "sent")]).reset().key("draft-form");
    t.section("下書き", [t.callout(Tone::Neutral, drafts, [] as [NodeRef; 0]), form])
}

fn alone<'t>(t: &'t Tree) -> NodeRef<'t> {
    t.section(
        "フォームの外の欄",
        [
            t.field("changed", "打ち止めると届く")
                .on_change("changed")
                .autofocus()
                .key("changed"),
            t.field("edited", "書き始めと、空にしたときに届く")
                .on_edit("edited")
                .key("edited"),
            t.row([
                t.field("beside", "").placeholder("ボタンの横の欄").key("beside"),
                t.button("押す", "press"),
            ]),
        ],
    )
}
