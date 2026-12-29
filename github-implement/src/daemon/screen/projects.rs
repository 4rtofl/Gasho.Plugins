// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The projects an item is in, each with the values it has there. Those gh's login may change are changed here: a single
//! select from its options, a date, a number or a text in a box.

use gasho_plugin::tree::{ButtonStyle, FieldKind, NodeRef, PickerOption, Submit, SubmitOn, Tone, Tree};
use serde_json::{Value, json};

use super::change::{Change, Op};
use super::look::{Scope, grouped, line};
use super::model::{Field, FieldValue, InProject, Project, ValueKind};
use super::rows::{Row, could_not, none};
use super::search;

/// The id of the project is picked, or follows.
pub const ADD: &str = "add-project";
pub const TAKE_OUT: &str = "take-out-project";
/// The id of the item in the project, and of the field, follow.
pub const SET: &str = "set-field";
pub const CLEAR: &str = "clear-field";
/// Picked in place of an option: no value. (The ids of options are hexadecimal.)
const NO_VALUE: &str = "none";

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

pub fn projects<'t>(t: &'t Tree, s: &Scope<'_>) -> Row<'t> {
    let read = &s.page.projects;
    let mut row = Row::new("Project", Vec::new());
    match &read.value {
        Some(p) if p.no_scope => row.below.push(
            t.markdown("gh のログインに Projects の権限がありません。working server で `gh auth refresh -s project` を実行し、ブラウザーで許可すると、ここで見て変えられます。"),
        ),
        Some(p) => {
            row.below.extend(p.items.iter().map(|i| project(t, s, i)));
            let options = p.choices.iter().map(|p| PickerOption::new(&p.id, &p.title).hint(format!("#{}", p.number)));
            let add = search::plus(t, s, "Project に足す", ADD, options);
            let is_none = p.items.is_empty();
            let values = is_none.then(|| none(t)).into_iter().chain([add]);
            match is_none {
                true => row.values.extend(values),
                false => row.below.push(line(t, values)),
            }
        }
        None if read.error.is_none() => row.values.push(t.spinner()),
        None => {}
    }
    let error = read.error.as_ref();
    let words = error.map(|e| format!("Project を読めませんでした：{e}"));
    row.below.extend(words.map(|words| could_not(t, Tone::Danger, words)));
    row
}

fn project<'t>(t: &'t Tree, s: &Scope<'_>, i: &InProject) -> NodeRef<'t> {
    let p = &i.project;
    let number = t.text(format!("#{}", p.number)).small();
    let title = line(t, [t.icon("table-2"), t.link(&p.title, &p.url), number]);
    let take_out = p.can_update.then(|| {
        let button = t.button("", s.to(format!("{TAKE_OUT}:{}", p.id))).icon("x").ghost();
        s.runs(button.tooltip("この Project から外す"), &format!("project-{}", p.id))
    });
    let head = match take_out {
        Some(button) => t.row([title, button]).spread(),
        None => title,
    };
    let field = |f: &Field| {
        let shown = if p.can_update && f.kind != ValueKind::Iteration {
            changes(t, s, i, f)
        } else {
            value(t, f)
        };
        line(t, [t.text(&f.name).small(), shown])
    };
    t.card([head].into_iter().chain(i.fields.iter().map(field))).key(&i.id)
}

/// The id of a field of a project's item, as the actions say it, and of the change of its value.
fn id_of(i: &InProject, f: &Field) -> String {
    format!("{}:{}", i.id, f.id)
}

