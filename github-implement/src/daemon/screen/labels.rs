// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The labels: a × takes one off, and a list puts several on and takes them off in one change, once it closes. A name no
//! label has makes a new one, with the color chosen for it.

use std::collections::BTreeMap;

use gasho_plugin::gh::Label;
use gasho_plugin::random_uuid;
use gasho_plugin::tree::{ButtonStyle, NodeRef, PickerOption, Submit, SubmitOn, Tree};
use serde_json::json;

use super::change::{Change, Op};
use super::look::Scope;
use super::model::Item;
use super::rows::{Row, none};
use super::search::{self, Choice, Which};

/// The names checked follow, once the list closes.
pub const PICK: &str = "labels";
pub const TAKE_OFF: &str = "take-off-label";
/// What was typed is the name of a new one.
pub const NEW: &str = "new-label";
/// What is typed in its form, by the name of the field.
pub const NEW_TYPED: &str = "new-label-typed";
pub const NEW_COLOR: &str = "new-label-color";
pub const MAKE: &str = "make-label";
pub const NOT_NEW: &str = "no-new-label";

/// The colors GitHub offers for a new label.
const COLORS: [&str; 16] = [
    "b60205", "d93f0b", "fbca04", "0e8a16", "006b75", "1d76db", "0052cc", "5319e7", "e99695", "f9d0c4", "fef2c0",
    "c2e0c6", "bfdadc", "c5def5", "bfd4f2", "d4c5f9",
];

pub fn labels<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item) -> Row<'t> {
    // Two of the same name are none of GitHub's.
    let badge = |l: &Label| {
        t.badge(&l.name)
            .when_some(l.color.as_ref(), |b, c| b.color(format!("#{c}")))
            .on_remove(s.to(format!("{TAKE_OFF}:{}", l.name)))
    };
    let mut values: Vec<NodeRef<'t>> = item.labels.iter().map(badge).collect();
    if values.is_empty() {
        values.push(none(t));
    }
    let read = &s.page.repo;
    let meta = read.value.as_deref();
    let choice = |l: &Label, checked: bool| Choice {
        name: l.name.clone(),
        color: l.color.clone(),
        checked,
    };
    // Those it has first.
    let has = |l: &&Label| item.labels.iter().any(|own| own.name == l.name);
    let others = meta.into_iter().flat_map(|m| &m.labels).filter(|l| !has(l));
    let choices = item.labels.iter().map(|l| choice(l, true));
    let choices = choices.chain(others.map(|l| choice(l, false)));
    let more = meta.is_some_and(|m| m.labels_more);
    let picker = search::picker(
        t,
        s,
        "ラベルを付け外しする",
        PICK,
        choices,
        more.then_some(Which::Labels),
    );
    // Of a list that has not all of them, only once GitHub has none of the name either.
    let found = s.search(Which::Labels).and_then(|search| search.found());
    let knows_all = !more || found.is_some_and(|f| !f.more);
    let picker = picker
        .multiple()
        .on_open(s.to(Which::Labels.on_open()))
        .placeholder("名前で探す・新しく作る")
        .when(meta.is_some() && knows_all, |p| p.on_create(s.to(NEW)));
    values.push(search::of_read(picker, read));
    values.extend(s.looks.new_label.as_ref().map(|new| new.dialog(t, s)));
    Row::new("ラベル", values)
}

fn names(list: &[String]) -> String {
    list.iter().map(|n| format!("「{n}」")).collect()
}

/// The names of the labels an item has.
pub fn names_of(item: &Item) -> Vec<String> {
    item.labels.iter().map(|l| l.name.clone()).collect()
}

/// Puts on and takes off what the person did in the list that closes with the labels `checked`: told from those the item
/// had as it opened, so that one that came to the item meanwhile stays. None: there is nothing to change.
pub fn pick(s: &Scope<'_>, item: &Item, checked: &[String]) -> Option<Change> {
    let own = names_of(item);
    let had = s.looks.labels_had.as_ref().unwrap_or(&own);
    let is_new = |n: &&String| !had.contains(n) && !own.contains(n);
    let add: Vec<String> = checked.iter().filter(is_new).cloned().collect();
    let is_off = |n: &&String| !checked.contains(n) && own.contains(n);
    let remove: Vec<String> = had.iter().filter(is_off).cloned().collect();
    if add.is_empty() && remove.is_empty() {
        return None;
    }
    let both = |on: &[String], on_words: &str, off: &[String], off_words: &str| {
        let words = [(on, on_words), (off, off_words)];
        let words = words.iter().filter(|(list, _)| !list.is_empty());
        words
            .map(|(list, end)| format!("{}{end}", names(list)))
            .collect::<Vec<_>>()
            .join("、")
    };
    let id = s.id();
    let op = Op::new(
        "edit",
        json!({ "addLabels": add, "removeLabels": remove }),
        format!("{id} のラベルを変える（{}）", both(&add, "を付ける", &remove, "を外す")),
    );
    let undo = Op::new(
        "edit",
        json!({ "addLabels": remove, "removeLabels": add }),
        format!("{id} のラベルを戻す（{}）", both(&remove, "を付け直す", &add, "を外す")),
    );
    let done = format!("ラベル{}ました", both(&add, "を付け", &remove, "を外し"));
    Some(Change::new("labels", op, done).undo(undo))
}

pub fn take_off(s: &Scope<'_>, name: &str) -> Change {
    let id = s.id();
    let op = Op::new(
        "edit",
        json!({ "removeLabels": [name] }),
        format!("{id} のラベル「{name}」を外す"),
    );
    let undo = Op::new(
        "edit",
        json!({ "addLabels": [name] }),
        format!("{id} にラベル「{name}」を付け直す"),
    );
    Change::new(format!("label-{name}"), op, format!("ラベル「{name}」を外しました")).undo(undo)
}

