// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The conversation, as GitHub's page shows it: the body at the top, under it what of the rest could not be read, and
//! then the comments, the reviews and the changes of state, newest first. A long one shows its newest entries, and the
//! older ones when asked, as long as a tree has room for them ([`super::look::Room`]).

use gasho_plugin::gh::{CloseReason, ReviewState, parts};
use gasho_plugin::tree::{Icon, NodeRef, Tone, Tree};

use super::look::{Scope, ago, line, picture, who};
use super::model::{Change, Comment, Event, Item, Reaction, ReactionContent, Review, ReviewMeta};
use super::thread;
use crate::gh::Kind;

/// How many entries show at first, and how many more each time.
pub const PAGE: usize = 50;
pub const SHOW_OLDER: &str = "older";
pub const HIDE_BOTS: &str = "hide-bots";
pub const SHOW_BOTS: &str = "show-bots";

/// How the person looks at the conversation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub entries: usize,
    pub hide_bots: bool,
}

/// Something of the conversation, and when it happened.
struct Entry<'a> {
    at: &'a str,
    what: What<'a>,
}

enum What<'a> {
    Event(usize, &'a Event),
    Comment(usize, &'a Comment),
    /// Comments of bots, one after another, that are not shown.
    Hidden(Vec<&'a Comment>),
    Review(usize, &'a Review, Option<&'a ReviewMeta>),
    /// A review of replies only, in threads that other reviews show.
    Replies(usize, &'a Review, &'a ReviewMeta),
}

impl What<'_> {
    /// Among those of the same moment.
    fn order(&self) -> u8 {
        match self {
            Self::Event(..) => 0,
            Self::Comment(..) | Self::Hidden(_) => 1,
            Self::Review(..) | Self::Replies(..) => 2,
        }
    }
}

pub fn conversation<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, shown: Shown) -> NodeRef<'t> {
    let mut parts = vec![body(t, s, item)];
    let warn = |what: &str, why: &str| t.callout(Tone::Warning, format!("{what}：{why}"), NO_ACTIONS);
    if let Some(e) = &s.page.events.error {
        parts.push(warn("ラベル・担当・閉じた・開き直したの記録を読めませんでした", e));
    }
    if let Some(e) = &s.page.meta.error {
        parts.push(warn(
            "リアクションと、コメントの編集・削除・bot を隠すのに使う情報を読めませんでした",
            e,
        ));
    }
    let entries = entries(s, item, shown.hide_bots);
    let mut drawn = 0;
    while drawn < entries.len().min(shown.entries) && s.room.is_left(t) {
        parts.push(entry(t, s, item, &entries[drawn]));
        drawn += 1;
    }
    if drawn < entries.len() {
        parts.push(if drawn < shown.entries {
            t.text("これより古いものは GitHub で読めます。").small()
        } else {
            t.button("古いものを出す", SHOW_OLDER).icon("history")
        });
    } else {
        parts.extend(left_out(t, "コメント", item.comments_left_out));
        parts.extend(left_out(t, "レビュー", item.reviews_left_out));
    }
    t.column(parts)
}

const NO_ACTIONS: [NodeRef<'static>; 0] = [];

fn left_out<'t>(t: &'t Tree, what: &str, count: u32) -> Option<NodeRef<'t>> {
    let words = format!("古い{what} {count} 件は省いています。GitHub で読めます。");
    (count > 0).then(|| line(t, [t.icon("history"), t.text(words).small()]))
}

