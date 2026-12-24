// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the screens read, through the operations of [`crate::ops`], and keep for all of them: one item, and by it the
//! rest of its screen, and the issues and pull requests of a worktree.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::github;
use gasho_plugin::gh::parts::attachment_urls;
use gasho_plugin::reads::{Latest, Reads, Watch, WatchAll};
use gasho_plugin::view::{Context, Worktree};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::ItemTab;
use super::model::{Event, Family, File, Item, Items, Links, Log, Meta, News, Projects, Stack, Status};
use super::news;
use super::place::{Place, full_name};
use crate::core::{ask_fresh, refresh_seconds};
use crate::gh::Kind;
use crate::ops;

/// What a view comes to is read again when it is older than this.
const STALE: Duration = Duration::from_secs(30);
/// The copies of images are asked for again only then: gasho-daemon keeps them for longer than a screen is looked at.
const IMAGE_STALE: Duration = Duration::from_secs(10 * 60);
/// How many conversations no screen shows any more are kept: one may take 8 MB (detail.rs), of the memory of a component.
const KEPT: usize = 6;
/// The log of a job that finished does not change.
const LOG_STALE: Duration = Duration::from_secs(10 * 60);
const DAY_SECONDS: f64 = 24.0 * 60.0 * 60.0;
/// The images of a screen that are asked for, at most.
const IMAGES_MAX: usize = 50;

/// owner/name, the number, and the kind it is, or is read as.
type OfItem = (String, u32, Kind);
/// owner/name, and the number of a pull request or of a job.
type OfPlace<N> = (String, N);
/// The same of a pull request, with its head and its base.
type OfPull = (String, u32, String, String);

gasho_plugin::part_static! {
    static ITEM: Reads<OfItem, Item> = reads(|key: OfItem, _| async move {
        let repo = key.0.clone();
        let item: Item = of_item("item")(key, false).await?;
        // A view shows it: what is read here is what the person sees.
        news::seen(&repo, &item);
        Ok(item)
    }).shows_time().keep(KEPT);
    static META: Reads<OfItem, Meta> = reads(of_item("comments")).keep(KEPT);
    static LINKS: Reads<OfItem, Links> = reads(of_item("links"));
    static EVENTS: Reads<OfItem, Vec<Event>> = reads(of_item("events"));
    static FAMILY: Reads<OfItem, Family> = reads(of_item("sub-issues"));
    static PROJECTS: Reads<OfItem, Projects> = reads(of_item("projects"));
    static STACK: Reads<OfPull, Stack> = reads(|(repo, number, head, base), _| {
        ask("stack", json!({ "repo": repo, "number": number, "head": head, "base": base }))
    });
    static FILES: Reads<OfPlace<u32>, Vec<File>> = reads(|(repo, number), _| {
        ask("files", json!({ "repo": repo, "number": number }))
    });
    static LOGS: Reads<OfPlace<u64>, Log> = Reads::new(|(repo, job): OfPlace<u64>, _| {
        ask("log", json!({ "repo": repo, "job": job }))
    }).stale_after(LOG_STALE);
    static STATUS: Reads<(), Status> = Reads::new(|_, _| ask("status", json!({})));
    static IMAGES: Reads<String, String> =
        Reads::new(|url: String, _| async move { github::attachment_src(&url).await.map_err(failed) }).stale_after(IMAGE_STALE);
    static TABS: Reads<OfWorktree, Items> = reads(|of: OfWorktree, _| ask("items", of.params()));
    static NEWS: Reads<OfNews, BTreeMap<String, News>> = reads(|(repo, items): OfNews, _| {
        let items: Vec<Value> = items.iter().map(|(kind, n)| json!({ "kind": kind.as_str(), "number": n })).collect();
        ask("news", json!({ "repo": repo, "items": items }))
    });
}

fn reads<K, V, F>(read: impl Fn(K, bool) -> F + 'static) -> Reads<K, V>
where
    K: Ord + Clone + 'static,
    V: PartialEq + 'static,
    F: Future<Output = Result<V, PluginError>> + 'static,
{
    Reads::new(read).stale_after(STALE).every(|_, _| every())
}

/// How often what shows is read again: the setting, None when it is off.
fn every() -> Option<Duration> {
    let seconds = refresh_seconds();
    (seconds > 0.0).then(|| Duration::from_secs_f64(seconds.min(DAY_SECONDS)))
}

/// The settings changed: the interval may be another one.
pub fn settings_changed() {
    ITEM.with(Reads::retime);
    META.with(Reads::retime);
    LINKS.with(Reads::retime);
    EVENTS.with(Reads::retime);
    FAMILY.with(Reads::retime);
    PROJECTS.with(Reads::retime);
    STACK.with(Reads::retime);
    FILES.with(Reads::retime);
    TABS.with(Reads::retime);
    NEWS.with(Reads::retime);
    STATUS.with(|r| r.outdate(|()| true));
}

/// The image shows from its address then, as one that anyone may read does.
fn failed(e: gasho_plugin::ExecError) -> PluginError {
    PluginError::user(e.message)
}

/// What the operation `op` gives.
async fn ask<T: DeserializeOwned>(op: &'static str, mut params: Value) -> Result<T, PluginError> {
    params["op"] = op.into();
    let answer = ops::run(ops::Kind::Read, &params).await?;
    serde_json::from_value(answer).map_err(|e| PluginError::internal(format!("the answer of {op}: {e}")))
}

/// Reads an operation of one item. That it is to come from GitHub itself is said by [`Reading::reload`], for all of them
/// at once.
fn of_item<T: DeserializeOwned + 'static>(op: &'static str) -> impl Fn(OfItem, bool) -> Answer<T> {
    move |(repo, number, kind), _| {
        let params = json!({ "repo": repo, "number": number, "kind": kind.as_str() });
        Box::pin(ask(op, params))
    }
}