/// A label that is being made.
#[derive(Clone, Debug, PartialEq)]
pub struct NewLabel {
    /// What its fields started with.
    name: String,
    color: String,
    /// What they have now.
    typed_name: String,
    typed_color: String,
}

/// What its form was sent with.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub name: String,
    color: String,
    description: String,
}

impl NewLabel {
    pub fn new(name: &str) -> Self {
        let any = random_uuid().bytes().map(usize::from).sum::<usize>();
        let (name, color) = (name.trim().to_owned(), COLORS[any % COLORS.len()].to_owned());
        Self {
            typed_name: name.clone(),
            typed_color: color.clone(),
            name,
            color,
        }
    }

    pub fn typed(&mut self, field: &str, text: &str) {
        match field {
            "name" => self.typed_name = text.into(),
            _ => self.typed_color = hex(text),
        }
    }

    pub fn color(&mut self, color: &str) {
        self.color = color.into();
        self.typed_color = color.into();
    }

    fn dialog<'t>(&self, t: &'t Tree, s: &Scope<'_>) -> NodeRef<'t> {
        let typed = |field: &str| format!("{NEW_TYPED}:{field}");
        let (of_name, of_color) = (name_problem(s, &self.typed_name), color_problem(&self.typed_color));
        let name = t
            .field("name", "ラベルの名前")
            .value(self.name.as_str())
            .placeholder("名前")
            .max_length(50)
            .autofocus()
            .on_change(s.to(typed("name")))
            // Not before a name was typed.
            .when_some(of_name.filter(|_| !self.typed_name.trim().is_empty()), NodeRef::error);
        let description = t
            .field("description", "ラベルの説明")
            .placeholder("説明（なくてよい）")
            .max_length(100);
        let color = t
            .field("color", "色（16 進数 6 桁）")
            .value(self.color.as_str())
            .max_length(7)
            .on_change(s.to(typed("color")))
            .when_some(of_color, NodeRef::error);
        let choices = COLORS.map(|c| PickerOption::new(c, format!("#{c}")).color(format!("#{c}")));
        let choose = t.picker("ラベルの色", s.to(NEW_COLOR), choices);
        let shown = match self.typed_name.trim() {
            "" => "ラベル",
            name => name,
        };
        let is_color = color_problem(&self.typed_color).is_none();
        let looks = t
            .badge(shown)
            .when(is_color, |b| b.color(format!("#{}", self.typed_color)));
        let submits = [
            Submit::new("作って付ける", s.to(MAKE)),
            Submit::new("戻る", s.to(NOT_NEW)).style(ButtonStyle::Ghost),
        ];
        let form = t
            .form([name, description, t.row([choose, looks]), color], submits)
            .submit_on(SubmitOn::Enter);
        t.dialog("新しいラベル", [form.when(s.waits(), NodeRef::busy).key("new-label")])
            .on_close(s.to(NOT_NEW))
    }
}

fn hex(text: &str) -> String {
    text.trim().trim_start_matches('#').to_owned()
}

fn name_problem(s: &Scope<'_>, name: &str) -> Option<String> {
    let name = name.trim();
    let meta = s.page.repo.value.as_deref();
    let known = meta.into_iter().flat_map(|m| &m.labels).map(|l| &l.name);
    let found = s.search(Which::Labels).and_then(|search| search.found());
    let mut all = known.chain(found.into_iter().flat_map(|f| &f.choices).map(|c| &c.name));
    if name.is_empty() {
        Some("名前を入れてください。".into())
    } else if name.contains([',', '\n', '\r']) {
        Some("名前に「,」は使えません。".into())
    } else if all.any(|l| l.to_lowercase() == name.to_lowercase()) {
        Some(format!("「{name}」はもうあります。"))
    } else {
        None
    }
}

fn color_problem(color: &str) -> Option<String> {
    let is_hex = color.len() == 6 && color.bytes().all(|b| b.is_ascii_hexdigit());
    (!is_hex).then(|| "色は 16 進数 6 桁で入れてください（例: 1d76db）。".into())
}

impl Made {
    /// Of what the form was sent with; why it cannot be made otherwise.
    pub fn of(s: &Scope<'_>, fields: &BTreeMap<&str, &str>) -> Result<Self, String> {
        let given = |name: &str| fields.get(name).copied().unwrap_or_default().trim().to_owned();
        let made = Self {
            name: given("name"),
            color: hex(&given("color")),
            description: given("description"),
        };
        match name_problem(s, &made.name).or_else(|| color_problem(&made.color)) {
            Some(why) => Err(why),
            None => Ok(made),
        }
    }

    /// Makes it.
    pub fn op(&self, s: &Scope<'_>) -> Op {
        let mut params = json!({ "name": self.name, "color": self.color });
        if !self.description.is_empty() {
            params["description"] = self.description.as_str().into();
        }
        let summary = format!("{} にラベル「{}」を作る", s.repo(), self.name);
        Op::new("create-label", params, summary)
    }

    /// Puts it on.
    pub fn put_on(&self, s: &Scope<'_>) -> Change {
        let (id, name) = (s.id(), &self.name);
        let op = Op::new(
            "edit",
            json!({ "addLabels": [name], "removeLabels": [] }),
            format!("{id} のラベルを変える（「{name}」を付ける）"),
        );
        let undo = Op::new(
            "edit",
            json!({ "addLabels": [], "removeLabels": [name] }),
            format!("{id} のラベルを戻す（「{name}」を外す）"),
        );
        Change::new("labels", op, format!("ラベル「{name}」を作って付けました")).undo(undo)
    }
}
