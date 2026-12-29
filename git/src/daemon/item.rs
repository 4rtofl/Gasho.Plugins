// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! One issue or pull request, as a panel: how it stands, its text, its conversation (comments and reviews, the oldest
//! first) and, of a pull request, its branches, size, checks and changed files.
//!
//! A tree takes 4 MiB and 10,000 nodes: of a long conversation, the end shows, and what is before it when the person asks
//! for it, up to [`MOST`] at once.

use std::cell::{Cell, RefCell};
use std::ops::Range;

use gasho_plugin::gh::parts;
use gasho_plugin::js;
use gasho_plugin::reads::{Reads, Watch};
use gasho_plugin::tree::{NodeRef, Target, Tone, Tree, UiEvent};
use gasho_plugin::view::{Context, ViewContext};
use gasho_plugin::{PluginError, invalidate};

use super::gh::{Detail, Pull, Repo};
use super::list::{branches, time};
use super::{is_item, kind_of, read_item, repo_in};
use crate::place::{Kind, params, repos_of, with};

type Key = (Repo, Kind, u32);

/// How much of the conversation shows at first, and is added at a time, in bytes of the tree.
const PAGE: usize = 1024 * 1024;
/// How much of it shows at once, beside the text of the issue (60,000 characters at most), its files and its checks.
const MOST: usize = 2 * PAGE + PAGE / 2;
/// What a post takes in the tree besides its text: about ten nodes. With it, [`MOST`] is some 650 posts at most.
const POST: usize = 4_000;

gasho_plugin::part_static! {
    static ITEMS: Reads<Key, Detail> = Reads::new(|(repo, kind, number): Key, fresh| async move {
        read_item(&repo, kind, number, fresh).await
    }).keep(8);
}

pub struct ItemPanel {
    instance: String,
    context: Context,
    item: Watch<Key, Detail>,
    /// How many pages of the conversation the person asked for, from its end.
    pages: Cell<usize>,
    /// What these pages are of.
    of: RefCell<Option<Key>>,
}

/// What the panel is of.
struct Asked {
    kind: Kind,
    /// None: the param is no number of one.
    number: Option<u32>,
    /// The param `repo`, or the first one of the folder, when that holds repositories.
    inside: Option<String>,
    repo: Result<Repo, PluginError>,
}

impl Asked {
    fn of(context: &ViewContext) -> Self {
        let session = context.session.clone().unwrap_or_default();
        let inside = if session.repos.is_empty() {
            None
        } else {
            let first = || repos_of(&session).into_iter().next()?.inside;
            context.param("repo").filter(|r| !r.is_empty()).or_else(first)
        };
        let repo = repo_in(&session, inside.as_deref().unwrap_or(""));
        let number = js::number(&context.param("number").unwrap_or_default());
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a whole number in range"
        )]
        let number = ((1.0..=1e9).contains(&number) && number.fract() == 0.0).then_some(number as u32);
        Self {
            kind: kind_of(context),
            number,
            inside,
            repo,
        }
    }

    fn key(&self) -> Option<Key> {
        Some((self.repo.as_ref().ok()?.clone(), self.kind, self.number?))
    }
}

/// None while the list shows.
fn key_of(context: &ViewContext) -> Option<Key> {
    if is_item(context) {
        Asked::of(context).key()
    } else {
        None
    }
}

impl ItemPanel {
    pub fn new(instance: String, context: Context) -> Self {
        let key = key_of(&context.get());
        let item = ITEMS.with(|r| r.watch(&instance, &context, key.clone()));
        Self {
            instance,
            context,
            item,
            pages: Cell::new(1),
            of: RefCell::new(key),
        }
    }

    pub fn update(&self) {
        let key = key_of(&self.context.get());
        self.item.update(&self.context, key.clone());
        if self.of.replace(key.clone()) != key {
            self.pages.set(1);
        }
    }

