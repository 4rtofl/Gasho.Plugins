// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! 「表示するリポジトリ」, the panel beside the board (on a narrow screen, in its place): the repositories each working
//! server's kanban shows, and the board plugin that puts each one's cards in their columns. A working server offers the
//! repositories in the folders Gasho can start sessions in. What is chosen here is kept there once it is saved.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::rc::Rc;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, CallOptions};
use gasho_plugin::futures::future::join_all;
use gasho_plugin::js::trim;
use gasho_plugin::reads::{Latest, Reads, WatchAll};
use gasho_plugin::text::from_json;
use gasho_plugin::tree::{Align, EventValue, FieldKind, Icon, NodeRef, SelectOption, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, View, ViewContext};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::card::{Desk, RepoChange, RepoOption};
use crate::hub::boards::{self, Ready};
use crate::hub::work::for_person;

/// The panel's id in gasho-plugin.json.
pub const ID: &str = "repos";

/// Repositories one working server can watch (the daemon part's too).
const MAX_REPOS: usize = 30;
/// How high the list to add from is, at most (pixels): the repositories chosen show below it.
const LIST_HEIGHT: u32 = 320;

gasho_plugin::part_static! {
    /// The repositories each working server offers, read each time the panel opens.
    static OPTIONS: Reads<String, Vec<RepoOption>> = Reads::new(read_options);
}

async fn read_options(server: String, _fresh: bool) -> Result<Vec<RepoOption>, PluginError> {
    let text = daemons::call(&server, "options", "{}").await?;
    from_json(&text).map_err(|e| PluginError::user(format!("working server の答えを使えませんでした（{e}）。")))
}

/// What the person does in the panel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
enum Action {
    Search,
    Add {
        server: String,
        path: String,
    },
    Drop {
        server: String,
        path: String,
    },
    /// Chooses the board plugin of a repository.
    Plugin {
        server: String,
        path: String,
    },
    Save,
    Close,
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&json!(self).to_string())
    }
}

/// What a working server watches: its repositories, and the board plugin of each that has one, by path.
#[derive(Clone, Debug, Default, PartialEq)]
struct Choice {
    paths: Vec<String>,
    plugins: BTreeMap<String, String>,
}

impl Choice {
    /// What makes this of `before`.
    fn change(&self, before: &Self) -> RepoChange {
        let not_in = |of: &Self, other: &Self| of.paths.iter().filter(|p| !other.paths.contains(p)).cloned().collect();
        let paths: BTreeSet<&String> = self.plugins.keys().chain(before.plugins.keys()).collect();
        let kept = paths.into_iter().filter(|p| self.paths.contains(p));
        let other = kept.filter(|p| self.plugins.get(*p) != before.plugins.get(*p));
        RepoChange {
            add: not_in(self, before),
            drop: not_in(before, self),
            plugins: other.map(|p| (p.clone(), self.plugins.get(p).cloned())).collect(),
        }
    }
}

impl From<&Desk> for Choice {
    fn from(desk: &Desk) -> Self {
        let plugins = desk.watched.iter();
        let plugins = plugins.filter_map(|w| Some((w.path.clone(), w.plugin.clone()?)));
        Self {
            paths: desk.watched.iter().map(|w| w.path.clone()).collect(),
            plugins: plugins.collect(),
        }
    }
}

pub struct Panel {
    instance: String,
    context: Context,
    desks: WatchAll<String, Desk>,
    options: WatchAll<String, Vec<RepoOption>>,
    /// By working server: from what it watches when the panel opens, or when that is first known.
    picked: RefCell<BTreeMap<String, Choice>>,
    /// What `picked` began with: what the person changed is what differs from it.
    before: RefCell<BTreeMap<String, Choice>>,
    query: RefCell<String>,
    saving: Cell<bool>,
}

impl Drop for Panel {
    fn drop(&mut self) {
        boards::remove_panel(&self.instance);
    }
}

fn ready_ids() -> Vec<String> {
    boards::ready().into_iter().map(|r| r.id).collect()
}

