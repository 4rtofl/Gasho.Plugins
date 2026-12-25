// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The panels beside a session: the runs of Actions, the projects and the packages of its repository, and one of each.
//!
//! The panels that the buttons of the session's header open (`actions`, `projects`, `packages`) show their list, and one
//! of it when their params name one: from the list to it and back, it is one view, so that the app shows the list where
//! it was scrolled. The panels `run`, `project` and `package` show the same for the links that people kept.

mod actions;
mod packages;
mod projects;

use std::cell::RefCell;
use std::rc::Rc;

use gasho_plugin::daemon::{host, worktrees};
use gasho_plugin::reads::{Latest, Reads, Watch};
use gasho_plugin::tree::{EventValue, NodeRef, Tab, Target, Tone, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, SessionRepo, View, ViewContext};
use gasho_plugin::{PluginError, invalidate, js};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::data::{Board, MissingScope, PackageDetail, Packages, Projects, RunDetail, Runs};
use crate::{Answer, Repo};

pub struct Panel {
    context: Context,
    list: Box<dyn Side>,
    one: Box<dyn Side>,
}

impl View for Panel {
    fn new(instance: String, context: Context) -> Self {
        let id = context.get().id.clone();
        let (list, one): (Box<dyn Side>, Box<dyn Side>) = match id.as_str() {
            "projects" | "project" => (
                Reading::<Projects>::new(&instance, &context),
                Reading::<Board>::new(&instance, &context),
            ),
            "packages" | "package" => (
                Reading::<Packages>::new(&instance, &context),
                Reading::<PackageDetail>::new(&instance, &context),
            ),
            _ => (
                Reading::<Runs>::new(&instance, &context),
                Reading::<RunDetail>::new(&instance, &context),
            ),
        };
        Self { context, list, one }
    }

    fn update(&self, before: &ViewContext) {
        self.list.update(before);
        self.one.update(before);
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        self.side().render(t)
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        self.side().handle(&event, &screen);
        Ok(())
    }
}

impl Panel {
    fn side(&self) -> &dyn Side {
        let shown = if is_one(&self.context.get()) {
            &self.one
        } else {
            &self.list
        };
        &**shown
    }
}

/// Whether a panel shows one run, project or package, and not their list.
fn is_one(context: &ViewContext) -> bool {
    match context.id.as_str() {
        "run" | "project" | "package" => true,
        "projects" => context.param("number").is_some(),
        "packages" => context.param("name").is_some(),
        _ => context.param("id").is_some(),
    }
}

/// The list or one of it, as a [`Panel`] has them.
trait Side {
    fn update(&self, before: &ViewContext);
    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t>;
    fn handle(&self, event: &UiEvent, screen: &Screen);
}

/// What a panel shows, read of a repository.
trait Shows: PartialEq + Sized + 'static {
    /// One of a list, not the list.
    const ONE: bool;

    /// What the panels read of it, one for all of them.
    fn reads() -> Reads<Ask, Self>;

    /// What the params ask for: those of the method. None when they name none that there can be.
    fn params(context: &ViewContext, place: &Place) -> Option<Params>;

    /// The head, and what is under it.
    fn draw<'t>(t: &'t Tree, shown: &Shown<'_, Self>) -> NodeRef<'t>;

    /// The params that a choice in it asks for, in place of those `shown` has.
    fn choose(_event: &UiEvent, _shown: &Shown<'_, Self>) -> Option<PanelParams> {
        None
    }
}

type Params = Vec<(&'static str, String)>;

/// Those of a panel, as its context has them.
type PanelParams = Vec<(String, String)>;

/// A read: of which repository, and the params of the method.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Ask {
    repo: Repo,
    params: Params,
}

impl Ask {
    /// As a method takes them: without those that are "".
    fn params(&self, fresh: bool) -> Value {
        let params = self.params.iter().filter(|(_, v)| !v.is_empty());
        let mut params: Map<String, Value> = params.map(|(n, v)| ((*n).into(), v.as_str().into())).collect();
        params.insert("fresh".into(), fresh.into());
        params.into()
    }
}

/// What a method answered.
fn typed<T: DeserializeOwned>(answer: Answer) -> Result<T, PluginError> {
    serde_json::from_value(answer?.into()).map_err(|e| PluginError::internal(format!("an answer of its own: {e}")))
}

struct Reading<T: Shows> {
    instance: String,
    context: Context,
    read: Watch<Ask, T>,
    folds: RefCell<Folds>,
    /// The params asked of the app that have not come yet, in order. What the person chooses next is chosen on top of the
    /// last ones: they see it in the select already.
    asked: RefCell<Vec<PanelParams>>,
}

/// The parts that the person opened (true) or closed, by their keys, the last one last.
type Folds = Vec<(String, bool)>;

/// What a side draws from.
struct Shown<'a, T> {
    context: Rc<ViewContext>,
    place: Place,
    params: Option<Params>,
    read: Latest<T>,
    folds: &'a Folds,
}

