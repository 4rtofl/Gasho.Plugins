// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! How Session List Rewind puts the sidebar's sessions in categories: one per repository on each working server, and
//! one per folder for the sessions outside a repository. The same as src/web/categories.ts of the web part of plugin
//! API 1, from what daemons gives the hub part in place of the web part's SessionListContext:
//!
//! - the sessions, the one used last first (the order gasho-hub gives them in), so that the categories come out in the
//!   order they were last used, and the sessions in each too;
//! - the worktrees of those sessions, and the other worktrees of the repositories registered with each working server
//!   (those without sessions): a session's worktree is the one whose sessions name it.
//!
//! Gasho draws them, and puts over this order the one the person dragged things into.

use std::collections::{HashMap, HashSet};

use gasho_plugin::view::{MachineInfo, Session, Worktree};

/// A category of the sidebar's sessions: a heading, which folds, and the sessions under it.
#[derive(Clone, Debug, PartialEq)]
pub struct Category {
    /// The working server's id and the repository's folder, with U+001F between: the same whenever drawn, and in the
    /// plugin's next versions (Gasho keeps the dragged order and the folding by it), and the same as the web part's.
    pub id: String,
    /// The repository's name (its GitHub repository's, or its folder's), or the folder's outside a repository.
    pub title: String,
    /// Dimmer text after the title: the folder it is in when another heading on its working server has its name, and
    /// the working server's name when there are several.
    pub description: Option<String>,
    /// Shown on hover over the heading: the working server and the folder.
    pub hint: String,
    /// The worktree (machine, path) whose folder the heading's "＋" starts a session in.
    pub launch: Option<(String, String)>,
    /// In the order they show by default.
    pub sessions: Vec<CategorySession>,
}

/// A session in a category.
#[derive(Clone, Debug, PartialEq)]
pub struct CategorySession {
    pub machine: String,
    pub session_id: String,
    /// The line under its name: its worktree's branch, when the category's sessions are in more than one worktree.
    pub description: Option<String>,
}

fn basename(path: &str) -> &str {
    path.split('/').rfind(|s| !s.is_empty()).unwrap_or(path)
}

/// A repository's name off GitHub, as Gasho gives it to web.js: its folder's name, without the ".git" of a bare
/// repository.
fn repository_name(folder: &str) -> &str {
    let name = basename(folder);
    name.strip_suffix(".git").filter(|n| !n.is_empty()).unwrap_or(name)
}

/// A worktree's name under a session: its branch, or its folder's name (HEAD detached, or outside a repository).
fn worktree_name(w: &Worktree) -> String {
    w.branch.clone().unwrap_or_else(|| basename(&w.path).to_owned())
}

/// The ends of the paths (as lists of folder names), as far up as it takes to tell them apart; at the top, the whole
/// path.
fn path_ends(paths: &[Vec<&str>]) -> Vec<String> {
    let mut n = 1;
    loop {
        let labels: Vec<String> = paths
            .iter()
            .map(|p| {
                if n >= p.len() {
                    format!("/{}", p.join("/"))
                } else {
                    format!("…/{}", p[p.len() - n..].join("/"))
                }
            })
            .collect();
        let unique = labels.iter().collect::<HashSet<_>>().len() == labels.len();
        if unique || paths.iter().all(|p| n >= p.len()) {
            return labels;
        }
        n += 1;
    }
}

/// Whether a word starts at k: at a mark (/, -, _, . or a space), where small letters turn to a capital, or letters to
/// digits and back.
fn word_start(s: &[char], k: usize) -> bool {
    let c = s[k];
    if !c.is_alphanumeric() {
        return true;
    }
    let Some(b) = k.checked_sub(1).map(|i| s[i]) else {
        return false;
    };
    if !b.is_alphanumeric() {
        return false;
    }
    (c.is_uppercase() && b.is_lowercase()) || c.is_numeric() != b.is_numeric()
}

/// The labels without the start they share with another, from the word where they differ: …/GashoPlugins and …-fork
/// for …/GashoPlugins and …/GashoPlugins-fork. Gasho cuts a heading's description at its end, so on a phone only its
/// start shows. A label the start of another stays whole, and so does one whose rest another path ends with.
fn shorten(labels: &[String], paths: &[String]) -> Vec<String> {
    let chars: Vec<Vec<char>> = labels.iter().map(|l| l.chars().collect()).collect();
    chars
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let same = chars
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, m)| l.iter().zip(m).take_while(|(a, b)| a == b).count())
                .max()
                .unwrap_or(0);
            if same >= l.len() {
                return labels[i].clone();
            }
            let mut k = same;
            while k > 1 && !word_start(l, k) {
                k -= 1;
            }
            let rest: String = l[k..].iter().collect();
            if k > 1 && !paths.iter().enumerate().any(|(j, p)| j != i && p.ends_with(&rest)) {
                format!("…{rest}")
            } else {
                labels[i].clone()
            }
        })
        .collect()
}

/// For folders of the same name, where each is: the end of the path of the folder it is in, as far up as it takes to
/// tell them apart (…/Project and …/GashoPlugins for /u/Project/GashoPlugins and /u/Project/GashoPlugins/GashoPlugins).
/// When two are in one folder (clones side by side, both named after the repository on GitHub), the end of its own
/// path (…/Gasho and …-fork for /u/repos/Gasho and /u/repos/Gasho-fork).
fn folder_labels(folders: &[&str]) -> Vec<String> {
    let paths: Vec<Vec<&str>> = folders
        .iter()
        .map(|f| f.split('/').filter(|s| !s.is_empty()).collect())
        .collect();
    let parents: Vec<Vec<&str>> = paths.iter().map(|p| p[..p.len().saturating_sub(1)].to_vec()).collect();
    let unique = parents.iter().map(|p| p.join("/")).collect::<HashSet<_>>().len() == parents.len();
    let by = if unique { parents } else { paths };
    let full: Vec<String> = by.iter().map(|p| format!("/{}", p.join("/"))).collect();
    shorten(&path_ends(&by), &full)
}

