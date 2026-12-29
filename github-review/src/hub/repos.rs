// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Chooses the repositories whose pull requests each working server lists in the lower part of the page. The daemon part of
//! each offers the repositories in the folders Gasho can start sessions in, and keeps the choice in its own folder.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gasho_plugin::daemons::{self, CallOptions};
use gasho_plugin::futures::future::{join, join_all};
use gasho_plugin::js;
use gasho_plugin::tree::{FieldKind, NodeRef, Tone, Tree};
use serde_json::json;

use crate::hub::listing::{MAX_REPOS, RepoOption};
use crate::hub::lists::{self, ask};
use crate::hub::servers::Server;

pub const CLOSE: &str = "repos-close";
/// The words to narrow the repositories by: a text.
pub const NARROW: &str = "repos-narrow";
/// Ticks one or takes it off. Its key is [`key_of`].
pub const TICK: &str = "repos-tick";
pub const SAVE: &str = "repos-save";

/// Repositories shown of one working server, at most: the rest once the words narrow them (a tree holds 10,000 parts).
const MAX_SHOWN: usize = 400;
/// How high the repositories of a working server may be, in pixels.
const LIST_HEIGHT: u32 = 360;

/// What there is of a working server.
#[derive(Clone, Debug, Default, PartialEq)]
struct Choice {
    /// What it watches, read whenever the dialog opens. Not the list's: that stays as it was while gh fails, and saving
    /// from it would take off what an earlier save added.
    watched: Option<Result<Vec<String>, String>>,
    /// What is ticked; none until what it watches was read.
    picked: Option<Vec<String>>,
    options: Option<Result<Vec<RepoOption>, String>>,
}

/// The dialog, for as long as it is open.
#[derive(Default)]
pub struct Repos {
    choices: RefCell<BTreeMap<String, Choice>>,
    words: RefCell<String>,
    saving: RefCell<bool>,
    error: RefCell<Option<String>>,
}

/// The key of a repository's checkbox.
pub fn key_of(machine: &str, path: &str) -> String {
    format!("{machine} {path}")
}

impl Repos {
    /// Asks each of `servers` not asked yet what it watches and what it offers. `drawn`: called as answers come.
    pub fn ask(self: &Rc<Self>, servers: &[Server], drawn: impl Fn() + Clone + 'static) {
        for Server { id, .. } in servers {
            if self.choices.borrow().contains_key(id) {
                continue;
            }
            self.choices.borrow_mut().insert(id.clone(), Choice::default());
            let (me, id, drawn) = (Rc::clone(self), id.clone(), drawn.clone());
            gasho_plugin::spawn(async move {
                let watched = async {
                    let out = ask::<Vec<String>>(&id, "watched", json!({})).await;
                    me.change(&id, |c| {
                        let watched = out.map_err(|e| lists::why(&e));
                        c.picked = watched.as_ref().ok().cloned();
                        c.watched = Some(watched);
                    });
                    drawn();
                };
                let options = async {
                    let out = ask::<Vec<RepoOption>>(&id, "options", json!({})).await;
                    me.change(&id, |c| c.options = Some(out.map_err(|e| lists::why(&e))));
                    drawn();
                };
                join(watched, options).await;
            });
        }
    }

    fn change(&self, machine: &str, f: impl FnOnce(&mut Choice)) {
        f(self.choices.borrow_mut().entry(machine.to_owned()).or_default());
    }

    pub fn narrow(&self, words: String) {
        *self.words.borrow_mut() = words;
    }

    /// Ticks the repository of a checkbox ([`key_of`]), or takes it off.
    pub fn tick(&self, key: &str, on: bool) {
        let Some((machine, path)) = key.split_once(' ') else {
            return;
        };
        self.change(machine, |c| {
            let Some(picked) = &mut c.picked else { return };
            picked.retain(|p| p != path);
            if on && picked.len() < MAX_REPOS {
                picked.push(path.to_owned());
            }
        });
    }

    /// The working servers whose choice changed, with what is ticked now.
    fn changed(&self, servers: &[Server]) -> Vec<(Server, Vec<String>)> {
        let choices = self.choices.borrow();
        let changed = |s: &Server| {
            let c = choices.get(&s.id)?;
            let (picked, Some(Ok(watched))) = (c.picked.as_ref()?, &c.watched) else {
                return None;
            };
            (picked != watched).then(|| (s.clone(), picked.clone()))
        };
        servers.iter().filter_map(changed).collect()
    }

    pub fn is_saving(&self) -> bool {
        *self.saving.borrow()
    }

    /// Saves the choice of the working servers where it changed. True when all is saved: the dialog may close.
    pub async fn save(&self, servers: &[Server], drawn: impl Fn()) -> bool {
        let changed = self.changed(servers);
        if changed.is_empty() {
            return true;
        }
        self.saving.replace(true);
        self.error.replace(None);
        drawn();
        let saves = changed.iter().map(|(s, paths)| async move {
            let options = CallOptions {
                summary: Some(format!("レビューの対象リポジトリを {} 個にする", paths.len())),
                ..CallOptions::default()
            };
            let params = json!({ "paths": paths }).to_string();
            daemons::call_with(&s.id, "watch", &params, options).await
        });
        let results = join_all(saves).await;
        let mut failed = Vec::new();
        for ((s, paths), out) in changed.iter().zip(results) {
            match out {
                // It is what is watched now, should another fail and the dialog stay open.
                Ok(text) => {
                    let watched = serde_json::from_str(&text).unwrap_or_else(|_| paths.clone());
                    self.change(&s.id, |c| c.watched = Some(Ok(watched)));
                }
                Err(e) => failed.push(format!("{}：{}", s.name, lists::why(&e))),
            }
            lists::outdated(&s.id);
        }
        self.saving.replace(false);
        let saved = failed.is_empty();
        if !saved {
            self.error.replace(Some(failed.join("\n")));
        }
        drawn();
        saved
    }