type Answer<T> = std::pin::Pin<Box<dyn Future<Output = Result<T, PluginError>>>>;

// ---- one item ----

/// What the screen of one item has of it now.
pub struct Page {
    pub item: Latest<Item>,
    pub meta: Latest<Meta>,
    /// Read while the conversation shows.
    pub events: Latest<Vec<Event>>,
    pub links: Latest<Links>,
    pub stack: Latest<Stack>,
    pub family: Latest<Family>,
    pub projects: Latest<Projects>,
    /// Read while their tab shows.
    pub files: Latest<Vec<File>>,
    /// Of the jobs that are open, by their numbers.
    pub logs: BTreeMap<u64, Latest<Log>>,
    /// What shows in place of the images of its texts, by their addresses.
    pub images: BTreeMap<String, String>,
}

/// What the view of one item looks at.
pub struct Reading {
    item: Watch<OfItem, Item>,
    meta: Watch<OfItem, Meta>,
    events: Watch<OfItem, Vec<Event>>,
    links: Watch<OfItem, Links>,
    stack: Watch<OfPull, Stack>,
    family: Watch<OfItem, Family>,
    projects: Watch<OfItem, Projects>,
    files: Watch<OfPlace<u32>, Vec<File>>,
    logs: WatchAll<OfPlace<u64>, Log>,
    images: WatchAll<String, String>,
}

/// The item of a place, read as the kind it was asked as: the answer says which it is.
fn asked(place: &Place) -> Option<OfItem> {
    let (repo, number) = place.item()?;
    Some((repo.to_owned(), number, place.kind.unwrap_or(Kind::Issues)))
}

impl Reading {
    pub fn new(instance: &str, context: &Context, place: &Place) -> Self {
        Self {
            item: ITEM.with(|r| r.watch(instance, context, asked(place))),
            meta: META.with(|r| r.watch(instance, context, None)),
            events: EVENTS.with(|r| r.watch(instance, context, None)),
            links: LINKS.with(|r| r.watch(instance, context, None)),
            stack: STACK.with(|r| r.watch(instance, context, None)),
            family: FAMILY.with(|r| r.watch(instance, context, None)),
            projects: PROJECTS.with(|r| r.watch(instance, context, None)),
            files: FILES.with(|r| r.watch(instance, context, None)),
            logs: LOGS.with(|r| r.watch_all(instance, context, [])),
            images: IMAGES.with(|r| r.watch_all(instance, context, [])),
        }
    }

    pub fn update(&self, context: &Context, place: &Place) {
        self.item.update(context, asked(place));
    }

    /// What there is now, for the tab that shows and the jobs that are open. What it is of an item that the others are read
    /// by is known once it was read.
    pub fn page(&self, context: &Context, place: &Place, tab: ItemTab, jobs: &BTreeSet<u64>) -> Page {
        let item = self.item.latest();
        let read = item.value.as_deref().zip(place.repo.as_ref());
        let key = read.map(|(i, repo)| (repo.clone(), i.number, i.kind));
        let of = |kind: Kind| key.clone().filter(|k| k.2 == kind);
        self.meta.update(context, key.clone());
        let tab = read.map_or(tab, |(i, _)| tab.shown(i.kind));
        self.events
            .update(context, key.clone().filter(|_| tab == ItemTab::Conversation));
        self.links.update(context, key.clone());
        self.projects.update(context, key.clone());
        self.family.update(context, of(Kind::Issues));
        let pull = read.and_then(|(i, repo)| {
            let (head, base) = (i.head.clone()?, i.base.clone()?);
            (i.kind == Kind::Pulls).then(|| (repo.clone(), i.number, head, base))
        });
        self.stack.update(context, pull);
        let files = of(Kind::Pulls).filter(|_| tab == ItemTab::Files);
        self.files
            .update(context, files.map(|(repo, number, _)| (repo, number)));
        let jobs = jobs.iter().filter(|_| tab == ItemTab::Checks);
        let jobs: Vec<OfPlace<u64>> = read
            .into_iter()
            .flat_map(|(_, repo)| jobs.clone().map(|job| (repo.clone(), *job)))
            .collect();
        self.logs.update(context, jobs.iter().cloned());
        let meta = self.meta.latest();
        let urls = item.value.as_deref().map(|i| images_of(i, meta.value.as_deref()));
        let urls = urls.unwrap_or_default();
        self.images.update(context, urls.iter().cloned());
        let src = |url: &String| self.images.latest(url).value.map(|src| (*src).clone());
        Page {
            images: urls.iter().filter_map(|url| Some((url.clone(), src(url)?))).collect(),
            item,
            meta,
            events: self.events.latest(),
            links: self.links.latest(),
            stack: self.stack.latest(),
            family: self.family.latest(),
            projects: self.projects.latest(),
            files: self.files.latest(),
            logs: jobs.iter().map(|of| (of.1, self.logs.latest(of))).collect(),
        }
    }