    pub fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let asked = Asked::of(&self.context.get());
        let item = self.item.latest();
        let key = asked.key();
        let title = match asked.number {
            Some(number) => format!("{} #{number}", asked.kind.name()),
            None => asked.kind.name().to_owned(),
        };
        let back = params(None, asked.inside.as_deref());
        let back = with(Target::panel(asked.kind.as_str()), back);
        let mut header = t.header(title).back(back);
        if let Ok(repo) = &asked.repo {
            header = header.subtitle(repo.path());
        }
        let place = match asked.kind {
            Kind::Issues => "issues",
            Kind::Pulls => "pull",
        };
        let url = match (&item.value, &key) {
            (Some(read), _) => Some(read.item.url.clone()),
            (None, Some((repo, _, number))) => Some(format!("{}/{place}/{number}", repo.url())),
            (None, None) => None,
        };
        let link = url.map(|url| t.button("GitHub", Target::url(url)).icon("external-link"));
        let reload = item.reload_button(t, "reload").when(key.is_none(), NodeRef::disabled);
        header.actions(link.into_iter().chain([reload]));

        let mut under = Vec::new();
        let danger = |why: &str| t.text(why).tone(Tone::Danger);
        if asked.number.is_none() {
            under.push(danger("番号が正しくありません。"));
        }
        if let Err(PluginError::User(why)) = &asked.repo {
            under.push(danger(why));
        }
        under.extend(item.status(t));
        if let Some(read) = &item.value {
            self.draw(t, read, &mut under);
        }
        let root = t.column(under);
        root.key(format!("item-{}-{}", asked.kind.as_str(), asked.number.unwrap_or(0)))
    }

    pub fn handle(&self, event: &UiEvent) {
        match event.action.as_str() {
            "reload" => self.item.reload(),
            "older" => self.turn(self.pages.get() + 1),
            "newer" => self.turn(self.pages.get().saturating_sub(1).max(1)),
            _ => {}
        }
    }

    fn turn(&self, pages: usize) {
        self.pages.set(pages);
        invalidate(&self.instance);
    }

    fn draw<'t>(&self, t: &'t Tree, read: &Detail, under: &mut Vec<NodeRef<'t>>) {
        let item = &read.item;
        under.push(t.text(&item.title).heading());
        let look = match read.kind {
            Kind::Issues => parts::issue(read.state, read.reason),
            Kind::Pulls => parts::pull(read.state, item.draft),
        };
        let mut about = vec![look.badge(t)];
        let author = item.author.as_deref().unwrap_or("不明");
        let made = [
            Some(t.text(format!("{author} が")).small()),
            time(t, &item.created_at),
            Some(t.text("に作成").small()),
        ];
        about.push(t.row(made.into_iter().flatten()));
        about.extend(time(t, &item.updated_at).map(|at| t.row([t.text("更新").small(), at])));
        if !read.assignees.is_empty() {
            about.push(t.text(format!("担当：{}", read.assignees.join("、"))).small());
        }
        under.push(t.row(about));
        if !item.labels.is_empty() {
            under.push(t.row(parts::labels(t, &item.labels)));
        }
        under.extend(read.pull.as_ref().map(|p| summary(t, read, p)));
        let body = parts::Post::new(item.author.as_deref(), &item.created_at, &read.body);
        under.push(body.empty("説明はありません。").key("body").draw(t));
        self.conversation(t, read, under);
        under.extend(read.pull.as_ref().filter(|p| !p.files.is_empty()).map(|p| files(t, p)));
    }

    /// The comments and the reviews, or as many as there is room for.
    fn conversation<'t>(&self, t: &'t Tree, read: &Detail, under: &mut Vec<NodeRef<'t>>) {
        let comments = read
            .comments
            .iter()
            .map(|c| (&c.created_at, &c.body, parts::Post::comment(c)));
        let reviews = read.pull.iter().flat_map(|p| &p.reviews);
        let reviews = reviews.map(|r| (&r.submitted_at, &r.body, parts::Post::review(r)));
        let mut posts: Vec<_> = comments.chain(reviews).collect();
        posts.sort_by_key(|(at, ..)| *at);
        let size = |i: usize| POST + json_len(posts[i].1);
        let shown = window(posts.len(), size, self.pages.get());
        if shown.start > 0 {
            under.push(t.button("古いコメントを出す", "older").icon("chevron-up"));
        } else if read.comments_left_out > 0 {
            let left_out = format!(
                "古いコメント {} 件は省いています。GitHub で読めます。",
                read.comments_left_out
            );
            under.push(t.text(left_out).small());
        }
        let has_newer = shown.end < posts.len();
        if posts.is_empty() {
            under.push(t.text("コメントはまだありません。").small());
        }
        let shown = posts.drain(shown);
        under.extend(shown.map(|(.., post)| post.draw(t)));
        if has_newer {
            under.push(t.button("新しいコメントを出す", "newer").icon("chevron-down"));
        }
    }
}

