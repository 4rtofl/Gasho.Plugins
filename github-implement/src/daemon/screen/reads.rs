// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the screens read, through the operations of [`crate::ops`], and keep for all of them: one item, and by it the
//! rest of its screen, and the issues and pull requests of a worktree.

use std::collections::BTreeMap;
use std::future::Future;
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::github;
use gasho_plugin::gh::parts::attachment_urls;
use gasho_plugin::gh::{self, list};
use gasho_plugin::reads::{Latest, Reads, Watch, WatchAll};
use gasho_plugin::view::{Context, Worktree};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::change::{self, Of};
use super::model::{
    Event, Family, File, Item, Items, Links, Lock, Log, Merge, Meta, Milestone, News, Projects, RepoMeta, Stack, Status,
};
use super::place::{Place, full_name, is_same_repo};
use super::search::{Choice, Found, List, Which};
use super::{ItemTab, Looks, merge, merged, news};
use crate::core::{ask_fresh, refresh_seconds};
use crate::gh::Kind;
use crate::ops;

/// What a view comes to is read again when it is older than this.
const STALE: Duration = Duration::from_secs(30);
/// The copies of images are asked for again only then: gasho-daemon keeps them for longer than a screen is looked at.
const IMAGE_STALE: Duration = Duration::from_secs(10 * 60);
/// How many conversations no screen shows any more are kept: one may take 8 MB (detail.rs), of the memory of a component.
const KEPT: usize = 6;
/// The labels, people, milestones and repositories to choose from.
const CHOICES_STALE: Duration = Duration::from_secs(5 * 60);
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
        let (repo, since) = (key.0.clone(), change::turn());
        let item: Item = of_item("item")(key, false).await?;
        change::read(&repo, &item, since);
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
    static LOCKED: Reads<OfItem, Lock> = reads(of_item("locked"));
    static MERGE: Reads<OfPlace<u32>, Merge> = reads(|(repo, number), _| {
        ask("mergeable", json!({ "repo": repo, "number": number }))
    });
    static REPO: Reads<String, RepoMeta> = choices("meta");
    static MILESTONES: Reads<String, Vec<Milestone>> = choices("milestones");
    static TARGETS: Reads<String, Vec<String>> = choices("transfer-targets");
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