/// A value that opens what changes it.
fn changes<'t>(t: &'t Tree, s: &Scope<'_>, i: &InProject, f: &Field) -> NodeRef<'t> {
    let of = id_of(i, f);
    let label = words(f).unwrap_or_else(|| "—".into());
    let tooltip = format!("「{}」を変える", f.name);
    let set = format!("{SET}:{of}");
    if f.kind == ValueKind::SingleSelect {
        let now = match &f.value {
            Some(FieldValue::SingleSelectOptionId(id)) => Some(id.as_str()),
            _ => None,
        };
        let option = |o: &super::model::Choice| {
            let option = PickerOption::new(&o.id, &o.name).color(option_color(o.color.as_deref()));
            if now == Some(&o.id) { option.checked() } else { option }
        };
        let clear = now.map(|_| PickerOption::new(NO_VALUE, "空にする"));
        let options = f.options.iter().map(option).chain(clear);
        return t
            .picker(label, s.to(set), options)
            .ghost()
            .tooltip(tooltip)
            .when(s.waits(), NodeRef::disabled);
    }
    let (kind, now) = match (&f.kind, &f.value) {
        (ValueKind::Date, Some(FieldValue::Date(date))) => (FieldKind::Date, date.clone()),
        (ValueKind::Date, _) => (FieldKind::Date, String::new()),
        (ValueKind::Number, Some(FieldValue::Number(n))) => (FieldKind::Number, n.to_string()),
        (ValueKind::Number, _) => (FieldKind::Number, String::new()),
        (_, Some(FieldValue::Text(text))) => (FieldKind::Text, text.clone()),
        _ => (FieldKind::Text, String::new()),
    };
    let field = t.field("value", &f.name).kind(kind).value(now).autofocus();
    let field = field.when(kind == FieldKind::Text, |f| f.max_length(1024));
    let clear = Submit::new("空にする", s.to(format!("{CLEAR}:{of}"))).style(ButtonStyle::Secondary);
    let submits = [Submit::new("保存する", s.to(set))];
    let submits = submits.into_iter().chain(f.value.is_some().then_some(clear));
    let form = t.form([field.key(&of)], submits).submit_on(SubmitOn::Enter);
    let opens = |form| t.popover(label, [form]).ghost().tooltip(tooltip);
    s.sends_from(opens, form, &of)
}

/// The value of a field as GitHub shows it.
fn value<'t>(t: &'t Tree, f: &Field) -> NodeRef<'t> {
    let Some(words) = words(f) else {
        return t.text("—").small();
    };
    match &f.value {
        Some(FieldValue::SingleSelectOptionId(id)) => {
            let option = f.options.iter().find(|o| o.id == *id);
            t.badge(words)
                .color(option_color(option.and_then(|o| o.color.as_deref())))
        }
        _ => t.text(words),
    }
}

