// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Projects: those linked to the repository and its owner's others, and one of them as a board whose columns are the
//! options of a single select field or the iterations of an iteration field (the one its board view uses, else Status).
//! The views' filters are not applied: every item not archived shows.

use std::collections::BTreeSet;

use gasho_plugin::reads::Reads;
use gasho_plugin::tree::{BoardColumn, EventValue, Icon, NodeRef, SelectOption, Target, Tone, Tree, UiEvent};
use gasho_plugin::view::{Screen, ViewContext};

use super::{Ask, Params, Place, Shown, Shows, empty, missing, small, typed, updated};
use crate::data::{Board, BoardField, BoardItem, ProjectRef, Projects};

gasho_plugin::part_static! {
    static PROJECTS: Reads<Ask, Projects> = Reads::new(|ask: Ask, fresh| async move {
        typed(crate::projects(&ask.repo, &ask.params(fresh)).await)
    })
    .shows_time();
    /// A board may be of 500 items.
    static BOARD: Reads<Ask, Board> = Reads::new(|ask: Ask, fresh| async move {
        typed(crate::project(&ask.repo, &ask.params(fresh)).await)
    })
    .shows_time()
    .keep(8);
}

impl Shows for Projects {
    const ONE: bool = false;

    fn reads() -> Reads<Ask, Self> {
        PROJECTS.with(Reads::clone)
    }

    fn params(_context: &ViewContext, _place: &Place) -> Option<Params> {
        Some(Vec::new())
    }

    fn draw<'t>(t: &'t Tree, shown: &Shown<'_, Self>) -> NodeRef<'t> {
        let on_github = shown.place.repo.as_ref().ok();
        shown.head(t, "Projects", on_github.map(|r| format!("{}/projects", r.url())), None);
        let mut under = shown.status(t, "");
        match shown.read.value.as_deref() {
            Some(Projects {
                missing: Some(lacks), ..
            }) => under.push(missing(t, lacks, "Projects")),
            Some(read) => {
                let list = |projects: &[ProjectRef], truncated: bool, none: &str| {
                    let row = |p: &ProjectRef| project(t, shown, p);
                    let mut list = if projects.is_empty() {
                        vec![empty(t, none)]
                    } else {
                        vec![t.rows(projects.iter().map(row))]
                    };
                    if truncated {
                        let first = "開いているものと閉じたものを、それぞれ新しく更新したものから 50 件まで表示しています。\
                                     すべては GitHub で見られます。";
                        list.push(small(t, first));
                    }
                    list
                };
                let none = "このリポジトリにつながった Project はありません。";
                let linked = list(&read.linked, read.linked_truncated, none);
                under.push(t.section("このリポジトリの Project", linked));
                let others = list(&read.owner, read.owner_truncated, "ほかの Project はありません。");
                under.push(t.section(format!("{} のほかの Project", read.owner_login), others));
            }
            None => {}
        }
        under.extend(shown.read.loaded_at(t));
        shown.tabbed(t, t.column(under)).key("projects")
    }
}

fn project<'t>(t: &'t Tree, shown: &Shown<'_, Projects>, p: &ProjectRef) -> NodeRef<'t> {
    let number = p.number.to_string();
    let mut about = vec![small(t, format!("#{number}")), small(t, format!("{} 件", p.items))];
    if p.closed {
        about.push(small(t, "閉じている"));
    }
    about.extend(updated(t, p.updated_at.as_ref()));
    let tone = if p.closed { Tone::Neutral } else { Tone::Success };
    t.item(titled(&p.title))
        .wrap()
        .icon(Icon::new("square-kanban").tone(tone))
        .when_some(p.short_description.as_ref(), |r, about| r.subtitle(about))
        .meta(about)
        .press(shown.target("projects", &[("number", &number)]))
        .key(number)
}

fn titled(title: &str) -> &str {
    if title.is_empty() { "（無題）" } else { title }
}

fn number(context: &ViewContext) -> Option<String> {
    let given = context.param("number")?;
    ((1..=9).contains(&given.len()) && given.bytes().all(|b| b.is_ascii_digit())).then_some(given)
}

impl Shows for Board {
    const ONE: bool = true;

    fn reads() -> Reads<Ask, Self> {
        BOARD.with(Reads::clone)
    }

    fn params(context: &ViewContext, _place: &Place) -> Option<Params> {
        Some(vec![("number", number(context)?)])
    }

    fn draw<'t>(t: &'t Tree, shown: &Shown<'_, Self>) -> NodeRef<'t> {
        let read = shown.read.value.as_deref();
        let number = number(&shown.context);
        let title = match (read.filter(|b| !b.title.is_empty()), &number) {
            (Some(board), _) => board.title.clone(),
            (None, Some(number)) => format!("Project #{number}"),
            (None, None) => "Project".into(),
        };
        let url = read.map(|b| b.url.clone()).filter(|url| !url.is_empty());
        shown.head(t, &title, url, Some(shown.target("projects", &[])));
        let mut under = shown.status(t, "Project の番号が正しくありません。");
        match read {
            Some(Self {
                missing: Some(lacks), ..
            }) => under.push(missing(t, lacks, "Projects")),
            Some(board) => {
                under.extend(board.short_description.as_ref().map(|about| small(t, about)));
                let field = field(board, shown.context.param("field").as_deref());
                under.push(choices(t, board, field));
                if board.truncated {
                    let first = board.items.len();
                    let first =
                        format!("項目が多いので、先頭から {first} 件だけ並べています。すべては GitHub で見られます。");
                    under.push(small(t, first));
                }
                if board.items.is_empty() {
                    under.push(empty(t, "この Project には項目がありません。"));
                } else {
                    // The columns scroll by themselves, in the height that is left.
                    t.fill();
                    under.push(t.board(columns(t, board, field)).key("board"));
                }
            }
            None => {}
        }
        under.extend(shown.read.loaded_at(t));
        t.column(under).key(format!("project {}", number.unwrap_or_default()))
    }

