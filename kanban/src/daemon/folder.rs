// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The board plugins' folder of the working server (<the kanban's data-dir>/plugins/), which updating the kanban keeps.
//! Whenever the kanban starts, it writes there again its types, its helpers and the guide for writing a plugin, and the
//! sample when its folder is not there. It reads every <name>/index.ts there with the files it imports (code.rs), when
//! it starts and whenever it is asked for them and a file there was saved since: a component cannot watch a folder, and
//! the hub part asks every few seconds while the board shows.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gasho_plugin::daemon::host::{self, LogLevel};
use gasho_plugin::time::sleep;
use serde_json::{Value, json};

use crate::daemon::code::{self, PluginCode, PluginProblem, hash_of};
use crate::daemon::dates;
use crate::daemon::engine::text::locale_compare;
use crate::daemon::engine::{self, Problem};
use crate::daemon::lock::Lock;

/// Files saved one after another (an editor, git checkout) are read once they stay as they are for this long.
const SETTLE: Duration = Duration::from_millis(300);
/// The answer waits for that this many times: the rest is read at the next asking.
const SETTLE_TIMES: usize = 5;
/// The versions of the plugins kept to be run: a board keeps an earlier one while Claude works on them (src/chat.ts).
const KEEP_VERSIONS: usize = 20;
/// What npm installs: no plugin, and its changes are not read.
const SKIP: &str = "node_modules";
/// What an older kanban placed and this one does not: taken out whenever the kanban starts.
const RETIRED: [&str; 1] = ["check.ts"];

/// Written again whenever the kanban starts: the types, the helpers, the guide and what tsc and npm need.
const PLACED: [(&str, &str); 6] = [
    ("AGENTS.md", include_str!("../../plugins/AGENTS.md")),
    ("CLAUDE.md", include_str!("../../plugins/CLAUDE.md")),
    ("package.json", include_str!("../../plugins/package.json")),
    ("place.ts", include_str!("../../plugins/place.ts")),
    ("tsconfig.json", include_str!("../../plugins/tsconfig.json")),
    ("types.ts", include_str!("../../plugins/types.ts")),
];
const EXAMPLE: &str = "example";
/// The files of example/, written only when the folder has none: each person may change it.
const SAMPLE: [(&str, &str); 3] = [
    ("index.test.ts", include_str!("../../plugins/example/index.test.ts")),
    ("index.ts", include_str!("../../plugins/example/index.ts")),
    ("stacks.ts", include_str!("../../plugins/example/stacks.ts")),
];

/// A board plugin of the folder: its code and whether it has a `fetch`, or why it cannot be used.
pub type Loaded = Result<Usable, String>;

#[derive(Clone)]
pub struct Usable {
    pub code: Rc<PluginCode>,
    pub fetch: bool,
}

/// The plugins of one version of the folder, by name.
pub type Plugins = Rc<BTreeMap<String, Loaded>>;

/// The board plugins as last read.
#[derive(Clone, Default)]
struct Set {
    /// Changes whenever the plugins or their problems change.
    version: String,
    /// Every folder with an index.ts, those that cannot be used too.
    names: Vec<String>,
    problems: Vec<PluginProblem>,
    plugins: Plugins,
}

/// The files of the folder, when each was last saved, and its size.
type Stamp = BTreeMap<PathBuf, (Option<SystemTime>, u64)>;

#[derive(Default)]
struct Folder {
    set: Set,
    /// By version, the ones read or asked for last at the end.
    versions: Vec<(String, Plugins)>,
    /// The folder's files when `set` was read.
    stamp: Stamp,
}

gasho_plugin::part_static! {
    static FOLDER: RefCell<Folder> = RefCell::default();
    static READING: Lock = Lock::default();
}

/// The board plugins' folder.
pub fn dir() -> PathBuf {
    Path::new(&host::data_dir()).join("plugins")
}

fn warn(what: &str, e: &impl std::fmt::Display) {
    host::log(LogLevel::Warn, &format!("kanban: {what}: {e}"));
}

// ---- what is there ----

/// The plugins as the kanban's screen got them before 1.5, without their code.
#[cfg(not(target_family = "wasm"))]
pub fn current() -> Value {
    FOLDER.with(|f| {
        let set = &f.borrow().set;
        let plugins = set.names.iter().filter_map(|n| set.plugins.get(n)?.as_ref().ok());
        let plugins: Vec<Value> = plugins
            .map(|p| json!({ "name": p.code.name, "hash": p.code.hash }))
            .collect();
        json!({
            "dir": dir().to_string_lossy(),
            "version": set.version,
            "names": set.names,
            "plugins": plugins,
            "problems": set.problems,
            "places": true,
        })
    })
}

