// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the review page shows: above, the pull requests GitHub asks me to review and those I opened (all of GitHub);
//! below, those of the repositories each working server watches, and those that have a review worktree. One search box
//! narrows both, in the words of GitHub's list of pull requests.

use gasho_plugin::tree::{ButtonStyle, FieldKind, NodeRef, Submit, SubmitOn, Tone, Tree};
use gasho_plugin::view::Session;

use crate::hub::batch;
use crate::hub::listing::{Group, Item, Listing, MAX_QUERY, PageItems, page_items};
use crate::hub::lists::Source;
use crate::hub::row::{Around, row};
use crate::hub::servers::Servers;
use crate::hub::templates;

/// The field of the search words, in its form's event.
pub const QUERY: &str = "q";
pub const SEARCH: &str = "search";
pub const REFRESH: &str = "refresh";
/// Opens the dialog that chooses the repositories (repos.rs).
pub const CHOOSE: &str = "repos";

const UPPER: &str = "レビューを頼まれた Pull request と自分の Pull request";
const LOWER: &str = "対象リポジトリの Pull request";
const NARROW: &str = "検索の語で絞り込んでください。";

/// What the page is drawn from.
pub struct Page {
    pub servers: Servers,
    /// One for each of `servers.ready`.
    pub sources: Vec<Source>,
    /// Those of every working server.
    pub sessions: Vec<Session>,
    pub templates: templates::Read,
    /// The search words.
    pub query: String,
    /// In milliseconds since 1970.
    pub now: i64,
    /// How many minutes the person's clock is ahead of UTC.
    pub utc_offset: i32,
    /// On a phone.
    pub narrow: bool,
}

impl Page {
    pub fn items(&self) -> PageItems {
        let lists: Vec<(&str, &Listing)> = self
            .sources
            .iter()
            .filter_map(|s| Some((s.server.id.as_str(), s.listing.as_deref()?)))
            .collect();
        page_items(&lists, &self.query)
    }

    /// Some working server has not answered yet.
    fn is_pending(&self) -> bool {
        self.sources.iter().any(|s| s.listing.is_none() && s.error.is_none())
    }

    fn failed(&self) -> impl Iterator<Item = &Source> {
        self.sources.iter().filter(|s| s.listing.is_none() && s.error.is_some())
    }

    /// No working server answers, or none of their lists came.
    fn none_read(&self) -> bool {
        self.sources.is_empty() || (self.failed().next().is_some() && self.sources.iter().all(|s| s.listing.is_none()))
    }

    /// The person asked for the lists again, and they are on their way.
    fn is_refreshing(&self) -> bool {
        let known = |s: &Source| s.listing.is_some() || s.error.is_some();
        self.sources.iter().any(|s| s.reading && known(s))
    }

    /// What could not be read, with the name of its working server when there are several.
    fn errors(&self) -> Vec<String> {
        let mut out = Vec::new();
        for s in &self.sources {
            let listed = s.listing.iter().flat_map(|l| &l.errors);
            for why in s.error.iter().chain(listed) {
                out.push(if self.servers.several() {
                    format!("{}：{why}", s.server.name)
                } else {
                    why.clone()
                });
            }
        }
        out
    }

