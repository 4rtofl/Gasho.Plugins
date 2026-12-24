// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A thread of comments on lines of the code, under the review that starts it, as GitHub's Conversation tab shows it: the
//! file and its lines, the end of the diff, and the first comment with its replies, oldest first. A resolved or outdated
//! one starts folded, and folds once a read again finds it so.

use gasho_plugin::tree::{NodeRef, Target, Tone, Tree};

use super::look::{Scope, line};
use super::model::{DiffLine, LineComment, LineKind, Thread};

/// "3〜5 行目（変更前）"
fn lines(of: &Thread) -> String {
    let Some(line) = of.line else {
        return "ファイルへのコメント".into();
    };
    let lines = match of.start_line {
        Some(start) => format!("{start}〜{line} 行目"),
        None => format!("{line} 行目"),
    };
    // The numbers of the diff's left column.
    if of.old {
        format!("{lines}（変更前）")
    } else {
        lines
    }
}

/// Those the tree has room for: the rest are on GitHub.
pub fn threads<'t>(t: &'t Tree, s: &Scope<'_>, all: &[Thread], url: Option<&str>) -> Vec<NodeRef<'t>> {
    let mut parts = Vec::new();
    for of in all {
        if !s.room.is_left(t) {
            let rest = t.text(format!(
                "残りの {} か所へのコメントは GitHub で読めます。",
                all.len() - parts.len()
            ));
            let link = url.map(|url| t.link("GitHub", url));
            parts.push(line(t, [rest.small()].into_iter().chain(link)));
            break;
        }
        parts.push(thread(t, s, of));
    }
    parts
}

fn thread<'t>(t: &'t Tree, s: &Scope<'_>, of: &Thread) -> NodeRef<'t> {
    let first = of.comments.first();
    let resolved = of.resolved.then(|| t.badge("解決済み").tone(Tone::Success));
    let outdated = of.outdated.then(|| {
        t.badge("古いコード")
            .tone(Tone::Warning)
            .tooltip("コメントのあとで、この行のコードが変わりました（GitHub の Outdated）")
    });
    let open = first.map(|c| {
        t.button("", Target::url(&c.url))
            .icon("external-link")
            .ghost()
            .tooltip("GitHub で開く")
    });
    let mut parts = Vec::new();
    if !of.diff.is_empty() {
        s.room.take(of.diff.iter().map(|l| l.text.len()).sum());
        parts.push(diff(t, &of.diff));
    }
    let shown = of.comments.iter().take_while(|_| s.room.is_left(t));
    let comments: Vec<_> = shown.map(|c| comment(t, s, c)).collect();
    let more = of.more as usize + of.comments.len() - comments.len();
    parts.push(t.column(comments));
    if let Some(first) = first.filter(|_| more > 0) {
        parts.push(t.markdown(format!("ほかの返信 {more} 件は [GitHub]({}) で読めます。", first.url)));
    }
    t.disclosure(format!("{} の{}", of.path, lines(of)), parts)
        .icon("code")
        .trailing(resolved.into_iter().chain(outdated).chain(open))
        .when(!of.resolved && !of.outdated, NodeRef::open)
        .key(format!("thread-{}", first.map_or(&of.path, |c| &c.url)))
}

/// Its lines with their numbers before and after the change, as GitHub's colors set them off.
fn diff<'t>(t: &'t Tree, lines: &[DiffLine]) -> NodeRef<'t> {
    let numbers = lines.iter().flat_map(|l| [l.old, l.new]).flatten();
    let width = numbers.max().unwrap_or_default().to_string().len();
    let text = lines.iter().map(|l| {
        let number = |n: Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
        let mark = match l.kind {
            LineKind::Add => '+',
            LineKind::Del => '−',
            LineKind::Same => ' ',
        };
        format!("{:>width$} {:>width$} {mark} {}", number(l.old), number(l.new), l.text)
    });
    let code = t.code(text.collect::<Vec<_>>().join("\n"));
    lines.iter().enumerate().fold(code, |code, (i, l)| match l.kind {
        LineKind::Add => code.line_tone(i as u32, Tone::Success),
        LineKind::Del => code.line_tone(i as u32, Tone::Danger),
        LineKind::Same => code,
    })
}

fn comment<'t>(t: &'t Tree, s: &Scope<'_>, c: &LineComment) -> NodeRef<'t> {
    let text = s.text(if c.minimized { "" } else { &c.body });
    s.post(c.author.as_deref(), &c.created_at, &text)
        .hidden(c.minimized)
        .key(&c.url)
        .draw(t)
}