pub fn version() -> String {
    FOLDER.with(|f| f.borrow().set.version.clone())
}

/// The version, the plugins, those that cannot be used too (with why), and why they cannot.
pub fn now() -> (String, Plugins, Vec<crate::card::Problem>) {
    FOLDER.with(|f| {
        let set = &f.borrow().set;
        let problems = set.problems.iter().map(|p| crate::card::Problem {
            plugin: p.plugin.clone(),
            file: p.file.clone(),
            line: p.line.and_then(|l| u32::try_from(l).ok()),
            error: p.error.clone(),
        });
        (set.version.clone(), set.plugins.clone(), problems.collect())
    })
}

pub fn names() -> Vec<String> {
    FOLDER.with(|f| f.borrow().set.names.clone())
}

/// The plugins of `version`, those that cannot be used too (with why); as last read when it does not have that version
/// (any more).
#[cfg(not(target_family = "wasm"))]
pub fn at(version: &str) -> Plugins {
    FOLDER.with(|f| {
        let mut f = f.borrow_mut();
        let Some(n) = f.versions.iter().position(|(v, _)| v == version) else {
            return f.set.plugins.clone();
        };
        let kept = f.versions.remove(n);
        let plugins = kept.1.clone();
        f.versions.push(kept);
        plugins
    })
}

/// The plugin `name` as last read, when it can be used and has a `fetch`.
pub fn fetcher(name: &str) -> Option<Rc<PluginCode>> {
    FOLDER.with(|f| {
        let f = f.borrow();
        let plugin = f.set.plugins.get(name)?.as_ref().ok()?;
        plugin.fetch.then(|| plugin.code.clone())
    })
}

// ---- writing ----

/// Writes what the kanban writes again (when it changed), and the sample when its folder is not there; takes out what an
/// older kanban placed.
fn prepare(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    for (file, text) in PLACED {
        let to = dir.join(file);
        if fs::read(&to).ok().as_deref() != Some(text.as_bytes()) {
            fs::write(to, text)?;
        }
    }
    if !dir.join(EXAMPLE).exists() {
        write_sample(&dir.join(EXAMPLE))?;
    }
    for file in RETIRED {
        match fs::remove_file(dir.join(file)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

fn write_sample(to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    SAMPLE
        .iter()
        .try_for_each(|(file, text)| fs::write(to.join(file), text))
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        if entry.file_name() == SKIP {
            continue;
        }
        if from.is_dir() {
            copy(&from, &to)?;
        } else {
            fs::write(to, fs::read(&from)?)?;
        }
    }
    Ok(())
}

/// Makes the folder of a new board plugin (`name`, checked by new_plugin_problem): empty, or a copy of the sample
/// (`sample`), example/ as it is in the folder, or as the kanban places it when that is gone. A folder of that name that
/// is there already is taken only when it is empty.
fn make(name: &str, sample: bool) -> Result<(), String> {
    let to = dir().join(name);
    match fs::read_dir(&to).map(Iterator::count) {
        Ok(1..) => return Err(format!("{name} は、もう置き場にあります。")),
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => {}
    }
    let from = dir().join(EXAMPLE);
    let made = match sample {
        false => fs::create_dir_all(&to),
        true if from.join("index.ts").exists() => copy(&from, &to),
        true => write_sample(&to),
    };
    made.map_err(|e| e.to_string())
}

/// Makes the folder of a new board plugin, and reads the plugins again: the ones whose code changed.
pub async fn create(name: &str, sample: bool) -> Result<BTreeSet<String>, String> {
    make(name, sample)?;
    let _reading = READING.with(Lock::clone).lock().await;
    Ok(read().await)
}

// ---- reading ----

/// Writes the kanban's files, and reads the plugins.
pub async fn start() {
    let _reading = READING.with(Lock::clone).lock().await;
    if let Err(e) = prepare(&dir()) {
        warn("could not write the board plugins' folder", &e);
    }
    read().await;
}

/// Reads the plugins again when a file of the folder was saved since: the ones whose code changed (or that came or went).
pub async fn look() -> BTreeSet<String> {
    let _reading = READING.with(Lock::clone).lock().await;
    let mut seen = stamp(&dir());
    if FOLDER.with(|f| f.borrow().stamp == seen) {
        return BTreeSet::new();
    }
    for _ in 0..SETTLE_TIMES {
        sleep(SETTLE).await;
        let now = stamp(&dir());
        if now == seen {
            break;
        }
        seen = now;
    }
    read().await
}

fn stamp(dir: &Path) -> Stamp {
    fn add(dir: &Path, top: bool, stamp: &mut Stamp) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            if name == SKIP || (top && name.to_string_lossy().starts_with('.')) {
                continue;
            }
            let path = entry.path();
            // Not through links to folders: they may go round.
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                add(&path, false, stamp);
                stamp.insert(path, (None, 0));
            } else if let Ok(meta) = fs::metadata(&path) {
                stamp.insert(path, (meta.modified().ok(), meta.len()));
            }
        }
    }
    let mut stamp = Stamp::new();
    add(dir, true, &mut stamp);
    stamp
}