struct Building<'a> {
    id: String,
    machine: MachineInfo,
    /// The repository's folder (of its main worktree), or the folder outside a repository.
    folder: String,
    title: String,
    /// Its worktrees, the one of the session used last first.
    worktrees: Vec<&'a Worktree>,
    sessions: Vec<(&'a Session, &'a Worktree)>,
}

/// The categories of `sessions` (the one used last first) in their `worktrees`, in the order they show by default.
/// `machines` gives the working servers' names; a session in no worktree is left out (Gasho puts it in "その他").
pub fn categories<'a>(machines: &[MachineInfo], sessions: &'a [Session], worktrees: &'a [Worktree]) -> Vec<Category> {
    let machine_of = |id: &str| {
        machines
            .iter()
            .find(|m| m.id == id)
            .cloned()
            .unwrap_or_else(|| MachineInfo {
                id: id.to_owned(),
                name: id.to_owned(),
            })
    };
    let mut worktree_of: HashMap<(&str, &str), &Worktree> = HashMap::new();
    for w in worktrees {
        for s in &w.sessions {
            worktree_of.entry((w.machine.as_str(), s.as_str())).or_insert(w);
        }
    }
    // The working server's name goes with the repository's when there are several, as in Gasho's own list.
    let several = machines.len() > 1;
    let mut all: Vec<Building> = Vec::new();
    let category_of = |all: &mut Vec<Building<'a>>, w: &'a Worktree| -> usize {
        let folder = w.repo.as_deref().unwrap_or(&w.path);
        // The same whenever drawn: Gasho keeps the dragged order and the folding by it.
        let id = format!("{}\u{1f}{folder}", w.machine);
        let i = match all.iter().position(|c| c.id == id) {
            Some(i) => i,
            None => {
                all.push(Building {
                    id,
                    machine: machine_of(&w.machine),
                    folder: folder.to_owned(),
                    title: w
                        .github
                        .as_ref()
                        .map_or_else(|| repository_name(folder).to_owned(), |g| g.name.clone()),
                    worktrees: Vec::new(),
                    sessions: Vec::new(),
                });
                all.len() - 1
            }
        };
        if !all[i].worktrees.iter().any(|x| std::ptr::eq(*x, w)) {
            all[i].worktrees.push(w);
        }
        i
    };
    for s in sessions {
        // A session without a worktree would go in Gasho's "その他".
        if let Some(w) = worktree_of.get(&(s.machine.as_str(), s.id.as_str())) {
            let i = category_of(&mut all, w);
            all[i].sessions.push((s, w));
        }
    }
    // The worktrees without sessions are those of the repositories registered with their working server: their
    // category is there even without a session, for its "＋".
    for w in worktrees {
        category_of(&mut all, w);
    }

    // Headings of the same name on a working server (a folder outside a repository and the repository in it, a fork
    // and its upstream in two clones) tell the folder they are in, shown even on a phone, where the hint is not.
    let mut same_name: Vec<((&str, &str), Vec<usize>)> = Vec::new();
    for (i, c) in all.iter().enumerate() {
        let k = (c.machine.id.as_str(), c.title.as_str());
        match same_name.iter_mut().find(|(n, _)| *n == k) {
            Some((_, cs)) => cs.push(i),
            None => same_name.push((k, vec![i])),
        }
    }
    let mut place: HashMap<usize, String> = HashMap::new();
    for (_, cs) in &same_name {
        if cs.len() < 2 {
            continue;
        }
        let folders: Vec<&str> = cs.iter().map(|i| all[*i].folder.as_str()).collect();
        for (i, label) in cs.iter().zip(folder_labels(&folders)) {
            place.insert(*i, label);
        }
    }

    all.iter()
        .enumerate()
        .map(|(i, c)| {
            // The folder goes before the server's name: on a phone, only the start of the description shows.
            let parts: Vec<&str> = [
                place.get(&i).map(String::as_str),
                several.then_some(c.machine.name.as_str()),
            ]
            .into_iter()
            .flatten()
            .collect();
            // The worktree a session is in is told only when they are not all in one.
            let spread = c
                .sessions
                .iter()
                .map(|(_, w)| w.path.as_str())
                .collect::<HashSet<_>>()
                .len()
                > 1;
            // "＋" starts in the repository's main worktree; without it here (a bare repository), in the one used last.
            let launch = c.worktrees.iter().find(|w| w.path == c.folder).or(c.worktrees.first());
            Category {
                id: c.id.clone(),
                title: c.title.clone(),
                description: (!parts.is_empty()).then(|| parts.join(" · ")),
                hint: format!("{} · {}", c.machine.name, c.folder),
                launch: launch.map(|w| (w.machine.clone(), w.path.clone())),
                sessions: c
                    .sessions
                    .iter()
                    .map(|(s, w)| CategorySession {
                        machine: s.machine.clone(),
                        session_id: s.id.clone(),
                        description: spread.then(|| worktree_name(w)),
                    })
                    .collect(),
            }
        })
        .collect()
}
