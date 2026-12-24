// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The cards of this working server (the method `cards`): one for each worktree of a watched repository, with its
//! branch's pull request and the sessions in it, and one for each open pull request of mine without a worktree. The board
//! plugin chosen for the repository decides each card's column, the marks on it and the instructions on its menu, and the
//! headings above the board; without one, every card goes in the first column. A card put in "Blocked" by hand goes there
//! instead, with what its board plugin gave.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gasho_plugin::daemon::sessions::{self, Session};
use gasho_plugin::js::trim;
use gasho_plugin::text::{js_head, js_len};
use serde_json::{Value, json};

use crate::card::{
    Action, Blocked, Card, CardPr, CardSession, Cards, Column, Heading, Mark, Reason, RepoHeadings, StateCard,
};
use crate::daemon::board::{BlockedRecord, ClosedPr, Material, OpenPr, ReviewPr, Worktree};
use crate::daemon::code::hash_of;
use crate::daemon::folder::Loaded;
use crate::daemon::lock::Lock;
use crate::daemon::{dates, folder, hold, place, reader};

/// The longest text shown on a card, on its menu or in a heading.
const LINE_MAX: usize = 2_000;
/// The longest detail, error and instruction: a session takes no message longer than this.
const TEXT_MAX: usize = 20_000;
/// How much of an instruction shows when it is pointed at.
const START: usize = 200;

// ---- the cards of a repository ----

