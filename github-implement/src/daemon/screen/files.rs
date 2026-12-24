// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The files a pull request changes, in the folders that hold them (each folds), each marked added, modified, removed or
//! renamed, with the lines it adds and takes away; the kinds of change choose which show. The diff itself is on GitHub: a
//! file opens its diff there.

use std::collections::{BTreeMap, BTreeSet};

use gasho_plugin::tree::{Icon, NodeRef, Target, Tone, Tree};

use super::look::{Scope, grouped, line};
use super::model::{File, FileStatus, Item};

/// Folds and unfolds a folder, whose key names it.
pub const FOLD: &str = "fold";
pub const FOLD_ALL: &str = "fold-all";
pub const UNFOLD_ALL: &str = "unfold-all";
/// Shows only the files of a kind of change (its name follows), or all of them when that is what shows.
pub const ONLY: &str = "only:";
/// Folders one in another that are drawn so: a tree is at most 64 deep. The files below are rows of the last one.
const NESTED_MAX: usize = 20;

const KINDS: [FileStatus; 4] = [
    FileStatus::Added,
    FileStatus::Modified,
    FileStatus::Removed,
    FileStatus::Renamed,
];

impl FileStatus {
    /// GitHub's mark and color of it, and its name.
    fn look(self) -> (&'static str, Tone, &'static str) {
        match self {
            Self::Added => ("square-plus", Tone::Success, "作成"),
            Self::Modified => ("square-dot", Tone::Warning, "変更"),
            Self::Removed => ("square-minus", Tone::Danger, "削除"),
            Self::Renamed => ("square-arrow-right", Tone::Neutral, "名前の変更"),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Modified => "modified",
            Self::Removed => "removed",
            Self::Renamed => "renamed",
        }
    }
}

/// How the person looks at the files.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    /// Only those of this kind of change.
    only: Option<FileStatus>,
    /// The paths of the folders that are folded.
    folded: BTreeSet<String>,
}

impl Shown {
    fn takes(&self, file: &File) -> bool {
        self.only.is_none_or(|only| file.status == only)
    }

    /// What the person did: whether it is of the files. `files`: those there are.
    pub fn does(&mut self, action: &str, folder: Option<&str>, open: bool, files: &[File]) -> bool {
        match action {
            FOLD => {
                let path = folder.and_then(|key| key.strip_prefix("folder:"));
                match path {
                    Some(path) if open => drop(self.folded.remove(path)),
                    Some(path) => drop(self.folded.insert(path.into())),
                    None => {}
                }
            }
            FOLD_ALL => self.folded = self.tree(files).paths(),
            UNFOLD_ALL => self.folded.clear(),
            _ => {
                let Some(name) = action.strip_prefix(ONLY) else {
                    return false;
                };
                let kind = KINDS.into_iter().find(|k| k.name() == name);
                self.only = kind.filter(|_| self.only != kind);
            }
        }
        true
    }

    fn tree<'a>(&self, files: &'a [File]) -> Folder<'a> {
        Folder::of(files.iter().filter(|f| self.takes(f)))
    }
}

// ---- the folders ----

/// A folder that holds only one folder is one with it ("src/web/item"), as on GitHub, so that deep paths do not push the
/// files far to the right.
struct Folder<'a> {
    /// As shown: one folder, or a chain of them joined with "/". The top of the repository has none.
    name: String,
    /// From the top of the repository.
    path: String,
    folders: Vec<Folder<'a>>,
    files: Vec<&'a File>,
    /// Of the files in it and in its folders.
    count: u64,
    additions: u64,
    deletions: u64,
}

#[derive(Default)]
struct Held<'a> {
    folders: BTreeMap<&'a str, Held<'a>>,
    files: Vec<&'a File>,
}

/// The folder of a path ("" for the top), and its last part.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

impl<'a> Folder<'a> {
    /// The top of the repository, its folders before its files, each sorted by name.
    fn of(files: impl Iterator<Item = &'a File>) -> Self {
        let mut top = Held::default();
        for file in files {
            let (folder, _) = split(&file.path);
            let names = folder.split('/').filter(|n| !n.is_empty());
            let held = names.fold(&mut top, |held, name| held.folders.entry(name).or_default());
            held.files.push(file);
        }
        Self::settled(String::new(), String::new(), top)
    }

    fn settled(mut name: String, mut path: String, mut held: Held<'a>) -> Self {
        while !name.is_empty() && held.files.is_empty() && held.folders.len() == 1 {
            let (only, below) = held.folders.pop_first().expect("it holds one");
            (name, path) = (format!("{name}/{only}"), format!("{path}/{only}"));
            held = below;
        }
        let below = held.folders.into_iter().map(|(name, held)| {
            let path = if path.is_empty() {
                name.to_owned()
            } else {
                format!("{path}/{name}")
            };
            Self::settled(name.into(), path, held)
        });
        let mut folders: Vec<Self> = below.collect();
        folders.sort_by(|a, b| a.name.cmp(&b.name));
        let mut files = held.files;
        files.sort_by_key(|f| split(&f.path).1);
        let add = |of_file: fn(&File) -> u64, of_folder: fn(&Self) -> u64| {
            files.iter().map(|f| of_file(f)).sum::<u64>() + folders.iter().map(of_folder).sum::<u64>()
        };
        Self {
            count: add(|_| 1, |d| d.count),
            additions: add(|f| f.additions, |d| d.additions),
            deletions: add(|f| f.deletions, |d| d.deletions),
            name,
            path,
            folders,
            files,
        }
    }

    /// Every folder below it.
    fn paths(&self) -> BTreeSet<String> {
        let below = self.folders.iter().flat_map(|d| {
            let mut paths = d.paths();
            paths.insert(d.path.clone());
            paths
        });
        below.collect()
    }

