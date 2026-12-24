// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What an item has besides its text, each under its name: the people, the labels, the milestone, the projects, and the
//! issues and pull requests it belongs with. On a screen wide enough, those GitHub has in its sidebar go to the right
//! column, and the others stay between the title and the tabs; on a phone, all of them are there.

use gasho_plugin::gh::{State, parts};
use gasho_plugin::reads::Latest;
use gasho_plugin::tree::{Direction, Gap, NodeRef, Tone, Tree};

use super::look::{Scope, grouped, line, look, short, utc_date};
use super::model::{Field, FieldValue, InProject, IssueRef, Item, Linked, Pull, Reviewer, ReviewerState, Stack};
use super::place::is_same_repo;
use crate::gh::Kind;

/// A row: its name with its values beside it, and what is under them.
struct Row<'t> {
    name: &'static str,
    values: Vec<NodeRef<'t>>,
    below: Vec<NodeRef<'t>>,
}

impl<'t> Row<'t> {
    fn new(name: &'static str, values: Vec<NodeRef<'t>>) -> Self {
        Self {
            name,
            values,
            below: Vec::new(),
        }
    }

    /// Under the title.
    fn draw(self, t: &'t Tree) -> NodeRef<'t> {
        let first = line(t, [t.text(self.name).small()].into_iter().chain(self.values));
        if self.below.is_empty() {
            return first;
        }
        t.column([first].into_iter().chain(self.below))
    }

    /// In the right column.
    fn section(self, t: &'t Tree) -> NodeRef<'t> {
        let values = (!self.values.is_empty()).then(|| line(t, self.values));
        t.section(self.name, values.into_iter().chain(self.below))
    }
}

/// The rows of the left column of a wide screen.
pub fn beside_title<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Vec<NodeRef<'t>> {
    let rows = [stack(t, s, item), branches(t, s, item)].into_iter().flatten();
    rows.chain(family(t, s, item)).map(|row| row.draw(t)).collect()
}

/// The right column of a wide screen.
pub fn side<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> NodeRef<'t> {
    let rows = [
        reviewers(t, s, item),
        Some(assignees(t, s, item)),
        Some(labels(t, item)),
        Some(projects(t, s)),
        Some(milestone(t, item)),
        Some(links(t, s, item)),
    ];
    let sections = rows.into_iter().flatten().map(|row| row.section(t));
    t.stack(Direction::Column, Gap::Large, sections)
}

/// All of them, on a phone.
pub fn all<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Vec<NodeRef<'t>> {
    let rows = [
        Some(assignees(t, s, item)),
        Some(labels(t, item)),
        stack(t, s, item),
        Some(milestone(t, item)),
        Some(projects(t, s)),
        branches(t, s, item),
        Some(links(t, s, item)),
    ];
    let rows = rows.into_iter().flatten().chain(family(t, s, item));
    rows.chain(reviewers(t, s, item)).map(|row| row.draw(t)).collect()
}

fn none<'t>(t: &'t Tree) -> NodeRef<'t> {
    t.text("なし").small()
}

/// The values, or that there are none.
fn or_none<'t>(t: &'t Tree, values: Vec<NodeRef<'t>>) -> Vec<NodeRef<'t>> {
    if values.is_empty() { vec![none(t)] } else { values }
}

fn could_not<'t>(t: &'t Tree, tone: Tone, words: String) -> NodeRef<'t> {
    t.text(words).small().tone(tone)
}

/// What a read of a row's own gave, or that it goes on or failed.
fn of_read<'t, T>(t: &'t Tree, read: &Latest<T>, draw: impl FnOnce(&T) -> Vec<NodeRef<'t>>) -> Vec<NodeRef<'t>> {
    let mut parts = match &read.value {
        Some(data) => draw(data),
        None if read.error.is_none() => vec![t.spinner()],
        None => Vec::new(),
    };
    let error = read.error.as_ref();
    parts.extend(error.map(|e| could_not(t, Tone::Danger, format!("読めませんでした：{e}"))));
    parts
}

fn assignees<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Row<'t> {
    let badge = |a: &String| t.badge(a).when_some(s.avatar(Some(a)), NodeRef::image);
    Row::new("担当", or_none(t, item.assignees.iter().map(badge).collect()))
}

