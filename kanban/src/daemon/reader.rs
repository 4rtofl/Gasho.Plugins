// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The kanban of one working server: which repositories it watches and the board plugin chosen for each (kept in the
//! data-dir), and what it last read of them. It reads while someone looks: the hub part asks for the board every minute
//! while it shows, and a request that finds the last reading older than a minute starts the next one. However many
//! browsers look, it reads at most once a minute. A repository that fails keeps what it read before, with the error. The
//! board plugin's `fetch` runs in every other reading, and not while few of GitHub's GraphQL points are left for the
//! hour; what it keeps for itself is in a file of its own for each repository. The cards put in "Blocked" by hand are
//! kept in blocked.json beside the watched repositories, and dropped once a reading finds them gone or done.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gasho_plugin::daemon::github;
use gasho_plugin::daemon::host::{self, LogLevel};
use gasho_plugin::files::{write_json, write_whole};
use gasho_plugin::tasks::map_concurrent;
use gasho_plugin::text::{from_json, js_head};
use gasho_plugin::time::now;
use gasho_plugin::{ExecError, PluginError, js};
use serde_json::{Map, Value, json};

use crate::card::{Cards, RepoChange, RepoError, RepoOption, Watched};
use crate::daemon::board::{
    BLOCKED_NOTE_MAX, BlockedRecord, MAX_REPOS, Material, RepoList, blocked_of, is_plugin_name, note_of, target_of,
};
use crate::daemon::code::{PluginCode, hash_of};
use crate::daemon::engine::{self, FETCH_MAX_BYTES, Failed, Keep};
use crate::daemon::lock::Lock;
use crate::daemon::read::{folder_name, gh_error, name_args, parse_name, read_repo, repo_options};
use crate::daemon::{dates, folder};

/// A request finds a reading due when the last one started this long ago (the hub part asks every 60 seconds).
const READ_EVERY_MS: u64 = 50_000;
/// "今すぐ見直す" does not read again when the last reading started less than this ago.
const REFRESH_MIN_MS: u64 = 10_000;
/// Repositories read at the same time (each is `git worktree list` and `gh` twice).
const PARALLEL: usize = 4;
/// The repositories that can be watched are listed again when the folders change, or when the list is this old.
const OPTIONS_MAX_AGE_MS: u64 = 5 * 60_000;
/// The same for the dialog that shows them.
const OPTIONS_SHOWN_AGE_MS: u64 = 30_000;
/// The name GitHub has for a watched repository is read again when this old.
const NAMES_MAX_AGE_MS: u64 = 60 * 60_000;
/// A board plugin's `fetch` runs in a reading when it last ran this long ago: every other reading, as they are a minute
/// apart. Reading a repository costs 2 of GitHub's GraphQL points (5000 an hour), so 120 an hour while the board shows; a
/// `fetch` that costs as much adds 60.
const FETCH_EVERY_MS: u64 = 110_000;
/// `fetch` waits for the next hour while fewer GraphQL points than this are left, for the person's own gh and the other
/// plugins.
const FETCH_RESERVE_POINTS: f64 = 1000.0;
/// How many versions of a board plugin's `fetch` what they gave a repository is kept of: a few browsers may each keep one.
const KEEP_GIVEN: usize = 4;

/// What a board plugin's `fetch` last did for a repository.
struct Fetched {
    plugin: String,
    /// When the reading it ran in started.
    at: u64,
    value: Option<Rc<Value>>,
    error: Option<String>,
}

#[derive(Default)]
struct Reader {
    watched: Vec<String>,
    /// The board plugin chosen for each of them, by path.
    plugins: Map<String, Value>,
    material: HashMap<String, Rc<Material>>,
    errors: HashMap<String, String>,
    fetched: HashMap<String, Fetched>,
    /// What each version of `fetch` (by its plugin and the hash of its code) gave a repository last, the ones that gave or
    /// were asked for last at the end.
    given: HashMap<String, Given>,
    /// Repositories whose board plugin's code changed: their `fetch` runs in the next reading.
    refetch: HashSet<String>,
    /// By the name an origin says (in lower case), the name GitHub has now, and when it was read.
    names: HashMap<String, (String, u64)>,
    /// `fetch` waits until then: few GraphQL points were left.
    fetch_paused_until: u64,
    updated_at: Option<u64>,
    checking: bool,
    again: bool,
    started_at: Option<u64>,
    options: Option<Options>,
    /// The cards put in "Blocked": what is here is what the board shows; the file follows it.
    blocked: Vec<BlockedRecord>,
}