    pub fn draw<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let page = self.items();
        let none = self.sources.is_empty();
        let refreshing = self.is_refreshing();
        t.header("レビュー")
            .subtitle("レビューを頼まれた Pull request と自分の Pull request、対象リポジトリの Pull request。worktree を作ると、その中でセッションを起動します（画面はこのページのまま）。")
            .actions([
                t.button("対象リポジトリ", CHOOSE).icon("settings-2").when(none, NodeRef::disabled),
                t.button(if refreshing { "更新中…" } else { "更新" }, REFRESH)
                    .icon("refresh-cw")
                    .when(none, NodeRef::disabled)
                    .when(refreshing, NodeRef::busy),
            ]);
        let mut parts = vec![self.search(t)];
        if none {
            parts.push(self.unavailable(t));
        }
        parts.extend(batch::progress(t));
        let errors = self.errors();
        if !errors.is_empty() {
            let lines = errors.into_iter().map(|e| t.text(e));
            let nothing: [NodeRef; 0] = [];
            parts.push(
                t.callout(Tone::Warning, "", nothing)
                    .title("読めなかったものがあります")
                    .children(lines),
            );
        }
        parts.push(self.upper(t, &page));
        parts.push(self.lower(t, &page));
        t.column(parts).gap(gasho_plugin::tree::Gap::Large)
    }

    fn search<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let field = t
            .field(QUERY, "Pull request を探す")
            .kind(FieldKind::Search)
            .value(self.query.as_str())
            .placeholder("is:open author:octocat label:bug")
            .max_length(MAX_QUERY as u32);
        t.form(
            [field],
            [Submit::new("検索", SEARCH).style(ButtonStyle::Secondary).icon("search")],
        )
        .submit_on(SubmitOn::Enter)
        .key("search")
    }

    fn unavailable<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let nothing: [NodeRef; 0] = [];
        let why = self
            .servers
            .others
            .iter()
            .map(|(name, why)| t.text(format!("{name}：{why}")));
        t.callout(
            Tone::Neutral,
            "github-review の daemon の部分が動く working server がつながると、Pull request を読みます。",
            nothing,
        )
        .title("使える working server がありません")
        .children(why)
    }

    fn rows<'t>(&self, t: &'t Tree, items: &[Item], show_repo: bool) -> NodeRef<'t> {
        let around = Around {
            servers: &self.servers,
            sessions: &self.sessions,
            templates: &self.templates,
            query: &self.query,
            now: self.now,
            utc_offset: self.utc_offset,
            narrow: self.narrow,
        };
        t.rows(items.iter().map(|i| row(t, i, show_repo, &around)))
    }

    fn upper<'t>(&self, t: &'t Tree, page: &PageItems) -> NodeRef<'t> {
        let no_clone = page.requested_no_clone;
        if self.is_pending() && page.requested.is_empty() {
            return t.section(UPPER, [reading(t)]);
        }
        let mut children = vec![if !page.requested.is_empty() {
            self.rows(t, &page.requested, true)
        } else {
            said(
                t,
                &if self.none_read() {
                    "読めませんでした（理由は上に出しています）。".into()
                } else if no_clone > 0 {
                    format!(
                        "レビューを頼まれた Pull request が {no_clone} 件ありますが、どれもリポジトリの clone が Claude Code の信頼しているフォルダーに無いので、worktree を作れず、出していません。"
                    )
                } else if self.query.is_empty() {
                    "レビューを頼まれた Pull request も、自分の Pull request もありません。".into()
                } else {
                    "検索の語に合う、レビューを頼まれた Pull request も、自分の Pull request もありません。".into()
                },
            )
        }];
        if !page.requested.is_empty() && no_clone > 0 {
            children.push(note(t, format!("ほかに、clone が Claude Code の信頼しているフォルダーに無いリポジトリの {no_clone} 件は、worktree を作れないので出していません。")));
        }
        if page.requested_more > 0 {
            children.push(note(
                t,
                format!(
                    "まだ読んでいないものが {} 件あります（clone があるかは分かりません）。{NARROW}",
                    page.requested_more
                ),
            ));
        }
        let batch = batch::menu(t, &page.requested, &self.servers, &self.templates.templates);
        t.section(UPPER, children)
            .trailing([count(t, page.requested.len()), batch])
    }

    fn lower<'t>(&self, t: &'t Tree, page: &PageItems) -> NodeRef<'t> {
        let unread: Vec<(&Source, &str)> = self
            .failed()
            .flat_map(|s| s.watched.iter().flatten().map(move |path| (s, path.as_str())))
            .collect();
        let pending = self.is_pending();
        if pending && page.groups.is_empty() && unread.is_empty() {
            return t.section(LOWER, [reading(t)]);
        }
        let shown = page.groups.iter().map(|g| g.items.len()).sum();
        let mut children = Vec::new();
        // What each working server watches is known once its list, or what it watches, was read.
        let watches_none = self
            .sources
            .iter()
            .all(|s| s.watched.as_ref().is_some_and(Vec::is_empty));
        if self.sources.is_empty() {
            children.push(said(t, "読めませんでした（理由は上に出しています）。"));
        } else if watches_none && page.groups.is_empty() && !pending {
            let choose = t.button("対象リポジトリを選ぶ", CHOOSE).icon("settings-2").primary();
            children.push(
                t.empty("対象リポジトリを選ぶと、そのリポジトリの Pull request をここに出します。")
                    .actions([choose]),
            );
        } else {
            children.extend(page.groups.iter().map(|g| self.group(t, g)));
            children.extend(unread.iter().map(|(s, path)| {
                let on = if self.servers.several() {
                    format!("（{}）", s.server.name)
                } else {
                    String::new()
                };
                let name = path.split('/').rfind(|p| !p.is_empty()).unwrap_or(path);
                t.section(
                    name,
                    [said(
                        t,
                        "この対象リポジトリの Pull request を読めませんでした（理由は上に出しています）。",
                    )],
                )
                .trailing([t.text(format!("{path}{on}")).mono()])
                .key(format!("{} {path}", s.server.id))
            }));
            if self.failed().any(|s| s.watched.is_none()) && page.groups.is_empty() && unread.is_empty() {
                children.push(said(
                    t,
                    "対象リポジトリの Pull request を読めませんでした（理由は上に出しています）。",
                ));
            }
        }
        if page.watched_more > 0 {
            children.push(note(t, format!("ほかに {} 件あります。{NARROW}", page.watched_more)));
        }
        t.section(LOWER, children).trailing([count(t, shown)])
    }

    fn group<'t>(&self, t: &'t Tree, g: &Group) -> NodeRef<'t> {
        let body = if !g.items.is_empty() {
            self.rows(t, &g.items, false)
        } else if g.total > 0 {
            said(
                t,
                &format!(
                    "この repo の {} 件は、ほかの repo のものを先に出しているので、ここには出していません。{NARROW}",
                    g.total
                ),
            )
        } else {
            said(t, "検索の語に合う Pull request はありません。")
        };
        let why = (!g.watched).then(|| {
            note(
                t,
                "対象リポジトリではありませんが、Pull request の worktree があります".into(),
            )
        });
        t.section(&g.repo, [body]).trailing(why).key(&g.repo)
    }
}

fn reading(t: &Tree) -> NodeRef<'_> {
    t.progress("読み込み中…")
}

fn count(t: &Tree, n: usize) -> NodeRef<'_> {
    note(t, format!("{n} 件"))
}

/// In place of the rows, when there are none.
fn said<'t>(t: &'t Tree, text: &str) -> NodeRef<'t> {
    t.text(text).muted()
}

fn note(t: &Tree, text: String) -> NodeRef<'_> {
    t.text(text).small()
}