fn labels<'t>(t: &'t Tree, item: &Item) -> Row<'t> {
    Row::new("ラベル", or_none(t, parts::labels(t, &item.labels)))
}

fn milestone<'t>(t: &'t Tree, item: &Item) -> Row<'t> {
    let values = item.milestone.iter().flat_map(|m| {
        // GitHub keeps a due date as a moment of that day in UTC.
        let due = m.due_on.as_deref().and_then(utc_date).map(|d| format!("{d} まで"));
        let words = due.as_ref().map(|d| t.text(d).small());
        let badge = t.badge(&m.title).when_some(due, NodeRef::tooltip);
        [badge].into_iter().chain(words)
    });
    Row::new("マイルストーン", or_none(t, values.collect()))
}

fn reviewers<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Option<Row<'t>> {
    if item.kind != Kind::Pulls || (item.state != State::Open && item.reviewers.is_empty()) {
        return None;
    }
    let badge = |r: &Reviewer| {
        let (words, tone, icon) = match r.state {
            ReviewerState::Requested => ("待ち", Tone::Neutral, "clock"),
            ReviewerState::Approved => ("承認", Tone::Success, "circle-check"),
            ReviewerState::ChangesRequested => ("修正を依頼", Tone::Warning, "circle-alert"),
            ReviewerState::Commented => ("コメント", Tone::Neutral, "message-square-text"),
            ReviewerState::Dismissed => ("取り消し", Tone::Neutral, "circle-slash"),
        };
        t.badge(format!("{} {words}", r.name))
            .tone(tone)
            .icon(icon)
            .when_some(s.avatar(Some(&r.name)), NodeRef::image)
    };
    Some(Row::new(
        "レビュアー",
        or_none(t, item.reviewers.iter().map(badge).collect()),
    ))
}

/// GitHub's colors of a single select's options, by its names of them.
fn option_color(name: Option<&str>) -> &'static str {
    match name {
        Some("BLUE") => "#218bff",
        Some("GREEN") => "#2da44e",
        Some("YELLOW") => "#d4a72c",
        Some("ORANGE") => "#e16f24",
        Some("RED") => "#fa4549",
        Some("PINK") => "#e85aad",
        Some("PURPLE") => "#a475f9",
        _ => "#8c959f",
    }
}

fn projects<'t>(t: &'t Tree, s: &Scope<'_>) -> Row<'t> {
    let read = &s.page.projects;
    let mut row = Row::new("Project", Vec::new());
    match &read.value {
        Some(p) if p.no_scope => row.below.push(
            t.markdown("gh のログインに Projects の権限がありません。working server で `gh auth refresh -s project` を実行し、ブラウザーで許可すると、ここで見て変えられます。"),
        ),
        Some(p) if p.items.is_empty() => row.values.push(none(t)),
        Some(p) => row.below.extend(p.items.iter().map(|i| project(t, i))),
        None if read.error.is_none() => row.values.push(t.spinner()),
        None => {}
    }
    let error = read.error.as_ref();
    let words = error.map(|e| format!("Project を読めませんでした：{e}"));
    row.below.extend(words.map(|words| could_not(t, Tone::Danger, words)));
    row
}

fn project<'t>(t: &'t Tree, i: &InProject) -> NodeRef<'t> {
    let p = &i.project;
    let number = t.text(format!("#{}", p.number)).small();
    let title = line(t, [t.icon("table-2"), t.link(&p.title, &p.url), number]);
    let field = |f: &Field| line(t, [t.text(&f.name).small(), value(t, f)]);
    let fields = i.fields.iter().map(field);
    t.card([title].into_iter().chain(fields)).key(&i.id)
}