impl View for Panel {
    fn new(instance: String, context: Context) -> Self {
        boards::add_panel(&instance);
        let ids = ready_ids();
        let options = OPTIONS.with(Clone::clone);
        options.outdate(|_| true);
        Self {
            desks: boards::desks().watch_all(&instance, &context, ids.clone()),
            options: options.watch_all(&instance, &context, ids),
            instance,
            context,
            picked: RefCell::default(),
            before: RefCell::default(),
            query: RefCell::default(),
            saving: Cell::new(false),
        }
    }

    fn update(&self, _before: &ViewContext) {
        self.look();
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        self.look();
        self.draw(t)
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        let action = serde_json::from_str::<Action>(&event.action);
        let action = action.map_err(|e| PluginError::internal(format!("{}: {e}", event.action)))?;
        let text = match event.value {
            EventValue::Text(text) => text,
            _ => String::new(),
        };
        let choose = |server: &str, f: &dyn Fn(&mut Choice)| {
            if let Some(choice) = self.picked.borrow_mut().get_mut(server) {
                f(choice);
            }
        };
        match action {
            Action::Search => *self.query.borrow_mut() = trim(&text).to_lowercase(),
            Action::Add { server, path } => choose(&server, &|c| {
                if !c.paths.contains(&path) && c.paths.len() < MAX_REPOS {
                    c.paths.push(path.clone());
                }
            }),
            Action::Drop { server, path } => choose(&server, &|c| {
                c.paths.retain(|p| *p != path);
                c.plugins.remove(&path);
            }),
            Action::Plugin { server, path } => choose(&server, &|c| {
                if text.is_empty() {
                    c.plugins.remove(&path);
                } else {
                    c.plugins.insert(path.clone(), text.clone());
                }
            }),
            Action::Save => {
                self.saving.set(true);
                gasho_plugin::invalidate(&self.instance);
                let saved = self.save().await;
                self.saving.set(false);
                gasho_plugin::invalidate(&self.instance);
                saved?;
                screen.close_panel();
            }
            Action::Close => screen.close_panel(),
        }
        gasho_plugin::invalidate(&self.instance);
        Ok(())
    }
}

/// Tells a working server that watches `now` what the person changed.
async fn choose(server: &Ready, now: &Desk, change: &RepoChange) -> Result<(), String> {
    let stays = now.watched.iter().filter(|w| !change.drop.contains(&w.path));
    let added = |p: &&String| !now.watched.iter().any(|w| w.path == **p);
    let count = stays.count() + change.add.iter().filter(added).count();
    let options = CallOptions {
        summary: Some(match (change.add.is_empty(), change.drop.is_empty()) {
            (true, true) => "repo ごとのカンバン用のプラグインを変える".into(),
            _ => format!("表示するリポジトリを {count} 個にする"),
        }),
        timeout: None,
    };
    let saved = daemons::call_with(&server.id, "choose", &json!(change).to_string(), options).await;
    saved
        .map(drop)
        .map_err(|e| format!("{}：{}", server.name, for_person(&e)))
}

impl Panel {
    fn look(&self) {
        let ids = ready_ids();
        self.desks.update(&self.context, ids.clone());
        self.options.update(&self.context, ids.clone());
        let mut picked = self.picked.borrow_mut();
        for id in ids
            .into_iter()
            .filter(|id| !picked.contains_key(id))
            .collect::<Vec<_>>()
        {
            if let Some(desk) = self.desks.latest(&id).value {
                let choice = Choice::from(&*desk);
                self.before.borrow_mut().insert(id.clone(), choice.clone());
                picked.insert(id, choice);
            }
        }
    }