/// Newest first.
fn entries<'a>(s: &Scope<'a>, item: &'a Item, hide_bots: bool) -> Vec<Entry<'a>> {
    let events = s.page.events.value.as_deref().into_iter().flatten();
    let events = events.enumerate().map(|(i, e)| Entry {
        at: &e.at,
        what: What::Event(i, e),
    });
    let mut all: Vec<Entry<'a>> = events.collect();
    let meta = s.page.meta.value.as_deref();
    let mut hidden: Vec<&Comment> = Vec::new();
    for (i, c) in item.comments.iter().enumerate() {
        if hide_bots && is_bot(s, c) {
            hidden.push(c);
            continue;
        }
        all.extend(run_of(&mut hidden));
        all.push(Entry {
            at: &c.created_at,
            what: What::Comment(i, c),
        });
    }
    all.extend(run_of(&mut hidden));
    // A review not submitted yet is gh's login's own draft, which no one else sees.
    let meta_of = |r: &Review| {
        let id = r.id.as_deref().filter(|_| r.state != ReviewState::Pending)?;
        meta?.reviews.iter().find(|m| m.id == id)
    };
    // One that held only comments on lines, deleted since, has nothing left to show.
    let is_shown = |r: &Review| {
        !r.body.trim().is_empty()
            || r.state != ReviewState::Commented
            || meta_of(r).is_none_or(|m| m.line_comments != 0)
    };
    let reviews: Vec<(usize, &Review)> = item.reviews.iter().enumerate().filter(|(_, r)| is_shown(r)).collect();
    let shows = |id: &str| reviews.iter().any(|(_, r)| r.id.as_deref() == Some(id));
    all.extend(reviews.iter().map(|&(i, r)| {
        let m = meta_of(r);
        // GitHub adds a reply to a thread as a review of its own, and shows it in the thread only. The review the thread
        // is under may be one of the old ones left out: this one shows then as the others.
        let only_replies = |m: &&ReviewMeta| {
            r.body.trim().is_empty()
                && r.state == ReviewState::Commented
                && m.threads.is_empty()
                && m.line_comments > 0
                && m.replies.len() == m.line_comments as usize
                && m.replies.iter().all(|reply| shows(&reply.review))
        };
        Entry {
            at: &r.submitted_at,
            what: match m.filter(only_replies) {
                Some(m) => What::Replies(i, r, m),
                None => What::Review(i, r, m),
            },
        }
    }));
    all.sort_by(|a, b| b.at.cmp(a.at).then(a.what.order().cmp(&b.what.order())));
    all
}

/// The entry of the comments hidden since the last one that shows: where the run starts when read newest first.
fn run_of<'a>(hidden: &mut Vec<&'a Comment>) -> Option<Entry<'a>> {
    let at = &hidden.last()?.created_at;
    Some(Entry {
        at,
        what: What::Hidden(std::mem::take(hidden)),
    })
}

fn is_bot(s: &Scope<'_>, c: &Comment) -> bool {
    meta_of(s, c).is_some_and(|m| m.bot)
}

fn meta_of<'a>(s: &Scope<'a>, c: &Comment) -> Option<&'a super::model::CommentMeta> {
    let url = c.url.as_deref()?;
    s.page.meta.value.as_deref()?.comments.iter().find(|m| m.url == url)
}

fn entry<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, e: &Entry<'_>) -> NodeRef<'t> {
    match &e.what {
        What::Event(i, event) => change(t, item.kind, event).key(format!("event{i}")),
        What::Comment(i, c) => comment(t, s, c).key(key(&c.url, "comment", &c.created_at, *i)),
        What::Hidden(run) => hidden(t, run),
        What::Review(i, r, m) => review(t, s, item, r, *m).key(key(&r.id, "review", &r.submitted_at, *i)),
        What::Replies(i, r, m) => replies(t, s, r, m).key(key(&r.id, "review", &r.submitted_at, *i)),
    }
}

/// Not only its place in the list: one deleted would hand its folding to the next one.
fn key(id: &Option<String>, what: &str, at: &str, i: usize) -> String {
    id.clone().unwrap_or_else(|| format!("{what}{at}{i}"))
}