    /// Every file in it and below.
    fn all(&self) -> Vec<&'a File> {
        let below = self.folders.iter().flat_map(Self::all);
        below.chain(self.files.iter().copied()).collect()
    }
}

// ---- the tab ----

pub fn files<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, shown: &Shown) -> NodeRef<'t> {
    let read = &s.page.files;
    let mut parts = Vec::new();
    if let Some(error) = &read.error {
        let again = t
            .button("読み直す", s.to(super::RELOAD))
            .when(read.reading, NodeRef::busy);
        let words = format!("変更したファイルを読めませんでした：{error}");
        parts.push(t.callout(Tone::Danger, words, [again]));
    }
    match read.value.as_deref() {
        None if read.error.is_none() => parts.push(t.progress("読み込み中")),
        None => {}
        // What could not be read again may have some by now.
        Some(files) if files.is_empty() && read.error.is_some() => {}
        Some(files) if files.is_empty() => parts.push(t.text("変更したファイルはありません。").muted()),
        Some(files) => {
            let tree = shown.tree(files);
            parts.push(head(t, s, item, files, &tree, shown));
            parts.push(kinds(t, s, files, shown));
            parts.push(match tree.count {
                0 => t.text("この種類の変更はありません。").muted(),
                _ => t.rows(rows(t, s, item, &tree, shown, 0)),
            });
            let more = item
                .changed_files
                .unwrap_or_default()
                .saturating_sub(files.len() as u64);
            if more > 0 {
                let words = format!("ほかに {} ファイルあります。GitHub で見られます。", grouped(more));
                parts.push(t.text(words).small());
            }
        }
    }
    t.column(parts)
}

/// How many files and lines there are, the button that folds, and the way to the diff.
fn head<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, files: &[File], tree: &Folder<'_>, shown: &Shown) -> NodeRef<'t> {
    let count = item.changed_files.unwrap_or(files.len() as u64);
    let count = t.text(format!("{} ファイル", grouped(count))).small();
    let changes = item.additions.zip(item.deletions).map(|(a, d)| lines(t, a, d));
    let paths = tree.paths();
    let fold = (!paths.is_empty()).then(|| match paths.is_subset(&shown.folded) {
        true => t
            .button("すべて開く", s.to(UNFOLD_ALL))
            .icon("chevrons-up-down")
            .ghost(),
        false => t.button("すべて畳む", s.to(FOLD_ALL)).icon("chevrons-down-up").ghost(),
    });
    let there = t.button("GitHub で差分を見る", Target::url(format!("{}/files", item.url)));
    let there = there.icon("external-link").ghost();
    let left = line(t, [count].into_iter().chain(changes));
    t.row([left, line(t, fold.into_iter().chain([there]))]).spread()
}

/// The kinds of change there are, to choose which show.
fn kinds<'t>(t: &'t Tree, s: &Scope<'_>, files: &[File], shown: &Shown) -> NodeRef<'t> {
    let all = t.button(format!("すべて {}", files.len()), s.to(format!("{ONLY}all")));
    let kinds = KINDS.into_iter().filter_map(|kind| {
        let count = files.iter().filter(|f| f.status == kind).count();
        let (icon, _, label) = kind.look();
        let button = t.button(format!("{label} {count}"), s.to(format!("{ONLY}{}", kind.name())));
        (count > 0).then(|| button.icon(icon).pressed(shown.only == Some(kind)))
    });
    let kinds: Vec<_> = kinds.collect();
    t.row([all.pressed(shown.only.is_none())].into_iter().chain(kinds))
}

fn rows<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, of: &Folder<'_>, shown: &Shown, depth: usize) -> Vec<NodeRef<'t>> {
    if depth >= NESTED_MAX {
        return of.all().into_iter().map(|f| file(t, item, f)).collect();
    }
    let folders = of.folders.iter().map(|d| {
        let below = t.rows(rows(t, s, item, d, shown, depth + 1));
        t.disclosure(&d.name, [below])
            .icon("folder")
            .trailing([
                t.text(format!("{} ファイル", d.count)).small(),
                lines(t, d.additions, d.deletions),
            ])
            .when(!shown.folded.contains(&d.path), NodeRef::open)
            .on_toggle(s.to(FOLD))
            .key(format!("folder:{}", d.path))
    });
    let folders: Vec<_> = folders.collect();
    folders
        .into_iter()
        .chain(of.files.iter().map(|f| file(t, item, f)))
        .collect()
}

fn file<'t>(t: &'t Tree, item: &Item, file: &File) -> NodeRef<'t> {
    let (icon, tone, label) = file.status.look();
    let (folder, name) = split(&file.path);
    let before = file.previous_path.as_deref();
    let from = before.map(|before| match split(before) {
        (was, name) if was == folder => format!(" ← {name}"),
        _ => format!(" ← {before}"),
    });
    let moved = before.map(|before| format!("{before} → ")).unwrap_or_default();
    t.item(format!("{name}{}", from.unwrap_or_default()))
        .icon(Icon::new(icon).tone(tone).label(label))
        .press(Target::url(format!("{}/files#{}", item.url, file.anchor)))
        .tooltip(format!("{label}：{moved}{}（GitHub で差分を見る）", file.path))
        .trailing([lines(t, file.additions, file.deletions)])
        .key(format!("file:{}", file.path))
}

/// The lines that were added and taken away.
fn lines<'t>(t: &'t Tree, additions: u64, deletions: u64) -> NodeRef<'t> {
    let some = |sign: char, count: u64, tone| t.text(format!("{sign}{}", grouped(count))).small().tone(tone);
    line(
        t,
        [some('+', additions, Tone::Success), some('−', deletions, Tone::Danger)],
    )
}