    /// Tells the working servers what the person changed of what they watch.
    async fn save(&self) -> Result<(), PluginError> {
        let picked = self.picked.borrow().clone();
        let ready = boards::ready();
        let changed: Vec<(&Ready, Rc<Desk>, RepoChange)> = ready
            .iter()
            .filter_map(|r| {
                let change = picked.get(&r.id)?.change(self.before.borrow().get(&r.id)?);
                let desk = self.desks.latest(&r.id).value?;
                (change != RepoChange::default()).then_some((r, desk, change))
            })
            .collect();
        if changed.is_empty() {
            return Ok(());
        }
        let saved = join_all(changed.iter().map(|(r, desk, change)| choose(r, desk, change))).await;
        let of: BTreeSet<&String> = changed.iter().map(|(r, ..)| &r.id).collect();
        boards::boards().outdate(|s| of.contains(s));
        boards::desks().outdate(|s| of.contains(s));
        let mut failed = Vec::new();
        for ((server, ..), saved) in changed.iter().zip(saved) {
            match saved {
                Err(why) => failed.push(why),
                // Saved again after another one failed, it has nothing to be told.
                Ok(()) => drop(
                    self.before
                        .borrow_mut()
                        .insert(server.id.clone(), picked[&server.id].clone()),
                ),
            }
        }
        match failed.is_empty() {
            true => Ok(()),
            false => Err(PluginError::user(failed.join("\n"))),
        }
    }

