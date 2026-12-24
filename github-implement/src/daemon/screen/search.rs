// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The pickers of an item's screen: a "+" that opens a list to choose from. When the list has only the first of what
//! there is (a repository with many people), what is typed is also looked for on GitHub.

use gasho_plugin::PluginError;
use gasho_plugin::reads::Latest;
use gasho_plugin::tree::{NodeRef, PickerOption, Tree};

use super::look::Scope;
use super::reads;

/// Sent with what is typed: which list it is follows.
pub const SEARCH: &str = "search";
/// Sent as a list opens.
pub const OPEN: &str = "open";

/// A list whose choices are looked for on GitHub.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    Assignees,
    Reviewers,
    Labels,
    /// There are none until they are looked for.
    Branches,
}

impl Which {
    const ALL: [Self; 4] = [Self::Assignees, Self::Reviewers, Self::Labels, Self::Branches];

    fn name(self) -> &'static str {
        match self {
            Self::Assignees => "assignees",
            Self::Reviewers => "reviewers",
            Self::Labels => "labels",
            Self::Branches => "branches",
        }
    }

    pub fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.name() == name)
    }

    pub fn on_search(self) -> String {
        format!("{SEARCH}:{}", self.name())
    }

    pub fn on_open(self) -> String {
        format!("{OPEN}:{}", self.name())
    }
}

/// A list that is read once it was opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum List {
    Milestones,
    /// The repositories an issue can be moved to.
    Targets,
}

impl List {
    fn name(self) -> &'static str {
        match self {
            Self::Milestones => "milestones",
            Self::Targets => "targets",
        }
    }

    pub fn of(name: &str) -> Option<Self> {
        [Self::Milestones, Self::Targets].into_iter().find(|l| l.name() == name)
    }

    pub fn on_open(self) -> String {
        format!("{OPEN}:{}", self.name())
    }
}

/// One of a list: what it is picked by, which is its name too.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub name: String,
    pub color: Option<String>,
    pub checked: bool,
}

impl Choice {
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            color: None,
            checked: false,
        }
    }

    pub fn option(self) -> PickerOption {
        let option = PickerOption::new(&self.name, &self.name);
        let option = if self.checked { option.checked() } else { option };
        match self.color {
            Some(color) => option.color(format!("#{color}")),
            None => option,
        }
    }
}

/// What GitHub finds by a name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub choices: Vec<Choice>,
    /// There are more.
    pub more: bool,
}

/// What was typed last in the list that is open.
#[derive(Clone, Debug, PartialEq)]
pub struct Search {
    which: Which,
    query: String,
    /// None until GitHub answered. It is not asked for no name, but of branches.
    found: Option<Result<Found, String>>,
}

impl Search {
    pub fn new(which: Which, typed: &str) -> Self {
        let query = typed.trim().to_owned();
        let asks = !query.is_empty() || which == Which::Branches;
        Self {
            which,
            query,
            found: (!asks).then(|| {
                Ok(Found {
                    more: true,
                    ..Found::default()
                })
            }),
        }
    }

    /// Asks GitHub, unless there is nothing to ask.
    pub async fn read(&self, repo: &str) -> Option<Result<Found, String>> {
        if self.found.is_some() {
            return None;
        }
        let found = reads::find(repo, self.which, &self.query).await;
        Some(found.map_err(|e| match e {
            PluginError::User(why) => why,
            PluginError::Internal(_) => "処理に失敗しました".into(),
        }))
    }

    /// The answer to `asked` came: nothing when another name was typed since.
    pub fn answer(&mut self, asked: &Self, found: Result<Found, String>) {
        if (self.which, &self.query) == (asked.which, &asked.query) {
            self.found = Some(found);
        }
    }

    /// What GitHub found, once it answered.
    pub fn found(&self) -> Option<&Found> {
        self.found.as_ref()?.as_ref().ok()
    }
}

impl Scope<'_> {
    /// The search in this list, when it is the one that is open.
    pub fn search(&self, which: Which) -> Option<&Search> {
        self.looks.search.as_ref().filter(|s| s.which == which)
    }
}

/// A "+" with `choices`, narrowed by what is typed; `asks`: with what GitHub finds of it too.
pub fn picker<'t>(
    t: &'t Tree,
    s: &Scope<'_>,
    label: &str,
    on_pick: &str,
    choices: impl Iterator<Item = Choice>,
    asks: Option<Which>,
) -> NodeRef<'t> {
    picker_by(t, s, label, on_pick, choices, asks, |_| false)
}

/// The same, those that are not `later` first.
pub fn picker_by<'t>(
    t: &'t Tree,
    s: &Scope<'_>,
    label: &str,
    on_pick: &str,
    choices: impl Iterator<Item = Choice>,
    asks: Option<Which>,
    later: impl Fn(&Choice) -> bool,
) -> NodeRef<'t> {
    let Some(which) = asks else {
        return plus(t, s, label, on_pick, choices.map(Choice::option));
    };
    let search = s.search(which);
    let typed = search.map(|s| s.query.to_lowercase()).unwrap_or_default();
    let mut shown: Vec<Choice> = choices.filter(|c| c.name.to_lowercase().contains(&typed)).collect();
    for found in search.and_then(Search::found).into_iter().flat_map(|f| &f.choices) {
        if !shown.iter().any(|c| c.name == found.name) && is_choice(s, which, &found.name) {
            shown.push(found.clone());
        }
    }
    shown.sort_by_key(later);
    asking(
        s,
        plus(t, s, label, on_pick, shown.into_iter().map(Choice::option)),
        which,
        search,
    )
}

/// Whether what GitHub found can be picked: not one that is there already.
fn is_choice(s: &Scope<'_>, which: Which, name: &str) -> bool {
    let Some(item) = s.page.item.value.as_deref() else {
        return false;
    };
    match which {
        Which::Assignees => !item.assignees.iter().any(|a| a == name),
        Which::Reviewers => super::people::may_ask(item, name),
        Which::Labels => true,
        Which::Branches => ![&item.base, &item.head].into_iter().flatten().any(|b| b == name),
    }
}

/// `picker` tells what is typed, and shows how far GitHub's answer is.
pub fn asking<'t>(s: &Scope<'_>, picker: NodeRef<'t>, which: Which, search: Option<&Search>) -> NodeRef<'t> {
    let picker = picker.on_search(s.to(which.on_search())).on_open(s.to(which.on_open()));
    match search.map(|search| &search.found) {
        // Not opened yet: the first of them, and there are more.
        None => picker.more(),
        Some(None) => picker.busy(),
        Some(Some(Ok(found))) => picker.when(found.more, NodeRef::more),
        Some(Some(Err(why))) => picker.error(format!("GitHub で探せませんでした：{why}")),
    }
}

pub fn plus<'t>(
    t: &'t Tree,
    s: &Scope<'_>,
    label: &str,
    on_pick: &str,
    options: impl Iterator<Item = PickerOption>,
) -> NodeRef<'t> {
    t.picker("", s.to(on_pick), options)
        .icon("plus")
        .ghost()
        .tooltip(label)
        .placeholder("名前で探す")
        .when(s.waits(), NodeRef::disabled)
}

/// `picker` of what `read` has: it says that it is being read, or why it could not be.
pub fn of_read<'t, T>(picker: NodeRef<'t>, read: &Latest<T>) -> NodeRef<'t> {
    match &read.error {
        Some(why) => picker.error(why),
        None => picker.when(read.value.is_none(), NodeRef::busy),
    }
}
