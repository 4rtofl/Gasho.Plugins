// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What a view asks of its screen (WIT ui-types.screen): a button for each.

use gasho_plugin::PluginError;
use gasho_plugin::tree::{Confirmation, Gap, NodeRef, Tree};
use gasho_plugin::view::{Notice, NoticeTone, Screen, Session, Worktree};

use crate::known::title_of;
use crate::places::{PAGE, PAGE_PANEL, SESSION_PANEL, WORKTREE_VIEW};
use crate::view::Scene;

const NO_SESSION: &str = "セッションがありません。";
const NO_WORKTREE: &str = "worktree がありません。";
const MESSAGE: &str = "部品の見本から送った文です。返事は要りません。";
/// The name under which the app keeps the count.
const KEPT: &str = "count";

pub fn draw<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let ask = |label: &str, name: &str| t.button(label, format!("ask-{name}"));
    let without = |b: NodeRef<'t>, missing: bool, why: &str| b.when(missing, |b| b.disabled().tooltip(why));
    let of_session = |label: &str, name: &str| without(ask(label, name), s.session().is_none(), NO_SESSION);
    let of_worktree = |label: &str, name: &str| without(ask(label, name), s.worktree().is_none(), NO_WORKTREE);
    // What reaches the session asks first, and says which one.
    let session = s.session().map(title_of).unwrap_or_default();
    let confirm = |text: &str| Confirmation::new(text).detail(format!("セッション：{session}"));

    let go = t.row([
        ask("ページを開く", "open-page"),
        ask("横のパネルを開く", "open-panel"),
        of_session("セッションを開く", "open-session"),
        of_session("セッションのパネルを開く", "open-session-panel"),
        of_worktree("worktree の画面を開く", "open-worktree-view"),
        ask("https のリンクを開く", "open-url"),
        ask("Gasho のホーム", "gasho-home"),
        ask("このプラグインの設定", "gasho-settings"),
        ask("プラグインの画面", "gasho-plugins"),
    ]);
    let replace = t.row([
        ask("ページを置き換える", "replace-page"),
        ask("パネルを置き換える", "replace-panel"),
        of_worktree("worktree の画面を置き換える", "replace-worktree-view"),
        ask("パネルを閉じる", "close-panel"),
    ]);
    let tell = t.row([
        ask("短い知らせ", "toast"),
        ask("知らせ（info）", "notify-info"),
        ask("知らせ（success）", "notify-success"),
        ask("知らせ（warning）", "notify-warning"),
        ask("知らせ（error、ボタンつき）", "notify-error"),
        ask("3 秒あとの知らせ", "later"),
        ask("文を写す", "copy-text"),
    ]);
    let keep = t.row([ask("数を 1 つ足して覚える", "keep"), ask("忘れる", "forget")]);
    let session = t.row([
        of_session("文を送る", "send-input").confirm(confirm("このセッションに、本当に文を送りますか")),
        of_session("ターミナルを終える", "end-terminal")
            .danger()
            .confirm(confirm("このセッションのターミナルのシェルを、本当に終えますか")),
    ]);
    let kept = s.context.app.kept(KEPT).unwrap_or_else(|| "なし".into());
    t.column([
        t.section("行く", [go]),
        t.section("置き換える（戻る先を足さない）", [replace, now(t, s)]),
        t.section("知らせる・写す", [tell]),
        t.section("この端末に覚える", [t.text(format!("覚えている数：{kept}")), keep]),
        t.section("セッションに届くもの", [session]),
    ])
    .gap(Gap::Large)
}