struct Options {
    at: u64,
    folders: Vec<String>,
    list: RepoList,
}

type Version = (String, String);
/// What `fetch` gave (none: undefined), by its version.
type Given = Vec<(Version, Option<Rc<Value>>)>;

gasho_plugin::part_static! {
    static READER: RefCell<Reader> = RefCell::default();
    /// The listing of the repositories, one at a time.
    static LISTING: Lock = Lock::default();
    /// The `watch` going on, one at a time.
    static WATCHING: Lock = Lock::default();
}

fn with<T>(f: impl FnOnce(&mut Reader) -> T) -> T {
    READER.with(|r| f(&mut r.borrow_mut()))
}

fn log(what: &str, e: &impl std::fmt::Display) {
    host::log(LogLevel::Warn, &format!("kanban: {what}: {e}"));
}

fn data(file: &str) -> PathBuf {
    Path::new(&host::data_dir()).join(file)
}

/// The JSON of `file`: none when it is not there, or cannot be read (`what` is then logged).
fn read_file(file: &Path, what: &str) -> Option<Value> {
    let read = match std::fs::read(file) {
        Ok(bytes) => from_json(&String::from_utf8_lossy(&bytes)).map_err(|e| e.to_string()),
        Err(e) if e.kind() == ErrorKind::NotFound => return None,
        Err(e) => Err(e.to_string()),
    };
    read.map_err(|e| log(what, &e)).ok()
}

// ---- the files ----

/// The board plugins of `v` ({ path: name }) for the repositories of `paths`; anything else is left out.
fn plugins_of(v: &Value, paths: &[String]) -> Map<String, Value> {
    let all = v.as_object().into_iter().flatten();
    let chosen = all.filter(|(path, name)| paths.contains(path) && name.as_str().is_some_and(is_plugin_name));
    chosen.map(|(path, name)| (path.clone(), name.clone())).collect()
}