impl<T: Shows> Reading<T> {
    fn new(instance: &str, context: &Context) -> Box<Self> {
        let ask = Self::ask(&context.get());
        Box::new(Self {
            instance: instance.into(),
            context: context.clone(),
            read: T::reads().watch(instance, context, ask),
            folds: RefCell::default(),
            asked: RefCell::default(),
        })
    }

    /// None while the other side shows.
    fn ask(context: &ViewContext) -> Option<Ask> {
        if is_one(context) != T::ONE {
            return None;
        }
        let place = Place::of(context);
        let params = T::params(context, &place)?;
        let repo = place.repo.ok()?;
        Some(Ask { repo, params })
    }

    fn with<R>(&self, context: Rc<ViewContext>, f: impl FnOnce(&Shown<'_, T>) -> R) -> R {
        let place = Place::of(&context);
        f(&Shown {
            params: T::params(&context, &place),
            context,
            place,
            read: self.read.latest(),
            folds: &self.folds.borrow(),
        })
    }

    fn ask_for(&self, params: PanelParams, screen: &Screen) {
        let context = self.context.get();
        screen.replace_panel(&context.id, &params);
        let mut asked = self.asked.borrow_mut();
        if same(&params, &context.params) {
            // Back at what shows: there may be no update to wait for.
            asked.clear();
        } else {
            asked.push(params);
        }
    }

    /// What the person sees as chosen: the context with the params asked for last.
    fn chosen(&self) -> Rc<ViewContext> {
        let context = self.context.get();
        match self.asked.borrow().last() {
            Some(params) => Rc::new(ViewContext {
                params: params.clone(),
                ..ViewContext::clone(&context)
            }),
            None => context,
        }
    }
}

/// Whether two are the same params, in whatever order.
fn same(a: &[(String, String)], b: &[(String, String)]) -> bool {
    a.len() == b.len() && a.iter().all(|p| b.contains(p))
}

impl<T: Shows> Side for Reading<T> {
    fn update(&self, before: &ViewContext) {
        let context = self.context.get();
        if !same(&before.params, &context.params) {
            let mut asked = self.asked.borrow_mut();
            // Those that came, with the ones before them; all of them when the person went elsewhere.
            let came = asked.iter().position(|params| same(params, &context.params));
            let gone = came.map_or(asked.len(), |i| i + 1);
            asked.drain(..gone);
        }
        self.read.update(&self.context, Self::ask(&context));
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        self.with(self.context.get(), |shown| T::draw(t, shown))
    }

    fn handle(&self, event: &UiEvent, screen: &Screen) {
        match (event.action.as_str(), &event.key, &event.value) {
            ("reload", ..) => self.read.reload(),
            ("fold", Some(key), EventValue::Flag(open)) => {
                let mut folds = self.folds.borrow_mut();
                folds.retain(|(k, _)| k != key);
                folds.push((key.clone(), *open));
                invalidate(&self.instance);
            }
            ("repo", _, EventValue::Text(path)) => {
                self.ask_for(pairs([("repo", path.as_str())]), screen);
            }
            _ => {
                let chosen = self.chosen();
                // A choice of the tree of another repository than the one asked for since is of no use there.
                if chosen.param("repo") != self.context.get().param("repo") {
                    return;
                }
                if let Some(params) = self.with(chosen, |shown| T::choose(event, shown)) {
                    self.ask_for(params, screen);
                }
            }
        }
    }
}

impl<T> Shown<'_, T> {
    /// The head of the panel. `url`: what it shows, on GitHub. `back`: to the list, with these params.
    fn head(&self, t: &Tree, title: &str, url: Option<String>, back: Option<Target>) {
        let link = url.map(|url| t.button("GitHub", Target::url(url)).icon("external-link"));
        let idle = self.params.is_none() || self.place.repo.is_err();
        let reload = self.read.reload_button(t, "reload").when(idle, NodeRef::disabled);
        let subtitle = match &self.place.repo {
            Ok(repo) => format!("{}/{}", repo.owner, repo.name),
            Err(_) => self.place.cwd.clone(),
        };
        let head = t.header(title).subtitle(subtitle);
        let head = head.actions(link.into_iter().chain([reload]));
        if let Some(back) = back {
            head.back(back);
        }
    }