    /// Reads all of it again from GitHub.
    pub fn reload(&self, place: &Place) {
        if let Some(repo) = &place.repo {
            ask_fresh(repo);
        }
        self.item.reload();
        self.meta.reload();
        self.events.reload();
        self.links.reload();
        self.stack.reload();
        self.family.reload();
        self.projects.reload();
        self.files.reload();
    }

    /// The files there are now.
    pub fn files(&self) -> Option<Rc<Vec<File>>> {
        self.files.latest().value
    }

    /// Reads the log of a job again.
    pub fn reload_log(&self, place: &Place, job: u64) {
        if let Some(repo) = &place.repo {
            LOGS.with(|r| r.reload(&(repo.clone(), job)));
        }
    }
}

/// The addresses of the images pasted on GitHub in the texts of an item, the newest texts first.
fn images_of(item: &Item, meta: Option<&Meta>) -> Vec<String> {
    let comments = item.comments.iter().rev().map(|c| &c.body);
    let reviews = item.reviews.iter().rev().map(|r| &r.body);
    let threads = meta
        .into_iter()
        .flat_map(|m| m.reviews.iter().rev())
        .flat_map(|r| &r.threads);
    let on_lines = threads.flat_map(|of| &of.comments).map(|c| &c.body);
    let texts = [&item.body].into_iter().chain(comments).chain(reviews).chain(on_lines);
    let mut urls: Vec<String> = Vec::new();
    for url in texts.flat_map(|text| attachment_urls(text)) {
        if urls.len() < IMAGES_MAX && !urls.contains(&url) {
            urls.push(url);
        }
    }
    urls
}

// ---- a worktree's ----

/// A worktree, as its issues and pull requests are read.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct OfWorktree {
    /// owner/name.
    pub repo: String,
    path: String,
    branch: Option<String>,
    /// The folder of its repository.
    repo_dir: Option<String>,
}

/// owner/name, and the items asked about.
type OfNews = (String, Vec<(Kind, u32)>);

impl OfWorktree {
    /// None for one that is not on GitHub.
    pub fn of(w: &Worktree) -> Option<Self> {
        let there = |v: &Option<String>| v.clone().filter(|t| !t.is_empty());
        Some(Self {
            repo: full_name(w.github.as_ref()?),
            path: w.path.clone(),
            branch: there(&w.branch),
            repo_dir: there(&w.repo),
        })
    }

    fn params(&self) -> Value {
        let mut params = json!({ "repo": self.repo, "worktree": self.path });
        let more = [("branch", &self.branch), ("repoDir", &self.repo_dir)];
        for (name, value) in more.into_iter().filter_map(|(n, v)| Some((n, v.as_ref()?))) {
            params[name] = value.as_str().into();
        }
        params
    }
}

/// For its tabs: read when they are asked for.
pub fn tabs(of: &OfWorktree) -> Latest<Items> {
    TABS.with(|r| r.glance(of))
}

/// These tabs are not as they were read any more. Nothing here looks at them but the apps that show them, which are told
/// to ask for them again: they are read then ([`tabs`]).
pub fn outdate_tabs(which: impl Fn(&OfWorktree) -> bool) {
    TABS.with(|r| r.outdate(which));
    gasho_plugin::refresh();
}

/// What its tabs show now.
pub fn known_tabs(of: &OfWorktree) -> Latest<Items> {
    TABS.with(|r| r.latest(of))
}

/// What the screen of an item showed is no news of it any more.
pub fn news_seen(repo: &str, number: u32) {
    NEWS.with(|r| r.outdate(|(of, items)| of == repo && items.iter().any(|(_, n)| *n == number)));
}

/// What the reads in the background take, for the settings.
pub fn status(instance: &str, context: &Context) -> Watch<(), Status> {
    STATUS.with(|r| r.watch(instance, context, ()))
}

/// What came since the screens of these items were last open.
pub fn news(repo: &str, items: Vec<(Kind, u32)>) -> Latest<BTreeMap<String, News>> {
    NEWS.with(|r| r.glance(&(repo.to_owned(), items)))
}