    pub fn draw<'t>(&self, t: &'t Tree, servers: &[Server]) -> NodeRef<'t> {
        let choices = self.choices.borrow();
        let words = self.words.borrow();
        let mut children = vec![
            t.text(format!(
                "選んだリポジトリの Pull request を、ページの下の段に出します。working server ごとに {MAX_REPOS} 個まで選べます。選べるのは、Claude Code が信頼しているフォルダーにある GitHub のリポジトリです。"
            ))
            .small(),
            t.field("words", "")
                .kind(FieldKind::Search)
                .placeholder("repo の名前やフォルダーで絞り込む")
                .value(words.as_str())
                .on_change(NARROW)
                .key("repos-words"),
        ];
        let words = js::trim(&words).to_lowercase();
        let waiting = Choice::default();
        for s in servers {
            let choice = choices.get(&s.id).unwrap_or(&waiting);
            children.push(choice.draw(t, s, &words));
        }
        if let Some(why) = &*self.error.borrow() {
            children.push(t.text(why).small().tone(Tone::Danger));
        }
        let chosen: usize = choices.values().filter_map(|c| c.picked.as_ref()).map(Vec::len).sum();
        children.push(t.text(format!("{chosen} 個のリポジトリを選択中")).small());
        let saving = self.is_saving();
        t.dialog("対象リポジトリ", children)
            .actions([
                t.button("キャンセル", CLOSE),
                t.button(if saving { "保存中…" } else { "保存" }, SAVE)
                    .primary()
                    .when(saving, NodeRef::busy),
            ])
            .on_close(CLOSE)
            .key("repos")
    }
}

impl Choice {
    /// The repositories the working server offers, with those it watches ticked.
    fn draw<'t>(&self, t: &'t Tree, server: &Server, words: &str) -> NodeRef<'t> {
        let nothing: Vec<RepoOption> = Vec::new();
        let options = match &self.options {
            Some(Ok(options)) => options,
            _ => &nothing,
        };
        let ticked = self.picked.as_deref().unwrap_or_default();
        let is_ticked = |path: &str| ticked.iter().any(|p| p == path);
        let matches = |text: &str| words.is_empty() || text.to_lowercase().contains(words);
        let tick = |label: String, path: &str| {
            t.checkbox("repo", label, is_ticked(path))
                .hint(path)
                .on_change(TICK)
                .key(key_of(&server.id, path))
        };

        // Chosen before, but no longer among the options on GitHub: shown first so they can be taken off.
        let mut boxes = Vec::new();
        if let Some(Ok(options)) = &self.options {
            for path in ticked.iter().filter(|p| matches(p)) {
                let there = options.iter().find(|o| o.path == *path);
                let label = match there {
                    Some(o) if o.github.is_some() => continue,
                    Some(_) => "GitHub にない repo",
                    None => "見つからない repo",
                };
                boxes.push(tick(label.into(), path));
            }
        }
        let failed = match &self.watched {
            Some(Err(why)) => Some(format!("選んでいるリポジトリを読めませんでした：{why}")),
            _ => None,
        };
        let is_waiting = failed.is_none() && (self.watched.is_none() || self.options.is_none());
        let mut more = 0;
        if failed.is_none() && !is_waiting {
            let on_github = options.iter().filter_map(|o| Some((o.github.as_ref()?, &o.path)));
            let found: Vec<_> = on_github
                .filter(|(name, path)| matches(&format!("{name} {path}")))
                .collect();
            more = found.len().saturating_sub(MAX_SHOWN);
            for (name, path) in found.into_iter().take(MAX_SHOWN) {
                let full = !is_ticked(path) && ticked.len() >= MAX_REPOS;
                boxes.push(tick(name.clone(), path).when(full, NodeRef::disabled));
            }
        }
        let instead = if is_waiting {
            Some("読み込み中…".to_owned())
        } else if failed.is_some() {
            failed.clone()
        } else if !boxes.is_empty() {
            None
        } else if let Some(Err(why)) = &self.options {
            Some(why.clone())
        } else if !words.is_empty() {
            Some("一致する repo がありません。".into())
        } else {
            Some("選べる repo がありません。".into())
        };
        boxes.extend(instead.map(|text| t.text(text).small()));
        if more > 0 {
            boxes.push(
                t.text(format!(
                    "ほかに {more} 個あります。名前やフォルダーで絞り込んでください。"
                ))
                .small(),
            );
        }
        let list = t.column(boxes);
        let mut children = vec![t.scroll(list, Some(LIST_HEIGHT)).key(format!("repos {}", server.id))];

        let elsewhere: Vec<&str> = options
            .iter()
            .filter(|o| o.github.is_none() && !is_ticked(&o.path) && matches(&o.path))
            .map(|o| o.path.as_str())
            .collect();
        if !is_waiting && failed.is_none() && !elsewhere.is_empty() {
            let why = t.text("origin が GitHub にないので、選べません。").small();
            let paths = t.text(elsewhere.join("\n")).mono();
            children.push(
                t.disclosure(format!("GitHub にない repo（{}）", elsewhere.len()), [why, paths])
                    .key(format!("elsewhere {}", server.id)),
            );
        }
        t.section(&server.name, children)
            .icon("server")
            .trailing([t.text(format!("{} / {MAX_REPOS} を選択中", ticked.len())).small()])
    }
}