/// What to choose from in a repository, by owner/name.
fn choices<T: DeserializeOwned + PartialEq + 'static>(op: &'static str) -> Reads<String, T> {
    Reads::new(move |repo: String, _| ask(op, json!({ "repo": repo }))).stale_after(CHOICES_STALE)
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
    LOCKED.with(Reads::retime);
    MERGE.with(Reads::retime);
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

/// What GitHub finds by a name, of a list that has not all there are.
pub async fn find(repo: &str, which: Which, query: &str) -> Result<Found, PluginError> {
    let (op, params) = match which {
        Which::Assignees | Which::Reviewers => ("assignable", json!({ "repo": repo, "query": query })),
        Which::Labels => ("labels", json!({ "repo": repo, "query": query })),
        Which::Branches => ("branches", json!({ "repo": repo, "query": query })),
    };
    let answer: Value = ask(op, params).await?;
    let named = |key: &str| {
        let names = list(&answer[key]).iter().filter_map(Value::as_str);
        names.map(Choice::named).collect::<Vec<_>>()
    };
    let colored = |l: gh::Label| Choice {
        name: l.name,
        color: l.color,
        checked: false,
    };
    Ok(Found {
        choices: match which {
            Which::Assignees | Which::Reviewers => named("logins"),
            Which::Labels => gh::labels(&answer["labels"]).into_iter().map(colored).collect(),
            Which::Branches => named("names"),
        },
        more: answer["more"] == true,
    })
}

/// Something of an item was changed, or may have been: what shows is read again now, and the rest when it does.
pub fn changed(of: &Of) {
    let is_repo = |repo: &str| is_same_repo(repo, &of.repo);
    let is_item = |repo: &str, number: u32| is_repo(repo) && number == of.number;
    let is_read = |k: &OfItem| is_item(&k.0, k.1);
    ITEM.with(|r| r.outdate(is_read));
    META.with(|r| r.outdate(is_read));
    EVENTS.with(|r| r.outdate(is_read));
    PROJECTS.with(|r| r.outdate(is_read));
    LOCKED.with(|r| r.outdate(is_read));
    FILES.with(|r| r.outdate(|k| is_item(&k.0, k.1)));
    MERGE.with(|r| r.outdate(|k| is_item(&k.0, k.1)));
    // Of the items it belongs with too.
    LINKS.with(|r| r.outdate(|k| is_repo(&k.0)));
    FAMILY.with(|r| r.outdate(|k| is_repo(&k.0)));
    STACK.with(|r| r.outdate(|k| is_repo(&k.0)));
    outdate_tabs(|k| is_repo(&k.repo));
    NEWS.with(|r| r.outdate(|k| is_repo(&k.0)));
}

/// The repository has another label.
pub fn label_made(repo: &str) {
    REPO.with(|r| r.outdate(|k| is_same_repo(k, repo)));
}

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
    pub locked: Latest<Lock>,
    /// Of an open pull request.
    pub merge: Latest<Merge>,
    /// The issues and pull requests of the worktree, for a merged one of its branch.
    pub own: Latest<Items>,
    /// What there is to choose from in the repository.
    pub repo: Latest<RepoMeta>,
    /// Read once their list was opened.
    pub milestones: Latest<Vec<Milestone>>,
    pub targets: Latest<Vec<String>>,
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
    locked: Watch<OfItem, Lock>,
    merge: Watch<OfPlace<u32>, Merge>,
    own: Watch<OfWorktree, Items>,
    repo: Watch<String, RepoMeta>,
    milestones: Watch<String, Vec<Milestone>>,
    targets: Watch<String, Vec<String>>,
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
            locked: LOCKED.with(|r| r.watch(instance, context, None)),
            merge: MERGE.with(|r| r.watch(instance, context, None)),
            own: TABS.with(|r| r.watch(instance, context, None)),
            repo: REPO.with(|r| r.watch(instance, context, None)),
            milestones: MILESTONES.with(|r| r.watch(instance, context, None)),
            targets: TARGETS.with(|r| r.watch(instance, context, None)),
            files: FILES.with(|r| r.watch(instance, context, None)),
            logs: LOGS.with(|r| r.watch_all(instance, context, [])),
            images: IMAGES.with(|r| r.watch_all(instance, context, [])),
        }
    }

    pub fn update(&self, context: &Context, place: &Place) {
        self.item.update(context, asked(place));
    }

    /// What there is now, for the tab that shows and what is open. What it is of an item that the others are read by is
    /// known once it was read.
    pub fn page(&self, context: &Context, place: &Place, looks: &Looks) -> Page {
        let (tab, jobs) = (looks.tab, &looks.jobs);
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
        self.locked.update(context, key.clone());
        let stack = self.stack.latest();
        let open = read.filter(|(i, _)| merge::is_of(i));
        self.merge
            .update(context, open.map(|(i, repo)| (repo.clone(), i.number)));
        let now = context.get();
        let worktree = now.worktree.as_ref();
        let own = worktree.filter(|w| read.is_some_and(|(i, repo)| merged::may_be_of(i, repo, w)));
        self.own.update(context, own.and_then(OfWorktree::of));
        let repo = read.map(|(_, repo)| repo.clone());
        let list = |list: List| repo.clone().filter(|_| looks.lists.contains(&list));
        self.milestones.update(context, list(List::Milestones));
        self.targets.update(context, list(List::Targets));
        self.repo.update(context, repo.clone());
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
            stack,
            family: self.family.latest(),
            projects: self.projects.latest(),
            locked: self.locked.latest(),
            merge: self.merge.latest(),
            own: self.own.latest(),
            repo: self.repo.latest(),
            milestones: self.milestones.latest(),
            targets: self.targets.latest(),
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
        self.locked.reload();
        self.merge.reload();
        self.files.reload();
    }

    /// The files there are now.
    pub fn files(&self) -> Option<Rc<Vec<File>>> {
        self.files.latest().value
    }

    /// Reads the log of a job again.
    pub fn reload_merge(&self) {
        self.merge.reload();
    }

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