/// What the view shows for now, and what it was told (`view.update`).
fn now<'t>(t: &'t Tree, s: &Scene) -> NodeRef<'t> {
    let params = |all: &[(String, String)]| {
        let all: Vec<_> = all.iter().map(|(name, value)| format!("{name}={value}")).collect();
        if all.is_empty() {
            "なし".to_owned()
        } else {
            all.join(" ")
        }
    };
    let app = &s.context.app;
    let updates = match &s.state.updated {
        Some((count, before)) => format!("変わった回数：{count}（前の引数：{}）", params(before)),
        None => "変わった回数：0".into(),
    };
    t.rows([
        t.item(format!("引数：{}", params(&s.context.params))),
        t.item(updates),
        t.item(format!("場所：{} / {}", s.context.slot, s.context.id)),
        t.item(format!(
            "アプリ：{}、狭い画面：{}、見えている：{}、UTC との差：{} 分",
            app.kind, app.narrow, app.visible, app.utc_offset
        ))
        .wrap(),
    ])
}

/// Asks it of the screen.
pub fn ask(name: &str, s: &Scene, screen: &Screen) -> Result<(), PluginError> {
    let no = |why: &str| PluginError::user(why);
    let session = || -> Result<&Session, PluginError> { s.session().ok_or_else(|| no(NO_SESSION)) };
    let worktree = || -> Result<&Worktree, PluginError> { s.worktree().ok_or_else(|| no(NO_WORKTREE)) };
    // A place that is replaced shows this again, with another count.
    let count = s.state.events.count.to_string();
    let again = [
        ("kind".to_owned(), "asks".to_owned()),
        ("count".to_owned(), count.clone()),
    ];
    let other = [("kind".to_owned(), "layout".to_owned())];
    let panel = match s.context.slot.as_str() {
        "session-panel" => SESSION_PANEL,
        _ => PAGE_PANEL,
    };
    let notice = |tone| Notice::default().tone(tone).detail("2 行目の文です");
    match name {
        "open-page" => screen.open_page(PAGE, &other),
        "open-panel" => screen.open_panel(panel, &other),
        "open-session" => session().map(|s| screen.open_session(&s.machine, &s.id))?,
        "open-session-panel" => {
            session().map(|s| screen.open_session_panel(&s.machine, &s.id, SESSION_PANEL, &other))?;
        }
        "open-worktree-view" => {
            worktree().map(|w| screen.open_worktree_view(&w.machine, &w.path, WORKTREE_VIEW, &other))?;
        }
        "open-url" => screen.open_url("https://example.com"),
        "gasho-home" => screen.open_gasho("home"),
        "gasho-settings" => screen.open_gasho("settings"),
        "gasho-plugins" => screen.open_gasho("plugins"),
        "replace-page" => screen.replace_page(PAGE, &again),
        "replace-panel" => screen.replace_panel(panel, &again),
        "replace-worktree-view" => {
            worktree().map(|w| screen.replace_worktree_view(&w.machine, &w.path, WORKTREE_VIEW, &again))?;
        }
        "close-panel" => screen.close_panel(),
        "toast" => screen.toast("短い知らせです"),
        "notify-info" => screen.notify("info の知らせです", notice(NoticeTone::Info)),
        "notify-success" => screen.notify("success の知らせです", notice(NoticeTone::Success)),
        "notify-warning" => screen.notify("warning の知らせです", notice(NoticeTone::Warning)),
        "notify-error" => {
            let notice = notice(NoticeTone::Error).action("元に戻す", "undo");
            screen.notify("error の知らせです", notice);
        }
        "copy-text" => screen.copy_text("画面への頼みで写した文"),
        "keep" => {
            let kept = s.context.app.kept(KEPT).and_then(|k| k.parse::<u32>().ok());
            screen.keep(KEPT, Some(&(kept.unwrap_or(0) + 1).to_string()));
        }
        "forget" => screen.keep(KEPT, None),
        "send-input" => session().and_then(|s| screen.send_input(&s.machine, &s.id, MESSAGE))?,
        "end-terminal" => session().and_then(|s| screen.end_terminal(&s.machine, &s.id))?,
        _ => return Err(PluginError::internal(format!("there is nothing to ask called {name}"))),
    }
    Ok(())
}
