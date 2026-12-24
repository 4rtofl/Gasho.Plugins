// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The questions the work on the pull requests asks the person, one line of them for every screen: the first is on all
//! of them, and once it is answered on one, it is gone from the others too and the next one shows. The work waits for its
//! answer, also while no screen is open.

use std::cell::RefCell;

use gasho_plugin::part_static;
use gasho_plugin::tree::{EventValue, NodeRef, Tone, Tree, UiEvent};
use gasho_plugin::view::Session;

use crate::hub::listing::{CleanupKind, PrWorktree};
use crate::hub::told;
use crate::hub::work::WORK;
use crate::waiting::Shared;

/// The names of the actions, each followed by the id of its question.
const YES: &str = "answer-yes";
const NO: &str = "answer-no";
const CLEANUP: &str = "answer-cleanup";

/// What Claude Code reads at the top of a worktree, which a fork may have put there.
const PROJECT_FILES: &str = ".claude/・CLAUDE.md・CLAUDE.local.md・.mcp.json";

/// What would go with a worktree, as the daemon part's `remove` says it.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Removal {
    pub path: String,
    pub branch: Option<String>,
    pub removed: bool,
    /// What no commit holds, the first of it.
    pub files: Vec<String>,
    pub file_count: usize,
    /// What the person agrees to with `files`.
    pub token: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum About {
    /// Claude Code does not trust the folder a session is to start in.
    Trust {
        path: String,
        warnings: Vec<String>,
        /// What else a yes means.
        note: Option<&'static str>,
    },
    /// A session is to start in a fork's code: Claude Code asks nothing there (it trusts the worktree as it trusts the
    /// primary checkout).
    Fork {
        number: u32,
        title: String,
        author: Option<String>,
        path: String,
        /// Those of PROJECT_FILES the worktree has.
        files: Vec<String>,
    },
    /// A review worktree is to be removed.
    Remove {
        machine: String,
        worktree: PrWorktree,
        removal: Removal,
    },
    /// The Agent is to merge it, or to send it back.
    Ask {
        kind: CleanupKind,
        number: u32,
        title: String,
        worktree: PrWorktree,
        /// What it will do.
        steps: Vec<String>,
        /// Why the worktree cannot be removed once it is done.
        cannot: Option<&'static str>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    No,
    Yes {
        /// "終わったら worktree を片付ける".
        cleanup: bool,
    },
}

struct Question {
    id: u64,
    about: About,
    cleanup: bool,
    answer: Shared<Answer>,
}

#[derive(Default)]
struct Line {
    last: u64,
    questions: Vec<Question>,
}

part_static! {
    static LINE: RefCell<Line> = RefCell::default();
}

/// Asks the person, on every screen, once the questions before it are answered.
pub async fn ask(about: About) -> Answer {
    let answer = LINE.with(|l| {
        let mut l = l.borrow_mut();
        l.last += 1;
        let question = Question {
            id: l.last,
            cleanup: !matches!(about, About::Ask { cannot: Some(_), .. }),
            about,
            answer: Shared::default(),
        };
        let answer = question.answer.clone();
        l.questions.push(question);
        answer
    });
    told::tell(WORK);
    answer.get().await
}

/// A press in the dialog of a question; false when `event` is of something else. One answered already on another screen
/// is not answered again, nor the one after it with it.
pub fn handle(event: &UiEvent) -> bool {
    let Some((name, id)) = event.action.split_once(' ') else {
        return false;
    };
    if ![YES, NO, CLEANUP].contains(&name) {
        return false;
    }
    let answered = LINE.with(|l| {
        let mut l = l.borrow_mut();
        let at = l.questions.iter().position(|q| q.id.to_string() == id)?;
        if name == CLEANUP {
            l.questions[at].cleanup = event.value == EventValue::Flag(true);
            return None;
        }
        let q = l.questions.remove(at);
        let answer = match name {
            YES => Answer::Yes { cleanup: q.cleanup },
            _ => Answer::No,
        };
        Some((q.answer, answer))
    });
    if let Some((to, answer)) = answered {
        to.give(answer);
    }
    told::tell(WORK);
    true
}

/// The dialog of the first question, if there is one. `sessions`: those of every working server.
pub fn draw<'t>(t: &'t Tree, sessions: &[Session]) -> Option<NodeRef<'t>> {
    LINE.with(|l| {
        let l = l.borrow();
        let q = l.questions.first()?;
        let d = q.about.draw(t, q, sessions);
        let no = format!("{NO} {}", q.id);
        Some(
            t.dialog(d.title, d.children)
                .actions([
                    t.button(d.no, no.as_str()),
                    t.button(d.yes, format!("{YES} {}", q.id)).primary(),
                ])
                .on_close(no)
                .key(format!("question {}", q.id)),
        )
    })
}

struct Drawn<'t> {
    title: &'static str,
    children: Vec<NodeRef<'t>>,
    no: &'static str,
    yes: &'static str,
}

fn warn<'t>(t: &'t Tree, text: impl Into<String>) -> NodeRef<'t> {
    t.text(text).small().tone(Tone::Warning)
}

pub fn folder_name(path: &str) -> &str {
    path.split('/').rfind(|s| !s.is_empty()).unwrap_or(path)
}