fn once(paths: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for path in paths {
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

/// Takes the watched repositories and the Blocked cards from their files. A file that is not there or cannot be read
/// changes nothing: at first, none is watched, and none is in "Blocked". What a kanban that ran before this one wrote
/// last is in them, so they are read again before each change.
pub fn load() {
    if let Some(v) = read_file(&data("watched.json"), "could not read the watched repositories") {
        let paths = v["paths"].as_array().into_iter().flatten();
        let mut paths = once(paths.filter_map(|p| p.as_str().map(Into::into)));
        paths.truncate(MAX_REPOS);
        with(|r| {
            r.plugins = plugins_of(&v["plugins"], &paths);
            r.watched = paths;
        });
    }
    if let Some(v) = read_file(&data("blocked.json"), "could not read the Blocked cards") {
        with(|r| r.blocked = blocked_of(&v));
    }
}

fn save_blocked() -> std::io::Result<()> {
    write_json(data("blocked.json"), &json!({ "blocked": with(|r| r.blocked.clone()) }))
}

// ---- the board ----

impl Reader {
    fn plugin(&self, path: &str) -> Option<&str> {
        self.plugins.get(path)?.as_str()
    }

    /// The board plugin of `path`, when it has a `fetch`.
    fn fetcher(&self, path: &str) -> Option<Rc<PluginCode>> {
        folder::fetcher(self.plugin(path)?)
    }

    /// Whether the board plugin of `path` has a `fetch` to run in this reading.
    fn fetch_due(&self, path: &str, fresh: bool) -> bool {
        let last = self.fetched.get(path);
        self.fetcher(path).is_some()
            && (fresh
                || self.refetch.contains(path)
                || last.is_none_or(|f| now().saturating_sub(f.at) >= FETCH_EVERY_MS))
    }

    /// The last reading started less than `ms` ago.
    fn started_within(&self, ms: u64) -> bool {
        self.started_at.is_some_and(|at| now().saturating_sub(at) < ms)
    }

    /// The watched repository whose primary checkout is `primary`, as last read.
    fn repo(&self, primary: &str) -> Option<(&String, &Rc<Material>)> {
        let read = self.watched.iter().filter_map(|p| Some((p, self.material.get(p)?)));
        read.into_iter().find(|(_, m)| m.primary.path == primary)
    }

    fn keep_given(&mut self, path: &str, version: Version, value: Option<Rc<Value>>) {
        let given = self.given.entry(path.into()).or_default();
        given.retain(|(v, _)| *v != version);
        given.push((version, value));
        let old = given.len().saturating_sub(KEEP_GIVEN);
        given.drain(..old);
    }

    fn label(&self, path: &str) -> String {
        let listed = || {
            let list = &self.options.as_ref()?.list;
            list.repos.iter().find(|o| o.path == path)?.github.clone()
        };
        let read = self.material.get(path).map(|m| m.repo.clone());
        read.or_else(listed).unwrap_or_else(|| folder_name(path))
    }

    /// The repositories that could not be read, and those whose `fetch` failed.
    fn shown_errors(&self) -> impl Iterator<Item = RepoError> {
        self.watched.iter().filter_map(|p| {
            let error = self.errors.get(p).or_else(|| self.fetched.get(p)?.error.as_ref())?;
            (!error.is_empty()).then(|| RepoError {
                path: p.clone(),
                repo: self.label(p),
                error: error.clone(),
            })
        })
    }

    /// The board, with all that was read of its repositories.
    fn snapshot(&self) -> Value {
        let repos = self.watched.iter().filter_map(|p| {
            let mut m = json!(**self.material.get(p)?);
            if let Some(plugin) = self.plugin(p) {
                m["plugin"] = plugin.into();
            }
            if let Some(value) = self.fetched.get(p).and_then(|f| f.value.as_deref()) {
                m["fetched"] = value.clone();
            }
            Some(m)
        });
        let mut board = json!({
            "watched": self.watched,
            "plugins": self.plugins,
            "repos": repos.collect::<Vec<_>>(),
            "errors": self.shown_errors().collect::<Vec<_>>(),
        });
        if let Some(at) = self.updated_at {
            board["updatedAt"] = at.into();
        }
        if self.checking {
            board["checking"] = true.into();
        }
        if now() < self.fetch_paused_until {
            board["fetchPausedUntil"] = self.fetch_paused_until.into();
        }
        let blocked: Vec<_> = self
            .blocked
            .iter()
            .filter(|b| self.repo(&b.target.primary).is_some())
            .collect();
        if !blocked.is_empty() {
            board["blocked"] = json!(blocked);
        }
        board["pluginsVersion"] = folder::version().into();
        board
    }
}

fn snapshot() -> Value {
    with(|r| r.snapshot())
}

/// Starts the next reading when one is due.
pub fn start_due() {
    if !with(|r| r.started_within(READ_EVERY_MS)) {
        read(false);
    }
}

/// The board as last read; starts the next reading when one is due.
#[cfg(not(target_family = "wasm"))]
pub fn board() -> Value {
    start_due();
    snapshot()
}

/// The watched repositories that were read, by the path they were chosen by.
pub fn repos() -> Vec<(String, Rc<Material>)> {
    with(|r| {
        let read = r
            .watched
            .iter()
            .filter_map(|p| Some((p.clone(), r.material.get(p)?.clone())));
        read.collect()
    })
}

/// The watched repositories, as chosen.
pub fn watched() -> Vec<Watched> {
    with(|r| {
        let one = |path: &String| Watched {
            path: path.clone(),
            repo: r.material.get(path).map(|m| m.repo.clone()),
            plugin: r.plugin(path).map(Into::into),
        };
        r.watched.iter().map(one).collect()
    })
}

/// The board plugin chosen for the repository `path`.
pub fn plugin_of(path: &str) -> Option<String> {
    with(|r| r.plugin(path).map(Into::into))
}

pub fn updated_at() -> Option<u64> {
    with(|r| r.updated_at)
}

/// The cards put in "Blocked", of every repository.
pub fn blocked() -> Vec<BlockedRecord> {
    with(|r| r.blocked.clone())
}

/// How the reading of the repositories stands, without their cards.
pub fn told() -> Cards {
    let read = repos().into_iter().map(|(_, m)| m.primary.path.clone()).collect();
    with(|r| Cards {
        watched: r.watched.clone(),
        read,
        errors: r.shown_errors().collect(),
        updated_at: r.updated_at,
        checking: r.checking,
        fetch_paused_until: Some(r.fetch_paused_until).filter(|until| now() < *until),
        ..Cards::default()
    })
}

/// Reads now ("今すぐ見直す") without what gasho-daemon kept of gh, unless a reading is going on or started just before.
pub fn refresh() -> Value {
    if !with(|r| r.checking || r.started_within(REFRESH_MIN_MS)) {
        read(true);
    }
    snapshot()
}

/// The repositories to choose from ("表示するリポジトリ"): what git could tell of.
pub async fn shown() -> Vec<RepoOption> {
    options(OPTIONS_SHOWN_AGE_MS, &[]).await.0.repos
}

/// The repositories that can be watched, and whether they were listed just now: listed again when the folders changed, the
/// list is older than `max_age`, or git failed to make it whole and it lacks one of those `wanted`. A folder that never
/// answers (a mount that is gone) does not have the others listed each time.
async fn options(max_age: u64, wanted: &[String]) -> (RepoList, bool) {
    let _listing = LISTING.with(Lock::clone).lock().await;
    let folders = host::folders();
    let kept = with(|r| {
        let o = r.options.as_ref()?;
        let takes = o.folders == folders && now().saturating_sub(o.at) < max_age;
        let has = |path: &String| o.list.repos.iter().any(|o| o.path == *path);
        (takes && (o.list.failed.is_empty() || wanted.iter().all(has))).then(|| o.list.clone())
    });
    if let Some(list) = kept {
        return (list, false);
    }
    let list = repo_options(folders.clone()).await;
    for (dir, why) in &list.failed {
        log(&format!("could not list the repository of {dir}"), why);
    }
    let options = Options {
        at: now(),
        folders,
        list: list.clone(),
    };
    with(|r| r.options = Some(options));
    (list, true)
}

/// Whether each of `paths` is a repository on GitHub that is `offered`; or why not.
fn choosable(offered: &RepoList, paths: &[String]) -> Result<(), String> {
    let mut bad: Vec<&str> = Vec::new();
    for path in paths {
        if offered.find(path)?.is_none_or(|option| option.github.is_none()) {
            bad.push(path);
        }
    }
    if bad.is_empty() {
        return Ok(());
    }
    Err(format!("選べない repo です：{}", bad.join("、")))
}

/// Changes which repositories are watched from now on, and with which board plugins, and keeps them in the file. One
/// added must be a repository on GitHub that can be watched now.
pub async fn choose(change: RepoChange) -> Result<(), PluginError> {
    let _watching = WATCHING.with(Lock::clone).lock().await;
    if !change.plugins.values().flatten().all(|name| is_plugin_name(name)) {
        return Err(PluginError::user("カンバン用のプラグインの指定が正しくありません。"));
    }
    load();
    let (paths, mut plugins) = with(|r| (r.watched.clone(), r.plugins.clone()));
    let paths = paths.into_iter().filter(|p| !change.drop.contains(p));
    let next = once(paths.chain(change.add));
    for (path, name) in change.plugins {
        match name {
            Some(name) => drop(plugins.insert(path, name.into())),
            None => drop(plugins.shift_remove(&path)),
        }
    }
    set(next, plugins.into()).await
}

/// Watches { paths } from now on, with the board plugins { plugins } ({ path: name }; the ones chosen before when it is
/// not given): what the kanban's screen asked before 1.5.
#[cfg(not(target_family = "wasm"))]
pub async fn watch(params: &Value) -> Result<Value, PluginError> {
    let _watching = WATCHING.with(Lock::clone).lock().await;
    let paths: Option<Vec<String>> = params["paths"]
        .as_array()
        .and_then(|all| all.iter().map(|p| p.as_str().map(Into::into)).collect());
    let Some(paths) = paths else {
        return Err(PluginError::user("表示するリポジトリの指定が正しくありません。"));
    };
    let plugins = params.get("plugins");
    let named = |v: &Value| v.as_str().is_some_and(is_plugin_name);
    let right = match plugins {
        None => true,
        Some(Value::Object(all)) => all.values().all(named),
        Some(Value::Array(all)) => all.iter().all(named),
        Some(_) => false,
    };
    if !right {
        return Err(PluginError::user("カンバン用のプラグインの指定が正しくありません。"));
    }
    load();
    let given = plugins.cloned().unwrap_or_else(|| with(|r| r.plugins.clone().into()));
    set(once(paths.into_iter()), given).await?;
    Ok(snapshot())
}

/// Watches `next` from now on, with the board plugins `given`, by path, and keeps them in the file. Each must be a
/// repository on GitHub that can be watched now, or one watched already (whose folder may be gone: it can stay until it
/// is taken off).
async fn set(next: Vec<String>, given: Value) -> Result<(), PluginError> {
    if next.len() > MAX_REPOS {
        return Err(PluginError::user(format!(
            "表示するリポジトリは、1 台の working server に {MAX_REPOS} 個までです。"
        )));
    }
    let added: Vec<String> = with(|r| next.iter().filter(|p| !r.watched.contains(p)).cloned().collect());
    if !added.is_empty() {
        // Those the dialog was offered are in the list it got, kept a while; it is made again only for others.
        for max_age in [OPTIONS_MAX_AGE_MS, OPTIONS_SHOWN_AGE_MS] {
            let (offered, now) = options(max_age, &added).await;
            match choosable(&offered, &added) {
                Ok(()) => break,
                // Listed again, it would be the same, after as long a wait for a folder that does not answer.
                Err(why) if now || max_age == OPTIONS_SHOWN_AGE_MS => return Err(PluginError::user(why)),
                Err(_) => {}
            }
        }
    }
    let (chosen, moved, to_fetch, differs) = with(|r| {
        let chosen = plugins_of(&given, &next);
        // A repository given a board plugin with a `fetch` is read again, for what its `state` gets.
        let to_fetch = next.iter().any(|p| {
            let name = chosen.get(p).and_then(Value::as_str);
            name != r.plugin(p) && name.is_some_and(|n| folder::fetcher(n).is_some())
        });
        let differs = !chosen.iter().eq(r.plugins.iter());
        (chosen, next != r.watched, to_fetch, differs)
    });
    if moved || differs {
        write_json(data("watched.json"), &json!({ "paths": next, "plugins": chosen }))
            .map_err(|e| PluginError::internal(format!("could not save the watched repositories: {e}")))?;
    }
    with(|r| {
        r.watched = next;
        r.plugins = chosen;
        let Reader {
            watched,
            plugins,
            material,
            errors,
            given,
            fetched,
            ..
        } = r;
        material.retain(|p, _| watched.contains(p));
        errors.retain(|p, _| watched.contains(p));
        given.retain(|p, _| watched.contains(p));
        // What another plugin fetched is not for this one's `state`.
        fetched.retain(|p, f| plugins.get(p).is_some_and(|name| *name == f.plugin));
    });
    if moved || to_fetch {
        read(false);
    }
    Ok(())
}

/// Puts the card { primary, path } (a worktree) or { primary, pr } (an open pull request without a worktree) of a watched
/// repository in "Blocked", with { note } (whom it waits for, and for what; may be empty), and keeps it in the file. The
/// card must be on the board as last read, and not done (its pull request merged or closed).
pub fn block(params: &Value) -> Result<Value, PluginError> {
    let note = match &params["note"] {
        Value::Null => Some(""),
        note => note.as_str(),
    };
    let (Some(target), Some(note)) = (target_of(params), note) else {
        return Err(PluginError::user("Blocked にするカードの指定が正しくありません。"));
    };
    let Some(note) = note_of(note) else {
        return Err(PluginError::user(format!("一言は {BLOCKED_NOTE_MAX} 文字までです。")));
    };
    match with(|r| Some(r.repo(&target.primary)?.1.blockable(&target))) {
        None => return Err(PluginError::user(format!("見ていない repo です：{}", target.primary))),
        Some(false) => {
            return Err(PluginError::user(
                "このカードは Blocked にできません。worktree が消えたか、Pull request がマージ・クローズされています。",
            ));
        }
        Some(true) => {}
    }
    let record = BlockedRecord {
        target,
        note: note.into(),
        at: now().into(),
    };
    change_blocked(|all| {
        all.retain(|b| b.target != record.target);
        all.push(record);
    })
}

/// Takes the card { primary, path } or { primary, pr } out of "Blocked" (none when it is not there).
pub fn unblock(params: &Value) -> Result<Value, PluginError> {
    let Some(target) = target_of(params) else {
        return Err(PluginError::user("Blocked を外すカードの指定が正しくありません。"));
    };
    if !with(|r| r.blocked.iter().any(|b| b.target == target)) {
        return Ok(snapshot());
    }
    change_blocked(|all: &mut Vec<BlockedRecord>| all.retain(|b: &BlockedRecord| b.target != target))
}

fn change_blocked(change: impl FnOnce(&mut Vec<BlockedRecord>)) -> Result<Value, PluginError> {
    if let Some(v) = read_file(&data("blocked.json"), "could not read the Blocked cards") {
        with(|r| r.blocked = blocked_of(&v));
    }
    let before = with(|r| {
        let before = r.blocked.clone();
        change(&mut r.blocked);
        before
    });
    if let Err(e) = save_blocked() {
        // Back to what the file has.
        with(|r| r.blocked = before);
        log("could not save the Blocked cards", &e);
        return Err(PluginError::user(format!("Blocked を保存できませんでした：{e}")));
    }
    Ok(snapshot())
}

/// The code of the board plugins `names` changed (saved in their folder): the repositories that chose one of them with a
/// `fetch` are read again, for what the new `fetch` gives.
pub fn plugins_changed(names: &BTreeSet<String>) {
    let read_now = with(|r| {
        let changed = |p: &&String| r.plugin(p).is_some_and(|n| names.contains(n)) && r.fetcher(p).is_some();
        let due: Vec<String> = r.watched.iter().filter(changed).cloned().collect();
        // Only while the board shows somewhere (it was read lately); else in the next reading.
        let read_now = !due.is_empty() && r.started_within(2 * READ_EVERY_MS);
        r.refetch.extend(due);
        read_now
    });
    if read_now {
        read(false);
    }
}

/// What `state` and `headings` get for a repository.
pub struct Placing {
    /// The repository: JSON.
    pub material: String,
    /// What its `fetch` gave.
    pub fetched: Option<Rc<Value>>,
}

/// The watched repository whose primary checkout is `primary`, with what its board plugin `name` gets, whose code is
/// `hash` (none without a `fetch`): what the board has for the plugin chosen now; for one a board keeps from before
/// (another plugin, or an earlier version), what that `fetch` gave last.
pub fn placing(primary: &str, name: &str, hash: Option<&str>) -> Option<Placing> {
    with(|r| {
        let (path, material) = r.repo(primary)?;
        let (path, material) = (path.clone(), json!(**material).to_string());
        let chosen = r.plugin(&path) == Some(name) && folder::fetcher(name).as_ref().map(|c| c.hash.as_str()) == hash;
        let fetched = if chosen {
            r.fetched.get(&path).and_then(|f| f.value.clone())
        } else {
            let version = (name.to_owned(), hash.unwrap_or_default().to_owned());
            let given = r
                .given
                .get(&path)
                .and_then(|all| all.iter().find(|(v, _)| *v == version));
            let given = given.map(|(_, value)| value.clone());
            if let Some(value) = &given {
                r.keep_given(&path, version, value.clone());
            }
            given.flatten()
        };
        Some(Placing { material, fetched })
    })
}

// ---- a reading ----

/// Reads the watched repositories; `fresh`: without what gasho-daemon kept of gh, and every `fetch` with them.
fn read(fresh: bool) {
    let starts = with(|r| {
        if r.watched.is_empty() {
            return false;
        }
        if r.checking {
            // The repositories changed while reading: read again after it, for the ones just added.
            r.again = true;
            return false;
        }
        r.checking = true;
        r.started_at = Some(now());
        true
    });
    if !starts {
        return;
    }
    gasho_plugin::spawn(async move {
        read_all(fresh).await;
        let again = with(|r| {
            r.checking = false;
            std::mem::take(&mut r.again)
        });
        if again {
            read(false);
        }
    });
}

async fn read_all(fresh: bool) {
    dates::refresh().await;
    let watched = with(|r| r.watched.clone());
    let (options, _) = options(OPTIONS_MAX_AGE_MS, &watched).await;
    let due = with(|r| r.watched.iter().any(|p| r.fetch_due(p, fresh)));
    let fetching = due && fetch_allowed().await;
    let watched = with(|r| r.watched.clone());
    let read = map_concurrent(watched, PARALLEL, |path| {
        let option = options.find(&path).map(|o| o.cloned());
        async move {
            let read = read_one(option, fresh).await;
            let Some(material) = with(|r| r.keep_read(&path, read)) else {
                return false;
            };
            if fetching && with(|r| r.fetch_due(&path, fresh)) {
                fetch(&path, &material, fresh).await;
            }
            true
        }
    });
    if read.await.contains(&true) {
        with(|r| r.updated_at = Some(now()));
    }
}

/// Without what gasho-daemon kept of gh, or with it.
fn max_age(fresh: bool) -> Option<u32> {
    fresh.then_some(0)
}

async fn read_one(option: Result<Option<RepoOption>, String>, fresh: bool) -> Result<Material, String> {
    let option = option?.ok_or("Claude Code が信頼しているフォルダーの repo ではないので、見られません。")?;
    let github = option.github.filter(|g| !g.is_empty());
    let github = github.ok_or("origin が GitHub の repo ではないので、見られません。")?;
    let repo = name_of(&github).await?;
    read_repo(&option.path, &repo, max_age(fresh)).await
}

impl Reader {
    /// Keeps what a reading of `path` gave; the material, when there is one.
    fn keep_read(&mut self, path: &str, read: Result<Material, String>) -> Option<Rc<Material>> {
        // It may have been taken off meanwhile.
        if !self.watched.iter().any(|p| p == path) {
            return None;
        }
        match read {
            Ok(material) => {
                let material = Rc::new(material);
                self.material.insert(path.into(), material.clone());
                self.errors.remove(path);
                // With the material that shows it, so that no board shows a done card in "Blocked".
                self.drop_done(&material);
                Some(material)
            }
            Err(error) => {
                self.errors.insert(path.into(), error);
                None
            }
        }
    }

    /// Drops the Blocked cards of `m` that it no longer has, or whose pull request was merged or closed.
    fn drop_done(&mut self, m: &Material) {
        let stays = |b: &BlockedRecord| b.target.primary != m.primary.path || m.blockable(&b.target);
        if !self.blocked.iter().all(stays) {
            // The daemon part before this one may have written since: only what is done goes.
            if let Some(v) = read_file(&data("blocked.json"), "could not read the Blocked cards") {
                self.blocked = blocked_of(&v);
            }
            self.blocked.retain(stays);
            let all = json!({ "blocked": self.blocked });
            if let Err(e) = write_json(data("blocked.json"), &all) {
                log("could not save the Blocked cards", &e);
            }
        }
    }
}

/// `repo` (as a clone's origin says it) by the name GitHub has now, which its search takes. One GitHub does not find keeps
/// its own name until it is read again; when GitHub cannot be read, it is read again in the next reading.
async fn name_of(repo: &str) -> Result<String, String> {
    let known = with(|r| r.names.get(&repo.to_lowercase()).cloned());
    if let Some((name, at)) = &known
        && now().saturating_sub(*at) < NAMES_MAX_AGE_MS
    {
        return Ok(name.clone());
    }
    let options = github::ReadOptions {
        timeout_ms: Some(15_000),
        ..github::ReadOptions::default()
    };
    let json = match github::read(name_args(repo), options).await {
        Ok(out) => out.stdout,
        // gh fails for a repository GitHub does not find, with GitHub's answer on its output.
        Err(e) if e.stdout.contains("\"data\"") => e.stdout,
        Err(e) => {
            log(&format!("could not read the name GitHub has for {repo}"), &e.message);
            return Ok(known.map_or_else(|| repo.into(), |(name, _)| name));
        }
    };
    let name = parse_name(&json).map_err(|e| format!("読み込めませんでした：{e}"))?;
    let name = name.unwrap_or_else(|| repo.into());
    with(|r| r.names.insert(repo.to_lowercase(), (name.clone(), now())));
    Ok(name)
}

/// Whether `fetch` may run: not while fewer than FETCH_RESERVE_POINTS GraphQL points are left (`gh api rate_limit` costs
/// none).
async fn fetch_allowed() -> bool {
    if with(|r| now() < r.fetch_paused_until) {
        return false;
    }
    with(|r| r.fetch_paused_until = 0);
    let options = github::ReadOptions {
        timeout_ms: Some(15_000),
        ..github::ReadOptions::default()
    };
    let read = match github::read(["api", "rate_limit"], options).await {
        Ok(out) => from_json::<Value>(&out.stdout).map_err(|e| e.to_string()),
        Err(e) => Err(e.message),
    };
    // Without the points left, fetch still runs: a gh that cannot answer this fails in the reading anyway.
    let read = read.unwrap_or_else(|e| {
        log("could not read how many of GitHub's points are left", &e);
        Value::Null
    });
    let graphql = &read["resources"]["graphql"];
    let (remaining, reset) = (graphql["remaining"].as_f64(), graphql["reset"].as_f64());
    match (remaining, reset) {
        (Some(remaining), Some(reset)) if remaining < FETCH_RESERVE_POINTS => {
            with(|r| r.fetch_paused_until = (reset * 1000.0) as u64);
            false
        }
        _ => true,
    }
}

// ---- `fetch` ----

/// Why a command `fetch` ran failed.
fn command_error(command: &str, e: &Failed) -> String {
    if e.code == "ENOENT" {
        return format!("working server に {command} がありません。");
    }
    if e.killed {
        return format!("{command} が時間内に終わりませんでした。");
    }
    let text = format!("{}\n{}", e.stderr.as_deref().unwrap_or_default(), e.message);
    let mut lines = text.split('\n').map(js::trim);
    let first = lines.find(|l| !l.is_empty() && !l.starts_with("Command failed"));
    format!(
        "{command} が失敗しました：{}",
        js_head(first.unwrap_or("原因が分かりません"), 200)
    )
}

/// Why `fetch` failed: gh's words when what it threw came from gh, the command's when from a command, the plugin's
/// otherwise.
fn fetch_error(name: &str, e: Failed) -> String {
    let why = match e.from.as_deref() {
        Some("gh") => gh_error(&ExecError {
            exit_code: e.code.as_i64().and_then(|c| i32::try_from(c).ok()),
            not_found: e.code == "ENOENT",
            killed: e.killed,
            for_person: e.for_person,
            stdout: String::new(),
            stderr: e.stderr.unwrap_or_default(),
            message: e.message,
        }),
        Some(command) => command_error(command, &e),
        None => e.message,
    };
    format!("カンバン用のプラグイン（{name}）の fetch が失敗しました：{why}")
}

/// The file of what the board plugin `name` keeps for the repository `path`.
fn store_file(name: &str, path: &str) -> PathBuf {
    data("stores").join(name).join(format!("{}.json", hash_of(path)))
}

/// Keeps `value` (JSON; none for undefined) in `file`, for the repository `path`.
fn keep(file: &Path, path: &str, value: Option<&str>) -> Result<(), String> {
    let value = value.map(|v| format!(",\"value\":{v}")).unwrap_or_default();
    let json = format!("{{\"path\":{}{value}}}", json!(path));
    if json.len() > FETCH_MAX_BYTES {
        let max = FETCH_MAX_BYTES / 1024;
        return Err(format!("store に入れる値が大きすぎます（JSON で {max}KB まで）。"));
    }
    write_whole(file, format!("{json}\n")).map_err(|e| e.to_string())
}

/// Runs the `fetch` of the board plugin chosen for `path`, and keeps what it gives.
async fn fetch(path: &str, material: &Material, fresh: bool) {
    let Some((name, code, at)) = with(|r| {
        r.refetch.remove(path);
        Some((r.plugin(path)?.to_owned(), r.fetcher(path)?, r.started_at?))
    }) else {
        return;
    };
    let file = store_file(&name, path);
    let kept = read_file(&file, &format!("could not read what {name} kept for {path}"));
    let kept = kept.and_then(|v| v.get("value").map(Value::to_string));
    let owner = path.to_owned();
    let keeps: Keep = Rc::new(move |value| keep(&file, &owner, value));
    let gave = engine::fetch(&code, json!(material).to_string(), fresh, kept, keeps).await;
    let gave = gave.and_then(|json| {
        let value = json.map(|j| from_json::<Value>(&j)).transpose();
        value.map_err(|e| engine::failed(e.to_string()))
    });
    with(|r| {
        if !r.watched.iter().any(|p| p == path) {
            return;
        }
        let (value, error) = match gave {
            Ok(value) => {
                let value = value.map(Rc::new);
                r.keep_given(path, (name.clone(), code.hash.clone()), value.clone());
                (value, None)
            }
            Err(e) => {
                let last = r.fetched.get(path).filter(|f| f.plugin == name);
                (last.and_then(|f| f.value.clone()), Some(fetch_error(&name, *e)))
            }
        };
        // It may have been given another plugin while this ran.
        if r.plugin(path) == Some(&name) {
            let fetched = Fetched {
                plugin: name,
                at,
                value,
                error,
            };
            r.fetched.insert(path.into(), fetched);
        }
    });
}