    fn draw<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        t.header("表示するリポジトリ");
        let ready = boards::ready();
        if ready.is_empty() {
            let none = "カンバンの daemon の部分が動く working server がつながると選べます。";
            return t.text(none).muted();
        }
        let picked = self.picked.borrow();
        let search = t.field("q", "").kind(FieldKind::Search).placeholder("リポジトリを探す");
        let offered = ready.iter().map(|r| self.offered(t, r, picked.get(&r.id)).key(&r.id));
        let offered = t.column(offered).align(Align::Stretch);
        let count: usize = picked.values().map(|c| c.paths.len()).sum();
        let mut chosen: Vec<NodeRef> = ready
            .iter()
            .filter_map(|r| {
                let choice = picked.get(&r.id).filter(|c| !c.paths.is_empty())?;
                Some(self.chosen(t, r, choice).key(&r.id))
            })
            .collect();
        if count == 0 {
            chosen.push(t.text("リポジトリが選ばれていません").small().muted());
        }
        let save = t.button("保存", Action::Save.to_string()).primary();
        let buttons = [
            t.button("キャンセル", Action::Close.to_string()),
            save.when(self.saving.get(), NodeRef::busy).key("save"),
        ];
        t.column([
            search.on_change(Action::Search.to_string()).key("search"),
            t.scroll(offered, Some(LIST_HEIGHT)).key("offered"),
            t.section(format!("選択中 {count}"), chosen).key("chosen"),
            t.row(buttons).key("buttons"),
        ])
        .align(Align::Stretch)
    }

    /// The repositories on GitHub that a working server offers, each to be added.
    fn offered<'t>(&self, t: &'t Tree, server: &Ready, choice: Option<&Choice>) -> NodeRef<'t> {
        let Latest { value, error, .. } = self.options.latest(&server.id);
        let ticked = choice.map(|c| c.paths.as_slice()).unwrap_or_default();
        let number = t.text(format!("{} / {MAX_REPOS}", ticked.len())).small().muted();
        let section = |children: Vec<NodeRef<'t>>| t.section(&server.name, children).trailing([number]);
        let say = |text: &str| t.text(text).small().muted();
        let options = match (choice, value, error) {
            (Some(_), Some(options), _) => options,
            (_, None, Some(e)) => return section(vec![say(&server.why(&e))]),
            _ => {
                let desk = self.desks.latest(&server.id);
                return section(vec![match desk.error.filter(|_| desk.value.is_none()) {
                    Some(e) => say(&server.why(&e)),
                    None => t.progress("読み込み中…"),
                }]);
            }
        };
        let query = self.query.borrow();
        let found = |o: &&RepoOption| {
            let github = o.github.as_ref()?;
            let text = format!("{github} {}", o.path).to_lowercase();
            text.contains(query.as_str()).then(|| github.clone())
        };
        let full = ticked.len() >= MAX_REPOS;
        let rows = options.iter().filter_map(|o| {
            let repo = found(&o)?;
            let on = ticked.contains(&o.path);
            let row = t.item(&repo).subtitle(&o.path).key(&o.path);
            let add = Action::Add {
                server: server.id.clone(),
                path: o.path.clone(),
            };
            let end = match (on, full) {
                (true, _) => t.text("選択中").small().muted(),
                (_, full) => {
                    let add = t.button("追加", add.to_string()).ghost();
                    add.tooltip(format!("{repo} を追加")).when(full, NodeRef::disabled)
                }
            };
            Some(row.trailing([end]))
        });
        let rows: Vec<NodeRef> = rows.collect();
        let mut out = Vec::new();
        if rows.is_empty() {
            out.push(say(match query.is_empty() {
                true => "選べるリポジトリがありません",
                false => "一致するリポジトリがありません",
            }));
        } else {
            out.push(t.rows(rows));
        }
        // Those chosen before show among the chosen, as not on GitHub.
        let elsewhere = options
            .iter()
            .filter(|o| o.github.is_none() && !ticked.contains(&o.path));
        let elsewhere = elsewhere.count();
        if query.is_empty() && elsewhere > 0 {
            out.push(say(&format!("GitHub 以外のリポジトリ（{elsewhere}）は選べません")));
        }
        section(out)
    }

    /// The repositories chosen of a working server, each with its board plugin. One chosen before that is no longer
    /// offered says so, so that it can be taken off.
    fn chosen<'t>(&self, t: &'t Tree, server: &Ready, choice: &Choice) -> NodeRef<'t> {
        let options = self.options.latest(&server.id);
        let name = t.text(&server.name).small().muted();
        if options.value.is_none() && options.error.is_none() {
            return t.column([name, t.progress("読み込み中…")]);
        }
        let desk = self.desks.latest(&server.id).value.unwrap_or_default();
        let rows = choice.paths.iter().map(|path| {
            let option = options.value.as_ref().map(|all| all.iter().find(|o| o.path == *path));
            let github = option.flatten().and_then(|o| o.github.as_ref());
            let gone = match option {
                Some(None) => Some("見つかりません"),
                Some(Some(_)) if github.is_none() => Some("GitHub にありません"),
                _ => None,
            };
            let repo = github.unwrap_or(path);
            let drop = Action::Drop {
                server: server.id.clone(),
                path: path.clone(),
            };
            let drop = t.button("", drop.to_string()).icon("x").ghost();
            let drop = drop.tooltip(format!("{repo} を外す"));
            let row = t.item(repo).key(path);
            match gone {
                Some(why) => {
                    let why = t.row([t.icon(Icon::new("triangle-alert")), t.text(why).small().muted()]);
                    row.meta([why]).trailing([drop])
                }
                None => {
                    let plugin = choice.plugins.get(path).map(String::as_str);
                    let plugin = plugins(t, server, path, repo, plugin, &desk);
                    // In a row of its own, the label of the select is only read out. Beside the name, a narrow screen
                    // would leave little of the name.
                    if self.context.get().app.narrow {
                        row.trailing([drop]).children([t.row([plugin])])
                    } else {
                        row.trailing([t.row([plugin, drop])])
                    }
                }
            }
        });
        t.column([name, t.rows(rows)]).align(Align::Stretch)
    }
}

/// The board plugin of a chosen repository: none, or one in the working server's folder (those that cannot be used too,
/// so that one being written can be chosen), or the one chosen before, gone.
fn plugins<'t>(t: &'t Tree, server: &Ready, path: &str, repo: &str, chosen: Option<&str>, desk: &Desk) -> NodeRef<'t> {
    let mut options = vec![SelectOption::new("", "プラグインなし")];
    let broken = |name: &String| desk.problems.iter().any(|p| p.plugin.as_ref() == Some(name));
    options.extend(desk.names.iter().map(|name| {
        let label = if broken(name) {
            format!("{name}（読み込めません）")
        } else {
            name.clone()
        };
        SelectOption::new(name, label)
    }));
    if let Some(gone) = chosen.filter(|c| !desk.names.iter().any(|n| n == c)) {
        options.push(SelectOption::new(gone, format!("{gone}（ありません）")));
    }
    let action = Action::Plugin {
        server: server.id.clone(),
        path: path.into(),
    };
    let label = format!("{repo} のカンバン用のプラグイン");
    t.select("plugin", label, chosen.unwrap_or_default(), options)
        .on_change(action.to_string())
}