/// Of `len` posts, the oldest first, those that show with `pages` pages from the end: from the first of them on, as many
/// as [`MOST`] takes.
fn window(len: usize, size: impl Fn(usize) -> usize, pages: usize) -> Range<usize> {
    let mut start = len;
    for _ in 0..pages {
        let mut page = 0;
        while let Some(next) = start.checked_sub(1) {
            page += size(next);
            // One at least, however long.
            if page > PAGE && page > size(next) {
                break;
            }
            start = next;
        }
    }
    let mut all = 0;
    let fits = |i: &usize| {
        all += size(*i);
        all <= MOST
    };
    start..start + (start..len).take_while(fits).count()
}

/// How long a text is in the JSON of a tree.
fn json_len(text: &str) -> usize {
    let more = |b: u8| match b {
        b'"' | b'\\' | b'\n' | b'\r' | b'\t' => 1,
        0..0x20 => 5,
        _ => 0,
    };
    text.len() + text.bytes().map(more).sum::<usize>()
}

/// A pull request's branches, size, what its reviews come to, and its checks.
fn summary<'t>(t: &'t Tree, read: &Detail, pull: &Pull) -> NodeRef<'t> {
    let mut size = Vec::new();
    if let (Some(more), Some(less)) = (pull.additions, pull.deletions) {
        size.push(changes(t, &grouped(more), &grouped(less)));
    }
    size.extend(pull.changed_files.map(|n| t.text(format!("{n} ファイル")).small()));
    size.extend(pull.commits.map(|n| t.text(format!("{n} コミット")).small()));
    size.extend(read.item.review.map(|d| parts::decision(d).text(t)));
    let mut under: Vec<NodeRef> = branches(t, &read.item).into_iter().collect();
    if !size.is_empty() {
        under.push(t.row(size));
    }
    if !pull.checks.is_empty() {
        let checks = t.disclosure("チェック：", [parts::checks(t, &pull.checks)]);
        under.push(checks.trailing(parts::check_counts(t, &pull.checks)).key("checks"));
    }
    t.card(under).key("summary")
}

/// "+12 −3".
fn changes<'t>(t: &'t Tree, more: &str, less: &str) -> NodeRef<'t> {
    let more = t.text(format!("+{more}")).small().tone(Tone::Success);
    t.row([more, t.text(format!("−{less}")).small().tone(Tone::Danger)])
}

/// The files a pull request changes, folded.
fn files<'t>(t: &'t Tree, pull: &Pull) -> NodeRef<'t> {
    let listed = pull.files.len();
    let row = |f: &super::gh::File| {
        let changes = changes(t, &f.additions.to_string(), &f.deletions.to_string());
        t.item(&f.path).tooltip(&f.path).trailing([changes]).key(&f.path)
    };
    let mut under = vec![t.rows(pull.files.iter().map(row))];
    #[expect(clippy::cast_precision_loss, reason = "300 at most")]
    let more = pull.changed_files.map_or(0.0, |n| n - listed as f64);
    if more > 0.0 {
        let more = format!("ほかに {more} ファイルあります。GitHub で見られます。");
        under.push(t.text(more).small());
    }
    let all = pull.changed_files.map_or(listed.to_string(), |n| n.to_string());
    t.disclosure(format!("変更したファイル（{all}）"), under).key("files")
}

/// "12,345".
fn grouped(n: f64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