/// The issue in a branch's name: a number between separators (/ - _ #), so that versions such as release/2.1 are not
/// taken for one.
fn issue_of(branch: &str) -> Option<u64> {
    let separates = |c: &char, of: &[char]| of.contains(c);
    let mut before: Option<char> = None;
    let mut rest = branch;
    while let Some(c) = rest.chars().next() {
        if !c.is_ascii_digit() {
            before = Some(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let (number, after) = rest.split_at(end);
        let starts = before.as_ref().is_none_or(|c| separates(c, &['/', '_', '#', '-']));
        let ends = after
            .chars()
            .next()
            .as_ref()
            .is_none_or(|c| separates(c, &['/', '_', '-']));
        if starts && ends {
            return number.parse().ok();
        }
        before = Some('0');
        rest = after;
    }
    None
}

fn basename(path: &str) -> &str {
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    if name.is_empty() { path } else { name }
}

type ByPath<'a> = HashMap<&'a str, Vec<&'a Session>>;

/// Each session in the deepest of `paths` that holds its folder; sessions outside all of them are left out.
fn assign<'a>(sessions: &'a [Session], mut paths: Vec<&'a str>) -> ByPath<'a> {
    paths.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let mut out = ByPath::new();
    for s in sessions.iter().filter(|s| s.status != "unknown") {
        let holds = |p: &&&str| {
            let rest = s.cwd.strip_prefix(p.trim_end_matches('/'));
            s.cwd == **p || rest.is_some_and(|r| r.starts_with('/'))
        };
        if let Some(path) = paths.iter().find(holds) {
            out.entry(path).or_default().push(s);
        }
    }
    out
}

/// A pull request as a card shows it.
struct ShownPr {
    pr: CardPr,
    title: String,
    updated_at: Option<String>,
}

impl From<&OpenPr> for ShownPr {
    fn from(p: &OpenPr) -> Self {
        Self {
            pr: CardPr {
                number: p.number,
                url: p.url.clone(),
                state: "open".into(),
                draft: p.is_draft,
            },
            title: p.title.clone(),
            updated_at: p.updated_at.clone(),
        }
    }
}

impl From<&ClosedPr> for ShownPr {
    fn from(p: &ClosedPr) -> Self {
        Self {
            pr: CardPr {
                number: p.number,
                url: p.url.clone(),
                state: if p.state == "MERGED" { "merged" } else { "closed" }.into(),
                draft: false,
            },
            title: p.title.clone(),
            updated_at: None,
        }
    }
}

impl From<&ReviewPr> for ShownPr {
    fn from(p: &ReviewPr) -> Self {
        Self {
            pr: CardPr {
                number: u64::from(p.number),
                url: p.url.clone(),
                state: p.state.into(),
                draft: p.is_draft,
            },
            title: p.title.clone(),
            updated_at: p.updated_at.clone(),
        }
    }
}

/// The pull request the worktree `t` of `m` shows on its card, and whether it is a review worktree, which has the one it
/// is for. Another gets that of its branch only from this repository (a fork's branch of the same name is another one),
/// and a closed one only while it is on that pull request's last commit (a new worktree on the branch of a pull request
/// merged before is new work).
fn pr_of(m: &Material, t: &Worktree) -> (Option<ShownPr>, bool) {
    // Of several with the same name, the last.
    if let Some(review) = m.reviews.iter().rfind(|r| r.path == t.path) {
        return (Some(review.into()), true);
    }
    let Some(branch) = &t.branch else {
        return (None, false);
    };
    let mut open = m.prs.iter().filter(|p| !p.is_cross_repository);
    if let Some(pr) = open.rfind(|p| p.head_ref_name == *branch) {
        return (Some(pr.into()), false);
    }
    let closed = m.closed.iter().rfind(|p| p.head_ref_name == *branch);
    let closed = closed.filter(|p| p.head_ref_oid.is_some() && p.head_ref_oid == t.head);
    (closed.map(Into::into), false)
}

/// The cards of one repository as its board plugin's `state` gets them: its worktrees, its primary checkout while it has
/// an open pull request or a session there works or awaits an answer (work on main is not missed), and my open pull
/// requests without a worktree.
fn state_cards(m: &Material, by_path: &ByPath) -> Vec<StateCard> {
    let mut cards = Vec::new();
    let mut taken = Vec::new();
    let trees = m.worktrees.iter().map(|t| (t, false)).chain([(&m.primary, true)]);
    for (t, primary) in trees {
        let sessions = by_path.get(t.path.as_str()).map(Vec::as_slice).unwrap_or_default();
        let (shown, review) = pr_of(m, t);
        let open = !review && shown.as_ref().is_some_and(|s| s.pr.state == "open");
        let at_work = || sessions.iter().any(|s| matches!(s.status.as_str(), "busy" | "waiting"));
        if primary && !open && !at_work() {
            continue;
        }
        taken.extend(shown.as_ref().map(|s| s.pr.number));
        let session = |s: &&Session| CardSession {
            session_id: s.id.clone(),
            status: s.status.clone(),
            managed: s.managed,
        };
        let own = || t.branch.clone().unwrap_or_else(|| basename(&t.path).into());
        let title = shown.as_ref().map(|s| s.title.clone()).filter(|t| !t.is_empty());
        cards.push(StateCard {
            id: format!("{}:{}", m.repo, t.path),
            repo: m.repo.clone(),
            label: basename(&t.path).into(),
            path: Some(t.path.clone()),
            branch: t.branch.clone(),
            detached: t.detached,
            rebasing: t.rebasing,
            primary,
            title: title.unwrap_or_else(own),
            issue: t.branch.as_deref().and_then(issue_of),
            updated_at: shown
                .as_ref()
                .and_then(|s| s.updated_at.clone())
                .filter(|t| !t.is_empty()),
            pr: shown.map(|s| s.pr),
            review,
            sessions: sessions.iter().map(session).collect(),
        });
    }
    for pr in m.prs.iter().filter(|p| !taken.contains(&p.number)) {
        let shown = ShownPr::from(pr);
        let title = Some(shown.title).filter(|t| !t.is_empty());
        cards.push(StateCard {
            // It shows once per clone of its repository, so the clone is part of its id.
            id: format!("{}:{}#pr-{}", m.repo, m.primary.path, pr.number),
            repo: m.repo.clone(),
            label: format!("PR #{}", pr.number),
            path: None,
            branch: Some(pr.head_ref_name.clone()).filter(|b| !b.is_empty()),
            detached: false,
            rebasing: false,
            primary: false,
            title: title.unwrap_or_else(|| pr.head_ref_name.clone()),
            issue: issue_of(&pr.head_ref_name),
            pr: Some(shown.pr),
            review: false,
            updated_at: shown.updated_at.filter(|t| !t.is_empty()),
            sessions: Vec::new(),
        });
    }
    cards
}

// ---- where the board plugins put them ----

/// Where a card goes. The texts of its instructions stay here.
#[derive(Clone, Debug, PartialEq)]
struct Placed {
    column: Column,
    reason: Option<Reason>,
    marks: Vec<Mark>,
    /// (label, text).
    actions: Vec<(String, String)>,
}

/// A text that can be shown: anything else is left out.
fn text(v: &Value, max: usize) -> Option<String> {
    let text = v.as_str()?;
    (!trim(text).is_empty() && js_len(text) <= max).then(|| text.into())
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// What place.rs gave for a card; none when it names no column a board plugin can put cards in.
fn placed_of(v: &Value) -> Option<Placed> {
    let mark = |m: &Value| {
        Some(Mark {
            text: text(&m["text"], LINE_MAX)?,
            detail: text(&m["detail"], TEXT_MAX),
            active: m["active"] == true,
        })
    };
    let action = |a: &Value| Some((text(&a["label"], LINE_MAX)?, text(&a["text"], TEXT_MAX)?));
    // Its words alone, or with the error when it failed.
    let said = if v["reason"].is_string() {
        &v["reason"]
    } else {
        &v["reason"]["text"]
    };
    Some(Placed {
        column: Column::of_plugin(v["column"].as_str()?)?,
        reason: text(said, LINE_MAX).map(|text_| Reason {
            text: text_,
            error: text(&v["reason"]["error"], TEXT_MAX),
        }),
        marks: list(&v["marks"]).iter().filter_map(mark).collect(),
        actions: list(&v["actions"]).iter().filter_map(action).collect(),
    })
}

fn unplaced(name: &str, error: &str) -> Placed {
    placed_of(&place::unplaced(&Value::Null, name, error)).expect("a place")
}

fn heading_of(v: &Value) -> Option<Heading> {
    Some(Heading {
        label: text(&v["label"], LINE_MAX)?,
        text: text(&v["text"], LINE_MAX),
        at: v["at"].as_f64(),
        active: v["active"] == true,
        detail: text(&v["detail"], TEXT_MAX),
    })
}

/// What a board plugin was asked for the cards of a repository.
#[derive(Clone, PartialEq)]
struct Question {
    plugin: String,
    /// Of its code; none when it cannot be used.
    hash: Option<String>,
    error: Option<String>,
    /// It is asked again after each reading: it may look at the clock.
    updated_at: Option<u64>,
    material: String,
    fetched: Option<Rc<Value>>,
    cards: Vec<StateCard>,
}

/// What it gave.
#[derive(Default)]
struct Answer {
    /// By the cards, in their order.
    placed: Vec<Placed>,
    headings: Option<(Vec<Heading>, Option<String>)>,
}

type Answered = HashMap<String, (Question, Rc<Answer>)>;

gasho_plugin::part_static! {
    /// What the board plugins were asked last, by the primary checkout, and what they gave.
    static ANSWERED: RefCell<Answered> = RefCell::default();
    /// They are asked by one at a time: the next finds what it would ask answered.
    static ASKING: Lock = Lock::default();
}

/// Where the board plugin `name` puts `cards`, with the marks and instructions, and its headings. `fetched`: what its
/// `fetch` gave, in place of what it gave last.
async fn answer(
    path: &str,
    name: &str,
    plugin: Option<&Loaded>,
    cards: Vec<StateCard>,
    fetched: Option<Option<Rc<Value>>>,
) -> Rc<Answer> {
    let usable = plugin.and_then(|p| p.as_ref().ok());
    let hash = usable.filter(|p| p.fetch).map(|p| p.code.hash.as_str());
    let Some(mut read) = reader::placing(path, name, hash) else {
        // It was taken off meanwhile.
        return Rc::default();
    };
    if let Some(before) = fetched {
        read.fetched = before;
    }
    let question = Question {
        plugin: name.into(),
        hash: usable.map(|p| p.code.hash.clone()),
        error: plugin.and_then(|p| p.as_ref().err().cloned()),
        updated_at: reader::updated_at(),
        material: read.material.clone(),
        fetched: read.fetched.clone(),
        cards,
    };
    let known = ANSWERED.with(|a| {
        let a = a.borrow();
        let (asked, gave) = a.get(path)?;
        (*asked == question).then(|| gave.clone())
    });
    if let Some(known) = known {
        return known;
    }
    let asked = json!({ "path": path, "cards": question.cards });
    let gave = place::one(&asked, name, plugin, read).await;
    let places: HashMap<&str, &Value> = list(&gave["cards"])
        .iter()
        .filter_map(|c| Some((c["id"].as_str()?, c)))
        .collect();
    let place = |c: &StateCard| {
        let place = places.get(c.id.as_str()).and_then(|v| placed_of(v));
        place.unwrap_or_else(|| unplaced(name, "working server の答えを使えませんでした。"))
    };
    let headings = match text(&gave["error"], TEXT_MAX) {
        Some(error) => Some((Vec::new(), Some(error))),
        None => gave["headings"]
            .as_array()
            .map(|all| (all.iter().filter_map(heading_of).collect(), None)),
    };
    let answer = Rc::new(Answer {
        placed: question.cards.iter().map(place).collect(),
        headings,
    });
    ANSWERED.with(|a| a.borrow_mut().insert(path.into(), (question, answer.clone())));
    answer
}

// ---- the board ----

/// The cards, and the texts of their instructions, by the cards' ids.
pub struct Board {
    pub cards: Cards,
    pub texts: HashMap<String, Vec<String>>,
}

/// The record that puts `card` in "Blocked": its worktree's, or its open pull request's.
fn blocked_of(card: &StateCard, primary: &str, records: &[BlockedRecord]) -> Option<Blocked> {
    let records = || records.iter().filter(|r| r.target.primary == primary);
    let by_path = card
        .path
        .as_ref()
        .and_then(|p| records().find(|r| r.target.path.as_ref() == Some(p)));
    let by_pr = || {
        let pr = card.pr.as_ref().filter(|p| p.state == "open")?;
        records().find(|r| r.target.pr == Some(pr.number))
    };
    let record = by_path.or_else(by_pr)?;
    Some(Blocked {
        path: record.target.path.clone(),
        pr: record.target.pr,
        note: record.note.clone(),
        at: record.at.as_f64()?,
    })
}

/// The folders of the board: the primary checkouts and the worktrees. Across the repositories at once: a session in a
/// repository inside another one goes to the inner one only.
fn paths(repos: &[(String, Rc<Material>)]) -> Vec<&str> {
    let trees = repos
        .iter()
        .flat_map(|(_, m)| std::iter::once(&m.primary).chain(&m.worktrees));
    trees.map(|t| t.path.as_str()).collect()
}

/// The sessions Gasho started in the worktree `path`, the one used last first; none when the board has no such worktree.
pub fn sessions_in(path: &str) -> Option<Vec<Session>> {
    let repos = reader::repos();
    let paths = paths(&repos);
    if !paths.contains(&path) {
        return None;
    }
    let all = sessions::all();
    let mut by_path = assign(&all, paths);
    let mut here = by_path.remove(path).unwrap_or_default();
    here.retain(|s| s.managed);
    here.sort_by_key(|s| std::cmp::Reverse(s.last_activity_at.or(s.started_at).unwrap_or(0)));
    Some(here.into_iter().cloned().collect())
}

/// The board as last read, with the sessions as they are now; starts the next reading when one is due. While Claude works
/// on the board plugins, they are those from before (hold.rs).
pub async fn board() -> Board {
    reader::start_due();
    dates::refresh().await;
    let _asking = ASKING.with(Lock::clone).lock().await;
    let held = hold::look();
    let (version, plugins, problems) = folder::now();
    let repos = reader::repos();
    ANSWERED.with(|a| {
        a.borrow_mut()
            .retain(|path, _| repos.iter().any(|(_, m)| m.primary.path == *path))
    });
    let by_repo: Vec<Vec<StateCard>> = {
        let all = sessions::all();
        let by_path = assign(&all, paths(&repos));
        repos.iter().map(|(_, m)| state_cards(m, &by_path)).collect()
    };
    let mut cards = Vec::new();
    let mut headings = Vec::new();
    let mut texts = HashMap::new();
    for ((chosen, m), states) in repos.iter().zip(by_repo) {
        let path = &m.primary.path;
        // One watched since the work began has the board plugins there are now.
        let before = held
            .as_ref()
            .and_then(|(_, held)| Some((&held.plugins, held.of(path)?)));
        let (plugins, name, fetched) = match before {
            Some((plugins, (name, fetched))) => (plugins, name.clone(), Some(fetched.clone())),
            None => (&plugins, reader::plugin_of(chosen), None),
        };
        let gave = match &name {
            Some(name) => Some(answer(path, name, plugins.get(name), states.clone(), fetched).await),
            None => None,
        };
        if let (Some(plugin), Some((shown, error))) = (name, gave.as_ref().and_then(|g| g.headings.clone())) {
            headings.push(RepoHeadings {
                repo: m.repo.clone(),
                path: path.clone(),
                plugin,
                headings: shown,
                error,
            });
        }
        let blocked = reader::blocked();
        for (n, state) in states.into_iter().enumerate() {
            let placed = gave.as_ref().and_then(|g| g.placed.get(n)).cloned().unwrap_or(Placed {
                column: Column::Mine,
                reason: None,
                marks: Vec::new(),
                actions: Vec::new(),
            });
            let blocked = blocked_of(&state, path, &blocked);
            let action = |(label, text): &(String, String)| Action {
                label: label.clone(),
                start: js_head(text, START),
                hash: hash_of(text),
            };
            let actions = placed.actions.iter().map(action).collect();
            if !placed.actions.is_empty() {
                let of = placed.actions.into_iter().map(|(_, text)| text).collect();
                texts.insert(state.id.clone(), of);
            }
            cards.push(Card {
                column: if blocked.is_some() {
                    Column::Blocked
                } else {
                    placed.column
                },
                repo_path: path.clone(),
                blocked,
                reason: placed.reason,
                marks: placed.marks,
                actions,
                state,
            });
        }
    }
    let mut now = reader::told();
    now.cards = cards;
    now.headings = headings;
    now.version = version;
    now.problems = problems;
    if let Some((plugin, held)) = held {
        held.tell(&mut now);
        now.working = Some(plugin);
    }
    Board { cards: now, texts }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_between_separators_in_a_branch_is_its_issue() {
        for (branch, issue) in [
            ("feat/12-x", Some(12)),
            ("12", Some(12)),
            ("fix_7_a", Some(7)),
            ("a#5", Some(5)),
            ("release/2.1", None),
            ("v2/x-31", Some(31)),
            ("feat/12x-4", Some(4)),
            ("main", None),
            ("修正/8-あ", Some(8)),
        ] {
            assert_eq!(issue_of(branch), issue, "{branch}");
        }
    }
}