    /// Why there is nothing to show yet, or no newer: no repository, `wrong` params, an error, reading.
    fn status<'t>(&self, t: &'t Tree, wrong: &str) -> Vec<NodeRef<'t>> {
        let danger = |why: &str| t.text(why).tone(Tone::Danger);
        let mut under = Vec::new();
        if self.params.is_none() {
            under.push(danger(wrong));
        }
        match &self.place.repo {
            // The panels of the header's buttons: a folder without one is nothing wrong.
            Err(_) if !self.place.on_github && !is_one(&self.context) => {
                let none = "このセッションのフォルダーには、GitHub のリポジトリがありません。";
                under.push(t.text(none).muted());
            }
            Err(PluginError::User(why)) => under.push(danger(why)),
            _ => {}
        }
        under.extend(self.read.status(t));
        under
    }

    /// `under`, a list of the repository, in the tab of its repository when the folder holds two or more.
    fn tabbed<'t>(&self, t: &'t Tree, under: NodeRef<'t>) -> NodeRef<'t> {
        let Some(on) = self.place.inside.as_ref().filter(|_| self.place.repos.len() >= 2) else {
            return under;
        };
        let tab = |path: &String| {
            let child = if path == on {
                under
            } else {
                t.progress("読み込み中…")
            };
            Tab::new(path, path).child(child)
        };
        t.tabs(on, self.place.repos.iter().map(tab)).on_change("repo")
    }

    /// The panel `id` for the repository shown, with `params` (those that are not "").
    fn target(&self, id: &str, params: &[(&str, &str)]) -> Target {
        let all = self.place.params(params).into_iter();
        all.fold(Target::panel(id), |target, (n, v)| target.param(n, v))
    }
}

/// Where a panel is: the repositories of the session's folder that are on GitHub, and the one it is about.
struct Place {
    /// Their paths in the folder; empty in a session of one repository.
    repos: Vec<String>,
    /// The path of that one: the param `repo`, or the first.
    inside: Option<String>,
    repo: Result<Repo, PluginError>,
    on_github: bool,
    cwd: String,
}

impl Place {
    fn of(context: &ViewContext) -> Self {
        let session = context.session.clone().unwrap_or_default();
        let repos: Vec<&SessionRepo> = session.repos.iter().filter(|r| r.github.is_some()).collect();
        let asked = context.param("repo");
        let here = repos.iter().find(|r| Some(&r.path) == asked.as_ref()).or(repos.first());
        let github = here.map_or(session.github.as_ref(), |r| r.github.as_ref());
        Self {
            repo: Repo::on_github(github),
            on_github: github.is_some(),
            inside: here.map(|r| r.path.clone()),
            repos: repos.iter().map(|r| r.path.clone()).collect(),
            cwd: session.cwd.clone(),
        }
    }

    /// The branch the repository is on: that of the worktree the session is in, as gasho-daemon reads it, before the one
    /// that the session's transcript names.
    fn branch(&self, context: &ViewContext) -> Option<String> {
        let session = context.session.as_ref()?;
        let branch = match session.repos.iter().find(|r| Some(&r.path) == self.inside.as_ref()) {
            Some(repo) => repo.branch.clone(),
            None => {
                let mut worktrees = worktrees::all().into_iter();
                let worktree = worktrees.find(|w| w.sessions.contains(&session.id));
                worktree.map_or_else(|| session.branch.clone(), |w| w.branch)
            }
        };
        // At a detached HEAD, Claude Code's transcript names the branch "HEAD".
        branch.filter(|b| b != "HEAD" && !b.is_empty())
    }

    /// `params` that are not "", after the repository's.
    fn params(&self, params: &[(&str, &str)]) -> Vec<(String, String)> {
        let repo = self.inside.iter().map(|path| ("repo", path.as_str()));
        pairs(repo.chain(params.iter().copied()).filter(|(_, v)| !v.is_empty()))
    }
}

fn pairs<'a>(params: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<(String, String)> {
    params.into_iter().map(|(n, v)| (n.into(), v.into())).collect()
}

/// A command to copy: what adds a scope, or what installs a package. In a block of code, whose head has the app's button
/// that copies it at any width.
fn command<'t>(t: &'t Tree, command: &str) -> NodeRef<'t> {
    // Longer than any run of backticks in it, which would end the block.
    let longest = command.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(3.max(longest + 1));
    t.markdown(format!("{fence}sh\n{command}\n{fence}"))
}

/// gh's login lacks a scope: what it is for, and the command that adds it.
fn missing<'t>(t: &'t Tree, missing: &MissingScope, what: &str) -> NodeRef<'t> {
    let (scope, server) = (&missing.scope, host::machine().name);
    let why = format!(
        "{what}を読むには、{server} の gh のログインに {scope} の権限が要ります。{server} で次のコマンドを実行し、\
         ブラウザーで許可してから読み直してください。"
    );
    t.callout(Tone::Warning, why, [] as [NodeRef; 0])
        .children([command(t, &missing.command)])
}

/// How long ago `at` was, as GitHub writes a time.
fn ago<'t>(t: &'t Tree, at: Option<&String>) -> Option<NodeRef<'t>> {
    let at = u64::try_from(js::time(at?)?).ok()?;
    Some(t.time(at, gasho_plugin::tree::TimeFormat::Relative))
}

/// "更新 3 分前".
fn updated<'t>(t: &'t Tree, at: Option<&String>) -> Option<NodeRef<'t>> {
    Some(t.row([t.text("更新").small(), ago(t, at)?]))
}

fn small<'t>(t: &'t Tree, text: impl Into<String>) -> NodeRef<'t> {
    t.text(text).small()
}

fn empty<'t>(t: &'t Tree, text: &str) -> NodeRef<'t> {
    t.text(text).muted()
}