/// None: it has none.
fn words(f: &Field) -> Option<String> {
    let words = match f.value.as_ref()? {
        FieldValue::Text(text) => Some(text.clone()),
        FieldValue::Number(n) => Some(number(*n)),
        FieldValue::Date(date) => Some(date.replace('-', "/")),
        FieldValue::SingleSelectOptionId(id) => {
            let option = f.options.iter().find(|o| o.id == *id);
            f.value_name.clone().or_else(|| option.map(|o| o.name.clone()))
        }
        FieldValue::IterationId(_) => f.value_name.clone(),
    };
    words.filter(|w| !w.is_empty())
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

/// Puts the item in the project `id`.
pub fn add(s: &Scope<'_>, id: &str) -> Option<Change> {
    let read = s.page.projects.value.as_ref()?;
    let p: &Project = read.choices.iter().find(|p| p.id == id)?;
    let of = s.id();
    let op = |action: &str, summary: String| {
        let params = json!({ "action": action, "projectId": p.id, "contentId": read.content_id });
        Op::new("project", params, summary)
    };
    let on = op("add", format!("{of} を Project「{}」に足す", p.title));
    let off = op("remove", format!("{of} を Project「{}」から外す", p.title));
    let done = format!("Project「{}」に足しました", p.title);
    Some(Change::new(format!("project+{}", p.id), on, done).undo(off))
}

/// Takes the item out of the project `id`: put back, it has the values it had.
pub fn take_out(s: &Scope<'_>, id: &str) -> Option<Change> {
    let read = s.page.projects.value.as_ref()?;
    let i = read.items.iter().find(|i| i.project.id == id)?;
    let (of, p) = (s.id(), &i.project);
    let params = |action: &str| json!({ "action": action, "projectId": p.id, "contentId": read.content_id });
    let with_value = i.fields.iter().filter_map(|f| Some((f, f.value.as_ref()?)));
    let values = with_value.map(|(f, value)| json!({ "fieldId": f.id, "value": value }));
    let mut back = params("add");
    back["values"] = values.collect::<Vec<_>>().into();
    let off = Op::new(
        "project",
        params("remove"),
        format!("{of} を Project「{}」から外す", p.title),
    );
    let on = Op::new("project", back, format!("{of} を Project「{}」に戻す", p.title));
    let done = format!("Project「{}」から外しました", p.title);
    Some(Change::new(format!("project-{}", p.id), off, done).undo(on))
}

/// What a field is to have: None for no value.
pub enum To<'a> {
    Picked(&'a str),
    Typed(&'a str),
    Nothing,
}

/// `of`: as [`SET`] says it. Ok(None): it has that already.
pub fn set(s: &Scope<'_>, of: &str, to: To<'_>) -> Result<Option<Change>, String> {
    let read = s.page.projects.value.as_ref();
    let mut all = read
        .into_iter()
        .flat_map(|p| &p.items)
        .flat_map(|i| i.fields.iter().map(move |f| (i, f)));
    let Some((i, f)) = all.find(|(i, f)| id_of(i, f) == of) else {
        return Ok(None);
    };
    let to = match to {
        To::Picked(NO_VALUE) | To::Nothing => None,
        To::Picked(id) => {
            let name = f.options.iter().find(|o| o.id == id).map(|o| o.name.clone());
            Some((FieldValue::SingleSelectOptionId(id.into()), name.unwrap_or_default()))
        }
        To::Typed(text) => Some(typed(f.kind, text)?),
    };
    if to.as_ref().map(|(value, _)| value) == f.value.as_ref() {
        return Ok(None);
    }
    let op = |value: Option<&FieldValue>, summary: String| {
        let mut params = json!({ "projectId": i.project.id, "itemId": i.id, "fieldId": f.id });
        params["action"] = if value.is_some() { "set" } else { "clear" }.into();
        if let Some(value) = value {
            params["value"] = serde_json::to_value(value).unwrap_or(Value::Null);
        }
        Op::new("project", params, summary)
    };
    let field = format!("{} の Project「{}」の「{}」", s.id(), i.project.title, f.name);
    let (does, did) = match &to {
        Some((_, words)) => (format!("「{words}」にする"), format!("「{words}」にしました")),
        None => ("空にする".into(), "空にしました".into()),
    };
    let change = op(to.as_ref().map(|(value, _)| value), format!("{field}を{does}"));
    let back = op(f.value.as_ref(), format!("{field}を戻す"));
    Ok(Some(
        Change::new(of, change, format!("「{}」を{did}", f.name)).undo(back),
    ))
}

/// The value of what was typed, and how it is said.
fn typed(kind: ValueKind, text: &str) -> Result<(FieldValue, String), String> {
    match kind {
        ValueKind::Date => {
            let parts: Vec<&str> = text.split('-').collect();
            let is_date = parts.len() == 3
                && parts
                    .iter()
                    .zip([4, 2, 2])
                    .all(|(p, len)| p.len() == len && p.bytes().all(|b| b.is_ascii_digit()));
            let date = is_date.then(|| (FieldValue::Date(text.into()), text.replace('-', "/")));
            date.ok_or_else(|| "日付を入れてください。".into())
        }
        ValueKind::Number => {
            let number = text.trim().parse().ok().filter(|n: &f64| n.is_finite());
            let number = number.map(|n| (FieldValue::Number(n), text.trim().to_owned()));
            number.ok_or_else(|| "数を入れてください。".into())
        }
        _ if text.trim().is_empty() => Err("文を入れてください。".into()),
        _ => Ok((FieldValue::Text(text.into()), text.into())),
    }
}