fn folders(dir: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let plugin = entry.file_type()?.is_dir() && !name.starts_with('.') && name != SKIP;
        // A link that leads nowhere is told as the plugin's problem (code.rs).
        if plugin && fs::symlink_metadata(entry.path().join("index.ts")).is_ok() {
            names.push(name);
        }
    }
    names.sort_by(|a, b| locale_compare(a, b));
    Ok(names)
}

async fn load(dir: &Path, name: &str) -> Result<Usable, Problem> {
    let code = Rc::new(code::read(dir, name)?);
    let exports = engine::load(&code).await.map_err(|p| Problem {
        file: p.file.or_else(|| Some(format!("{name}/index.ts"))),
        ..p
    })?;
    Ok(Usable {
        code,
        fetch: exports.fetch,
    })
}

/// The version of the folder with these plugins: as 1.3 made it, so that the same folder has the same one.
fn version_of(names: &[String], hashes: &[Value], problems: &[PluginProblem]) -> String {
    let problem = |p: &PluginProblem| match p.line {
        // One that running the plugin told, whose keys came in another order.
        Some(line) if p.error.starts_with("読み込めません：") => {
            json!({ "plugin": p.plugin, "file": p.file, "error": p.error, "line": line })
        }
        _ => json!(p),
    };
    let problems: Vec<Value> = problems.iter().map(problem).collect();
    hash_of(&json!(["place", names, hashes, problems]).to_string())
}

/// Reads every plugin: the ones whose code changed.
async fn read() -> BTreeSet<String> {
    let dir = dir();
    let stamp = stamp(&dir);
    dates::refresh().await;
    let mut problems = Vec::new();
    let names = folders(&dir).unwrap_or_else(|e| {
        problems.push(PluginProblem {
            plugin: None,
            file: None,
            line: None,
            error: format!("カンバン用のプラグインの置き場を読めません：{e}"),
        });
        Vec::new()
    });
    let mut plugins = BTreeMap::new();
    let mut hashes = Vec::new();
    for name in &names {
        let loaded = load(&dir, name).await;
        if let Ok(plugin) = &loaded {
            hashes.push(json!([name, plugin.code.hash]));
        }
        let loaded = loaded.map_err(|p| {
            problems.push(PluginProblem {
                plugin: Some(name.clone()),
                file: p.file,
                line: p.line,
                error: p.error.clone(),
            });
            p.error
        });
        plugins.insert(name.clone(), loaded);
    }
    let set = Set {
        version: version_of(&names, &hashes, &problems),
        names,
        problems,
        plugins: Rc::new(plugins),
    };
    FOLDER.with(|f| {
        let mut f = f.borrow_mut();
        let hash = |plugins: &Plugins, name: &str| match plugins.get(name) {
            Some(Ok(p)) => Some(p.code.hash.clone()),
            _ => None,
        };
        let (before, now) = (f.set.plugins.clone(), set.plugins.clone());
        let changed = before
            .keys()
            .chain(now.keys())
            .filter(|n| hash(&before, n) != hash(&now, n));
        let changed = changed.cloned().collect();
        f.versions.retain(|(v, _)| *v != set.version);
        f.versions.push((set.version.clone(), set.plugins.clone()));
        let old = f.versions.len().saturating_sub(KEEP_VERSIONS);
        f.versions.drain(..old);
        f.set = set;
        f.stamp = stamp;
        changed
    })
}