/// The value of a field as GitHub shows it.
fn value<'t>(t: &'t Tree, f: &Field) -> NodeRef<'t> {
    let words = match &f.value {
        None => None,
        Some(FieldValue::Text(text)) => Some(text.clone()),
        Some(FieldValue::Number(n)) => Some(number(*n)),
        Some(FieldValue::Date(date)) => Some(date.replace('-', "/")),
        Some(FieldValue::SingleSelectOptionId(id)) => {
            let option = f.options.iter().find(|o| o.id == *id);
            let name = f.value_name.clone().or_else(|| option.map(|o| o.name.clone()));
            let color = option_color(option.and_then(|o| o.color.as_deref()));
            let name = name.filter(|name| !name.is_empty());
            return name.map_or_else(|| t.text("—").small(), |name| t.badge(name).color(color));
        }
        Some(FieldValue::IterationId(_)) => f.value_name.clone(),
    };
    match words {
        Some(words) => t.text(words),
        None => t.text("—").small(),
    }
}

/// As `toLocaleString()` writes it: 1,234.5, with three digits after the point at most.
fn number(n: f64) -> String {
    let rounded = (n.abs() * 1000.0).round() / 1000.0;
    let whole = grouped(rounded.trunc() as u64);
    let sign = if n < 0.0 && rounded > 0.0 { "-" } else { "" };
    let text = format!("{rounded:.3}");
    let after = text
        .split_once('.')
        .map_or("", |(_, after)| after.trim_end_matches('0'));
    if after.is_empty() {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{after}")
    }
}

/// What a pull request closes once it is merged, or the pull requests that close an issue.
fn links<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Row<'t> {
    let (name, kind) = match item.kind {
        Kind::Issues => ("閉じる Pull request", Kind::Pulls),
        Kind::Pulls => ("閉じる Issue", Kind::Issues),
    };
    let badge = |i: &Linked| {
        let l = look(kind, i.state, i.draft, i.state_reason);
        let of = format!("{}#{}", i.repo.as_deref().unwrap_or_default(), i.number);
        let repo = i.repo.as_deref().unwrap_or(s.repo());
        let target = s.place.home.target(repo, Some(kind), i.number);
        let tooltip = if i.keyword {
            format!("本文かコミットの「Closes {of}」で紐づいています。外すには、そこから消してください。")
        } else {
            i.title.clone()
        };
        let note = if i.keyword { " 本文" } else { "" };
        t.badge(format!("{of} {}{note}", short(&i.title)))
            .tone(l.tone)
            .icon(l.icon)
            .tooltip(tooltip)
            .press(target)
    };
    let values = of_read(t, &s.page.links, |links| {
        let of = match item.kind {
            Kind::Issues => &links.closed_by,
            Kind::Pulls => &links.closes,
        };
        or_none(t, of.iter().map(badge).collect())
    });
    Row::new(name, values)
}

/// The pull requests from the default branch to this one, and those on it. None when it is alone.
fn stack<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Option<Row<'t>> {
    let stack = s.page.stack.value.as_ref().filter(|_| item.kind == Kind::Pulls)?;
    if stack.parents.is_empty() && stack.children.is_empty() {
        return None;
    }
    let badge = |number: u32, title: &str, state: State, draft: bool| {
        let l = look(Kind::Pulls, state, draft, None);
        let words = match state {
            State::Merged => "マージ済み",
            State::Closed => "閉じた",
            State::Open if draft => "Draft",
            State::Open => "Open",
        };
        t.badge(format!("#{number} {}", short(title)))
            .tone(l.tone)
            .icon(l.icon)
            .tooltip(format!("#{number} {title}（{words}）"))
    };
    let pull = |p: &Pull| {
        let target = s.place.home.target(s.repo(), Some(Kind::Pulls), p.number);
        badge(p.number, &p.title, p.state, p.draft).press(target)
    };
    let next = || t.icon("chevron-right");
    let root = &stack.root;
    let mut parts = vec![if root.gone {
        let words = format!("{}（消されたブランチ）", root.name);
        t.badge(words).icon("git-branch")
    } else {
        t.badge(&root.name).icon("git-branch")
    }];
    for p in &stack.parents {
        parts.extend([next(), pull(p)]);
    }
    let this = badge(item.number, &item.title, item.state, item.draft);
    parts.extend([next(), t.card([this]).selected()]);
    if !stack.children.is_empty() {
        parts.push(next());
        parts.extend(stack.children.iter().map(pull));
    }
    Some(Row::new("親と子", parts))
}