impl About {
    fn draw<'t>(&self, t: &'t Tree, q: &Question, sessions: &[Session]) -> Drawn<'t> {
        let small = |text: String| t.text(text).small();
        match self {
            Self::Trust { path, warnings, note } => {
                let what = "Claude Code は、このフォルダーをまだ信頼していません。信頼すると、セッションはこのフォルダーのファイルを読み書きし、コマンドを実行できます。";
                let mut children = vec![small(what.into())];
                children.extend(note.map(|n| small(n.into())));
                children.push(t.code(path));
                children.extend(warnings.iter().map(|w| warn(t, format!("・{w}"))));
                Drawn {
                    title: "このフォルダーを信頼しますか",
                    children,
                    no: "やめる",
                    yes: "信頼して起動する",
                }
            }
            Self::Fork {
                number,
                title,
                author,
                path,
                files,
            } => {
                let whose = author.as_ref().map(|a| format!("{a} の ")).unwrap_or_default();
                let mut children = vec![
                    small(format!(
                        "#{number}「{title}」は、{whose}fork からの Pull request です。Claude Code はこのフォルダーを確かめずに信頼し、fork が置いた設定（.claude/ の hooks はコマンドを実行します）や CLAUDE.md を読みます。"
                    )),
                    t.code(path),
                ];
                if files.is_empty() {
                    children.push(small(format!("worktree の一番上に {PROJECT_FILES} はありません。")));
                } else {
                    let what = "この worktree の一番上にあるもの。中身を確かめてから起動してください。";
                    children.push(warn(t, what));
                    children.extend(files.iter().map(|f| warn(t, format!("・{f}")).mono()));
                }
                Drawn {
                    title: "fork のコードでセッションを起動しますか",
                    children,
                    no: "起動しない",
                    yes: "起動する",
                }
            }
            Self::Remove {
                machine,
                worktree: wt,
                removal,
            } => {
                let what = if wt.missing {
                    "フォルダーはもうありません。git に残っている worktree の登録"
                } else {
                    "worktree のフォルダー"
                };
                let branch = if wt.branch.is_some() {
                    "とローカルのブランチ"
                } else {
                    ""
                };
                let changes = if wt.missing {
                    ""
                } else {
                    "git が追跡しているファイルの変更と、"
                };
                let mut children = vec![small(format!(
                    "{what}{branch}を消します。{changes}push していない commit は無いことを確かめました。"
                ))];
                let count = removal.file_count;
                if count > 0 {
                    children.push(warn(t, format!("git が追跡していないファイル（追跡していないものと、.gitignore で無視されたもの）が {count} 件あり、一緒に消えます。")));
                    let mut files = vec![t.code(removal.files.join("\n"))];
                    if count > removal.files.len() {
                        files.push(small(format!("ほか {} 件", count - removal.files.len())));
                    }
                    children.push(t.scroll(t.column(files), Some(160)).key("files"));
                }
                children.push(t.text(format!("フォルダー：{}", wt.path)).mono());
                children.extend(wt.branch.iter().map(|b| t.text(format!("ブランチ：{b}")).mono()));
                let running = crate::hub::actions::sessions_in(sessions, machine, &wt.path).len();
                if running > 0 {
                    children.push(warn(t, format!("このフォルダーで、Gasho のセッションが {running} 個動いています。片付けても、セッションは止まりません。")));
                }
                Drawn {
                    title: "worktree を片付けますか",
                    children,
                    no: "やめる",
                    yes: if count > 0 {
                        "ファイルも消して片付ける"
                    } else {
                        "片付ける"
                    },
                }
            }
            Self::Ask {
                kind,
                number,
                title,
                worktree: wt,
                steps,
                cannot,
            } => {
                let (heading, yes, done) = match kind {
                    CleanupKind::Merge => ("Agent にマージを頼みますか", "マージを頼む", "マージされたら"),
                    CleanupKind::SendBack => (
                        "Agent に差し戻しを頼みますか",
                        "差し戻しを頼む",
                        "request changes のレビューが付いたら",
                    ),
                };
                let mut children = vec![small(format!(
                    "#{number}「{title}」の worktree のセッションに指示を送ります。セッションが作業中なら、終わってから入力されます。"
                ))];
                let steps = steps.iter().enumerate().map(|(i, s)| small(format!("{}. {s}", i + 1)));
                children.push(t.card([t.column(steps)]));
                if *kind == CleanupKind::Merge {
                    let where_ = "マージ方法とブランチを消すかは、設定で変えられます。";
                    children.push(small(where_.into()));
                }
                let branch = if wt.branch.is_some() {
                    "とローカルのブランチ"
                } else {
                    ""
                };
                let hint = cannot.map(str::to_owned).unwrap_or_else(|| format!(
                    "{done}、セッションの作業が終わるのを待って、{}{branch}を消し、中のセッションも終わらせます。未コミットの変更か push していない commit があれば、消さずに行に理由を出します。",
                    folder_name(&wt.path)
                ));
                children.push(
                    t.checkbox("cleanup", "終わったら worktree を片付ける", q.cleanup)
                        .hint(hint)
                        .on_change(format!("{CLEANUP} {}", q.id))
                        .when(cannot.is_some(), NodeRef::disabled),
                );
                Drawn {
                    title: heading,
                    children,
                    no: "やめる",
                    yes,
                }
            }
        }
    }
}