fn body<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> NodeRef<'t> {
    let given = s.page.meta.value.as_ref().and_then(|m| reactions(t, &m.reactions));
    let text = s.text(&item.body);
    s.post(item.author.as_deref(), &item.created_at, &text)
        .says("が作成")
        .empty("説明はありません。")
        .children(given)
        .foldable()
        .key("body")
        .draw(t)
}

fn comment<'t>(t: &'t Tree, s: &Scope<'_>, c: &Comment) -> NodeRef<'t> {
    let meta = meta_of(s, c);
    let bot = meta.is_some_and(|m| m.bot);
    let hide = || t.button("", HIDE_BOTS).icon("eye-off").ghost();
    let text = s.text(if c.minimized { "" } else { &c.body });
    s.post(c.author.as_deref(), &c.created_at, &text)
        .says("がコメント")
        .head(bot.then(|| t.badge("bot").icon("bot")))
        .trailing(bot.then(|| hide().tooltip("bot のコメントを隠す")))
        .hidden(c.minimized)
        .children(meta.filter(|_| !c.minimized).and_then(|m| reactions(t, &m.reactions)))
        .url(c.url.as_deref())
        .foldable()
        .draw(t)
}

fn hidden<'t>(t: &'t Tree, run: &[&Comment]) -> NodeRef<'t> {
    let mut authors: Vec<&str> = Vec::new();
    for c in run {
        let author = who(c.author.as_deref());
        if !authors.contains(&author) {
            authors.push(author);
        }
    }
    let words = format!(
        "bot のコメント {} 件を隠しています（{}）",
        run.len(),
        authors.join("、")
    );
    let first = run[0].url.as_ref().unwrap_or(&run[0].created_at);
    let show = t.button("表示する", SHOW_BOTS).ghost();
    line(t, [t.icon("bot"), t.text(words).small(), show]).key(format!("bots-{first}"))
}

/// A change of the item, in one line.
fn change<'t>(t: &'t Tree, kind: Kind, e: &Event) -> NodeRef<'t> {
    let icon = |name: &str| Icon::new(name);
    let actor = who(e.actor.as_deref());
    let self_assigned = e.assignee == e.actor;
    let (icon, words) = match e.change {
        Change::Labeled | Change::Unlabeled => {
            let end = match e.change {
                Change::Labeled => "を付けました",
                _ => "を外しました",
            };
            let label = e.label.as_ref().map(|l| parts::label(t, l));
            let words = [t.text(format!("{actor} がラベル")).small()].into_iter().chain(label);
            let parts = [t.icon("tag")].into_iter().chain(words);
            return line(t, parts.chain([t.text(end).small(), ago(t, &e.at)]));
        }
        Change::Assigned if self_assigned => (icon("user-plus"), "が自分を担当にしました".into()),
        Change::Assigned => {
            let words = format!("が {} を担当にしました", who(e.assignee.as_deref()));
            (icon("user-plus"), words)
        }
        Change::Unassigned if self_assigned => (icon("user-minus"), "が自分を担当から外しました".into()),
        Change::Unassigned => {
            let words = format!("が {} を担当から外しました", who(e.assignee.as_deref()));
            (icon("user-minus"), words)
        }
        Change::Closed if kind == Kind::Pulls => {
            let icon = icon("git-pull-request-closed").tone(Tone::Danger);
            (icon, "が閉じました".into())
        }
        Change::Closed => match e.state_reason {
            Some(CloseReason::NotPlanned) => (icon("circle-slash"), "が閉じました（対応しない）".into()),
            Some(CloseReason::Duplicate) => (icon("circle-slash"), "が閉じました（重複）".into()),
            _ => {
                let icon = icon("circle-check").tone(Tone::Merged);
                (icon, "が閉じました（完了）".into())
            }
        },
        Change::Reopened => {
            let icon = icon("circle-dot").tone(Tone::Success);
            (icon, "が開き直しました".to_owned())
        }
        Change::Merged => (icon("git-merge").tone(Tone::Merged), "がマージしました".into()),
    };
    let words = t.text(format!("{actor} {words}")).small();
    line(t, [t.icon(icon), words, ago(t, &e.at)])
}