/// A pull request's branches: head → base, its size, what its reviews come to, and how far its base went on.
fn branches<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Option<Row<'t>> {
    let base = item.base.as_ref().filter(|_| item.kind == Kind::Pulls)?;
    let stack = s.page.stack.value.as_deref();
    let gone = stack.is_some_and(|s| s.base.gone);
    let names = match &item.head {
        Some(head) => format!("{head} → {base}"),
        None => base.clone(),
    };
    let mut values = vec![t.text(names).mono()];
    if let (Some(added), Some(deleted)) = (item.additions, item.deletions) {
        values.push(t.text(format!("+{}", grouped(added))).small().tone(Tone::Success));
        values.push(t.text(format!("−{}", grouped(deleted))).small().tone(Tone::Danger));
    }
    values.extend(item.review.map(|r| parts::decision(r).badge(t)));
    let is_open = item.state == State::Open;
    let behind = stack.map_or(0, |s| s.base.behind_by);
    if is_open && !gone && behind > 0 {
        let words = format!("base より {} commit 遅れています", grouped(behind.into()));
        values.push(t.text(words).small().tone(Tone::Warning));
    }
    if let Some(e) = &s.page.stack.error {
        let words = format!("（親と子・base との差を読めませんでした：{e}）");
        values.push(could_not(t, Tone::Danger, words));
    }
    values.extend(stack.and_then(|s| moved(t, s, base, is_open)));
    Some(Row::new("ブランチ", values))
}

/// Where the base belongs now, when its branch is gone or the parent was merged.
fn moved<'t>(t: &'t Tree, stack: &Stack, base: &str, is_open: bool) -> Option<NodeRef<'t>> {
    let merged = stack.parents.last().filter(|p| p.state == State::Merged);
    let merged = merged.map(|p| format!("親の #{} はマージされています。", p.number));
    let into = stack.merged_into.as_ref().filter(|_| is_open);
    let no_actions = [] as [NodeRef<'t>; 0];
    if stack.base.gone {
        let mut words = format!("base のブランチ {base} はもうありません。");
        words.extend(merged);
        if is_open && into.is_none() {
            words += "上の「base を変える」から選び直してください。";
        }
        return Some(t.callout(Tone::Warning, words, no_actions));
    }
    let words = format!("{}マージ先の {} を base にできます。", merged?, into?);
    Some(t.callout(Tone::Neutral, words, no_actions))
}

/// An issue's parent and sub-issues.
fn family<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Vec<Row<'t>> {
    if item.kind != Kind::Issues {
        return Vec::new();
    }
    let read = &s.page.family;
    let Some(family) = &read.value else {
        return match &read.error {
            Some(e) => {
                let words = could_not(t, Tone::Warning, format!("読めませんでした：{e}"));
                vec![Row::new("親と sub-issue", vec![words])]
            }
            None => ["親", "sub-issue"].map(|name| Row::new(name, vec![t.spinner()])).into(),
        };
    };
    let issue = |i: &IssueRef| {
        let l = look(Kind::Issues, i.state, false, i.state_reason);
        let own = is_same_repo(&i.repo, s.repo());
        let of = if own { "" } else { &i.repo };
        t.item(format!("{of}#{} {}", i.number, i.title))
            .icon(l.icon())
            .tooltip(format!("{}#{}：{}", i.repo, i.number, i.title))
            .press(s.place.home.target(&i.repo, Some(Kind::Issues), i.number))
            .key(format!("{}#{}", i.repo, i.number))
    };
    let parent = family.parent.iter().map(|p| t.rows([issue(p)])).collect();
    let children = &family.children;
    let mut row = Row::new("sub-issue", vec![none(t)]);
    if !children.is_empty() {
        let closed = children.iter().filter(|c| c.state == State::Closed).count();
        let words = format!("{} 件中 {closed} 件を閉じた", children.len());
        let done = t.progress(words).value(closed as f64 / children.len() as f64);
        row.values = vec![done.tone(Tone::Merged)];
        row.below = vec![t.rows(children.iter().map(issue))];
    }
    vec![Row::new("親", or_none(t, parent)), row]
}
