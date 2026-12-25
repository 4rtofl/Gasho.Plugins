// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The open issues or pull requests of the session's repository, as a panel. In a folder that holds repositories, those
//! on GitHub are tabs, the first one shown until another is picked (the param `repo`). One of the list opens in its place
//! (item.rs), in the same panel, and goes back to it.

use gasho_plugin::gh::{State, parts};
use gasho_plugin::js;
use gasho_plugin::reads::{Reads, Watch};
use gasho_plugin::tree::{EventValue, NodeRef, Tab, Target, TimeFormat, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, ViewContext};

use super::gh::{Item, List, Repo};
use super::{is_item, kind_of, read_list};
use crate::place::{Here, Kind, params, repos_of, with};

type Key = (Repo, Kind);

gasho_plugin::part_static! {
    /// Asked again whenever a panel comes to one: gasho-daemon answers from what gh said a moment ago.
    static LISTS: Reads<Key, List> = Reads::new(|(repo, kind): Key, fresh| async move {
        read_list(&repo, kind, fresh).await
    }).shows_time();
}

pub struct ListPanel {
    context: Context,
    list: Watch<Key, List>,
}

/// What the panel shows.
struct Shown {
    kind: Kind,
    /// Those to pick from.
    repos: Vec<Here>,
    /// None: the session's folder has no repository on GitHub.
    here: Option<Here>,
}

impl Shown {
    fn of(context: &ViewContext) -> Self {
        let repos = context.session.as_ref().map(repos_of).unwrap_or_default();
        let asked = context.param("repo");
        let here = repos.iter().find(|r| r.inside == asked).or(repos.first()).cloned();
        Self {
            kind: kind_of(context),
            repos,
            here,
        }
    }

    fn key(&self) -> Option<Key> {
        Some((Repo::from(&self.here.as_ref()?.github), self.kind))
    }
}

/// None while one of the list shows.
fn key_of(context: &ViewContext) -> Option<Key> {
    if is_item(context) {
        return None;
    }
    Shown::of(context).key()
}

impl ListPanel {
    pub fn new(instance: &str, context: Context) -> Self {
        let list = LISTS.with(|r| r.watch(instance, &context, key_of(&context.get())));
        Self { context, list }
    }

    pub fn update(&self) {
        self.list.update(&self.context, key_of(&self.context.get()));
    }

    pub fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let context = self.context.get();
        let shown = Shown::of(&context);
        let list = self.list.latest();
        let reload = list
            .reload_button(t, "reload")
            .when(shown.here.is_none(), NodeRef::disabled);
        let mut actions = Vec::new();
        let subtitle = match &shown.here {
            Some(here) => {
                let url = format!("{}/{}", Repo::from(&here.github).url(), shown.kind.as_str());
                actions.push(t.button("GitHub", Target::url(url)).icon("external-link"));
                here.path()
            }
            None => context.session.as_ref().map(|s| s.cwd.clone()).unwrap_or_default(),
        };
        actions.push(reload);
        t.header(shown.kind.title()).subtitle(subtitle).actions(actions);

        let mut under = Vec::new();
        if shown.here.is_none() {
            let none = "このセッションのフォルダーには、GitHub のリポジトリがありません。";
            under.push(t.text(none).muted());
        }
        under.extend(list.status(t));
        if let Some(read) = &list.value {
            under.push(items(t, &shown, read));
            if read.truncated {
                let first = format!(
                    "新しいものから {} 件を表示しています。すべては GitHub で見られます。",
                    read.items.len()
                );
                under.push(t.text(first).small());
            }
        }
        under.extend(list.loaded_at(t));
        let under = t.column(under);
        let root = match &shown.here {
            Some(Here { inside: Some(on), .. }) if shown.repos.len() >= 2 => {
                let tab = |r: &Here| {
                    let path = r.inside.clone().unwrap_or_default();
                    let tab = Tab::new(&path, &path);
                    let child = if path == *on {
                        under
                    } else {
                        t.progress("読み込み中…")
                    };
                    tab.child(child)
                };
                t.tabs(on, shown.repos.iter().map(tab)).on_change("repo")
            }
            _ => under,
        };
        // Where it was scrolled is its own: an item has another key.
        root.key(format!("list-{}", shown.kind.as_str()))
    }

    pub fn handle(&self, event: &UiEvent, screen: &Screen) {
        match (event.action.as_str(), &event.value) {
            ("reload", _) => self.list.reload(),
            ("repo", EventValue::Text(path)) => {
                let kind = kind_of(&self.context.get());
                screen.replace_panel(kind.as_str(), &params(None, Some(path)));
            }
            _ => {}
        }
    }
}

fn items<'t>(t: &'t Tree, shown: &Shown, list: &List) -> NodeRef<'t> {
    if list.items.is_empty() {
        let none = match shown.kind {
            _ if list.disabled => "このリポジトリでは Issue が無効になっています。",
            Kind::Issues => "開いている Issue はありません。",
            Kind::Pulls => "開いている Pull request はありません。",
        };
        return t.text(none).muted();
    }
    t.rows(list.items.iter().map(|i| row(t, shown, i)))
}

fn row<'t>(t: &'t Tree, shown: &Shown, item: &Item) -> NodeRef<'t> {
    let (look, what) = match shown.kind {
        Kind::Issues => (parts::issue(State::Open, None), "Issue"),
        Kind::Pulls if item.draft => (parts::pull(State::Open, true), "下書きの Pull request"),
        Kind::Pulls => (parts::pull(State::Open, false), "Pull request"),
    };
    let number = item.number.to_string();
    let mut meta = vec![t.text(format!("#{number}")).small()];
    meta.extend(item.author.as_ref().map(|a| t.text(a).small()));
    meta.extend(time(t, &item.updated_at).map(|at| t.row([t.text("更新").small(), at])));
    if item.draft {
        meta.push(t.text("下書き").small());
    }
    meta.extend(item.review.map(|d| parts::decision(d).text(t)));
    meta.extend(branches(t, item));
    meta.extend(parts::labels(t, &item.labels));
    let inside = shown.here.as_ref().and_then(|h| h.inside.as_deref());
    let open = with(Target::panel(shown.kind.as_str()), params(Some(&number), inside));
    t.item(&item.title)
        .wrap()
        .icon(look.icon().label(what))
        .meta(meta)
        .press(open)
        .key(number)
}

/// "feat/x → main", of a pull request.
pub fn branches<'t>(t: &'t Tree, item: &Item) -> Option<NodeRef<'t>> {
    let (head, base) = (item.head.as_ref()?, item.base.as_ref()?);
    Some(t.text(format!("{head} → {base}")).mono())
}

/// How long ago `at` was, as GitHub writes a time.
pub fn time<'t>(t: &'t Tree, at: &str) -> Option<NodeRef<'t>> {
    let at = u64::try_from(js::time(at)?).ok()?;
    Some(t.time(at, TimeFormat::Relative))
}