fn read_on_github<'t>(t: &'t Tree, url: &str) -> NodeRef<'t> {
    t.link("GitHub で読む", url).icon("external-link")
}

fn review<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, r: &Review, m: Option<&ReviewMeta>) -> NodeRef<'t> {
    let on_lines = m.map_or(0, |m| m.line_comments);
    let count = format!("コードの行に {on_lines} 件");
    let is_empty = r.body.trim().is_empty();
    // Without its count: not among the latest 100 reviews, or the conversation's read is not done.
    let elsewhere = format!("コードの行へのコメントは [GitHub]({}/files) で読めます。", item.url);
    let is_elsewhere = is_empty && on_lines == 0 && r.state == ReviewState::Commented;
    let text = s.text(if is_elsewhere { &elsewhere } else { &r.body });
    let mut parts = Vec::new();
    if let Some(m) = m {
        if on_lines > 0 {
            // In place of the text of one that has none.
            let count = (!is_empty).then(|| t.text(&count).muted());
            let link = m.url.as_deref().map(|u| read_on_github(t, u));
            parts.push(line(t, count.into_iter().chain(link)));
        }
        parts.extend(thread::threads(t, s, &m.threads, m.url.as_deref()));
        parts.extend(reactions(t, &m.reactions));
    }
    s.post(r.author.as_deref(), &r.submitted_at, &text)
        .says("がレビュー")
        .look(parts::review(r.state))
        .empty(if on_lines > 0 { &count } else { "（本文なし）" })
        .children(parts)
        .foldable()
        .draw(t)
}

fn replies<'t>(t: &'t Tree, s: &Scope<'_>, r: &Review, m: &ReviewMeta) -> NodeRef<'t> {
    let author = r.author.as_deref();
    let mut parts = vec![t.icon("message-square-reply")];
    parts.extend(picture(t, s.avatar(author)));
    parts.push(t.text(format!("{} が行へのコメントに返信", who(author))).small());
    // The first reply in each file, on GitHub.
    let mut paths: Vec<&str> = Vec::new();
    for reply in &m.replies {
        if !paths.contains(&&*reply.path) {
            paths.push(&reply.path);
            parts.extend([t.text(&reply.path).mono(), read_on_github(t, &reply.url)]);
        }
    }
    parts.push(ago(t, &r.submitted_at));
    line(t, parts)
}

fn emoji(content: ReactionContent) -> &'static str {
    match content {
        ReactionContent::ThumbsUp => "👍",
        ReactionContent::ThumbsDown => "👎",
        ReactionContent::Laugh => "😄",
        ReactionContent::Hooray => "🎉",
        ReactionContent::Confused => "😕",
        ReactionContent::Heart => "❤️",
        ReactionContent::Rocket => "🚀",
        ReactionContent::Eyes => "👀",
    }
}

/// Who gave it, as GitHub's tooltip says: the first ones by name, then how many more.
fn reactors(r: &Reaction) -> String {
    let others = r.count.saturating_sub(r.users.len() as u32);
    let named = r.users.join("、");
    let who = match others {
        _ if r.users.is_empty() => format!("{} 人", r.count),
        0 => named,
        _ => format!("{named} ほか {others} 人"),
    };
    format!("{who} が {} を付けました", emoji(r.content))
}

/// Those someone gave: the ones gh's login gave are set off.
fn reactions<'t>(t: &'t Tree, given: &[Reaction]) -> Option<NodeRef<'t>> {
    let badge = |r: &Reaction| {
        t.badge(format!("{} {}", emoji(r.content), r.count))
            .tooltip(reactors(r))
            .when(r.mine, |b| b.tone(Tone::Accent))
    };
    (!given.is_empty()).then(|| t.row(given.iter().map(badge)))
}