    fn handle(event: &UiEvent, shown: &Shown<'_, Self>, screen: &Screen) {
        if let ("field", EventValue::Text(field)) = (event.action.as_str(), &event.value) {
            let number = number(&shown.context).unwrap_or_default();
            let params = shown.place.params(&[("number", &number), ("field", field)]);
            screen.replace_panel(&shown.context.id, &params);
        }
    }
}

/// What the columns are made of: the field asked for, the one of the project's board view, or the first.
fn field<'b>(board: &'b Board, asked: Option<&str>) -> Option<&'b BoardField> {
    let of = |id: Option<&str>| board.fields.iter().find(|f| Some(f.id.as_str()) == id);
    of(asked)
        .or_else(|| of(board.default_field.as_deref()))
        .or(board.fields.first())
}

/// The select of what the columns are made of, and how many items there are.
fn choices<'t>(t: &'t Tree, board: &Board, field: Option<&BoardField>) -> NodeRef<'t> {
    let mut choices = Vec::new();
    if let Some(field) = field {
        let options = board.fields.iter().map(|f| SelectOption::new(&f.id, &f.name));
        // The label of a select in a row is only read out.
        choices.push(small(t, "列"));
        choices.push(t.select("field", "列", &field.id, options).on_change("field"));
    }
    choices.push(small(t, format!("{} 件", board.items.len())));
    if board.closed {
        choices.push(small(t, "閉じている Project"));
    }
    t.row(choices)
}

/// The nearest of the tones to GitHub's color of an option.
fn tone(color: Option<&str>) -> Tone {
    match color {
        Some("BLUE") => Tone::Accent,
        Some("GREEN") => Tone::Success,
        Some("YELLOW" | "ORANGE") => Tone::Warning,
        Some("RED") => Tone::Danger,
        Some("PINK" | "PURPLE") => Tone::Merged,
        _ => Tone::Neutral,
    }
}

/// One per option or iteration of the field (iterations that ended only when they hold items, as GitHub's board shows
/// them), and one for the items without a value (when there are any).
fn columns(t: &Tree, board: &Board, field: Option<&BoardField>) -> Vec<BoardColumn> {
    let value = |i: &BoardItem| i.values.get(&field?.id).cloned();
    let mut columns = Vec::new();
    for option in field.iter().flat_map(|f| &f.options) {
        let items = board.items.iter().filter(|i| value(i).as_ref() == Some(&option.id));
        let cards: Vec<NodeRef> = items.map(|i| card(t, i)).collect();
        if option.completed && cards.is_empty() {
            continue;
        }
        let column = BoardColumn::new(&option.id, &option.name, cards);
        let column = column.icon(Icon::new("dot").tone(tone(option.color.as_deref())));
        columns.push(match &option.start_date {
            Some(from) => column.hint(format!("{}（{from} から）", option.name)),
            None => column,
        });
    }
    let known: BTreeSet<&String> = field.iter().flat_map(|f| &f.options).map(|o| &o.id).collect();
    let rest = board
        .items
        .iter()
        .filter(|i| !value(i).is_some_and(|v| known.contains(&v)));
    let rest: Vec<NodeRef> = rest.map(|i| card(t, i)).collect();
    if !rest.is_empty() {
        let name = field.map_or("すべて".into(), |f| format!("{} なし", f.name));
        columns.push(BoardColumn::new("none", name, rest).icon("circle-dashed"));
    }
    columns
}

fn item_icon(item: &BoardItem) -> Icon {
    let (name, tone, label) = match (item.kind.as_str(), item.state.as_deref()) {
        ("draft", _) => ("file-text", Tone::Neutral, "下書き"),
        ("issue", Some("closed")) => ("circle-check", Tone::Merged, "閉じた Issue"),
        ("issue", Some("not_planned")) => ("circle-slash", Tone::Neutral, "対応しない Issue"),
        ("issue", Some("duplicate")) => ("circle-slash", Tone::Neutral, "重複として閉じた Issue"),
        ("issue", _) => ("circle-dot", Tone::Success, "Issue"),
        ("pull", Some("merged")) => ("git-merge", Tone::Merged, "マージ済みの Pull request"),
        ("pull", Some("closed")) => ("git-pull-request-closed", Tone::Danger, "閉じた Pull request"),
        ("pull", Some("draft")) => ("git-pull-request-draft", Tone::Neutral, "下書きの Pull request"),
        ("pull", _) => ("git-pull-request", Tone::Success, "Pull request"),
        _ => ("lock", Tone::Neutral, "読めない項目"),
    };
    Icon::new(name).tone(tone).label(label)
}

fn card<'t>(t: &'t Tree, item: &BoardItem) -> NodeRef<'t> {
    let mut about = Vec::new();
    let repo = item.repo.as_deref().unwrap_or_default();
    about.extend(item.number.map(|n| small(t, format!("{repo}#{n}"))));
    if !item.assignees.is_empty() {
        about.push(small(t, item.assignees.join("、")));
    }
    t.item(titled(&item.title))
        .wrap()
        .icon(item_icon(item))
        .meta(about)
        .when_some(item.url.as_ref(), |r, url| r.press(Target::url(url)))
        .key(&item.id)
}
