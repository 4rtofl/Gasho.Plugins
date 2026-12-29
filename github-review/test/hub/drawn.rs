// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What a tree shows, by what the person reads and presses in it.

use gasho_plugin::tree::{MenuEntry, Node, Part, Press, Submit, Tone, WitTree, children};

/// A node of a tree, with what it holds.
#[derive(Clone, Copy)]
pub struct Shown<'t> {
    tree: &'t WitTree,
    index: usize,
}

/// The whole of a tree.
pub fn all(tree: &WitTree) -> Shown<'_> {
    Shown {
        tree,
        index: tree.nodes.len() - 1,
    }
}

impl<'t> Shown<'t> {
    pub fn node(self) -> &'t Node {
        &self.tree.nodes[self.index]
    }

    pub fn part(self) -> &'t Part {
        &self.node().part
    }

    /// This node and all it holds, in the order they are drawn: of the whole tree, what its head holds first.
    pub fn nodes(self) -> Vec<Shown<'t>> {
        let is_root = self.index + 1 == self.tree.nodes.len();
        let head = self.tree.header.iter().filter(|_| is_root).flat_map(|h| &h.actions);
        let head = head.flat_map(|i| {
            Shown {
                index: *i as usize,
                ..self
            }
            .nodes()
        });
        let mut out: Vec<Shown<'t>> = head.chain([self]).collect();
        for child in children(self.part()) {
            let child = Shown {
                index: child as usize,
                ..self
            };
            out.extend(child.nodes());
        }
        out
    }

    /// The texts it shows, in order: what is only shown when something is pointed at is in `hints`.
    pub fn texts(self) -> Vec<&'t str> {
        self.nodes().into_iter().flat_map(|n| texts(n.part())).collect()
    }

    /// Shows this text, by itself.
    pub fn says(self, text: &str) -> bool {
        self.texts().contains(&text)
    }

    /// Shows a text with this in it.
    pub fn mentions(self, text: &str) -> bool {
        self.texts().iter().any(|t| t.contains(text))
    }

    pub fn hints(self) -> Vec<&'t str> {
        self.nodes().into_iter().filter_map(|n| hint(n.part())).collect()
    }

    pub fn tone_of(self, text: &str) -> Option<Tone> {
        self.nodes().into_iter().find_map(|n| match n.part() {
            Part::Text(t) if t.text == text => Some(t.tone),
            Part::Badge(b) if b.label == text => Some(b.tone),
            _ => None,
        })
    }

    /// The rows of its lists, by the title.
    pub fn rows(self) -> Vec<(&'t str, Shown<'t>)> {
        let row = |n: Shown<'t>| match n.part() {
            Part::Row(r) => Some((r.title.as_str(), n)),
            _ => None,
        };
        self.nodes().into_iter().filter_map(row).collect()
    }

    /// The section with this title.
    pub fn section(self, title: &str) -> Shown<'t> {
        let is = |n: &Shown| matches!(n.part(), Part::Section(s) if s.title == title);
        self.nodes().into_iter().find(is).expect("a section of this title")
    }

    /// Whether the button with this label can be pressed: none when there is no such button.
    pub fn button(self, label: &str) -> Option<bool> {
        self.nodes().into_iter().find_map(|n| match n.part() {
            Part::Button(b) if b.label == label => Some(!b.disabled && !b.busy),
            Part::Form(f) => submit(&f.submits, label).map(|s| !s.disabled && !f.busy && !f.disabled),
            _ => None,
        })
    }

    /// What the buttons and the items of the menus with this label do, of those that can be pressed.
    pub fn presses(self, label: &str) -> Vec<&'t Press> {
        let item = |e: &'t MenuEntry| match e {
            MenuEntry::Item(i) if i.label == label && !i.disabled => Some(&i.press),
            _ => None,
        };
        let of = |n: Shown<'t>| match n.part() {
            Part::Button(b) if b.label == label && !b.disabled && !b.busy => vec![&b.press],
            Part::Menu(m) if !m.disabled => m.entries.iter().filter_map(item).collect(),
            _ => Vec::new(),
        };
        self.nodes().into_iter().flat_map(of).collect()
    }

    /// The menu with this label: whether it opens, and its lines; an item that cannot be pressed is in brackets.
    pub fn menu(self, label: &str) -> Option<(bool, Vec<String>)> {
        let line = |e: &MenuEntry| match e {
            MenuEntry::Item(i) if i.disabled => format!("[{}]", i.label),
            MenuEntry::Item(i) => i.label.clone(),
            MenuEntry::Heading(text) => text.clone(),
            MenuEntry::Text(t) => t.text.clone(),
            MenuEntry::Divider => "--".into(),
        };
        self.nodes().into_iter().find_map(|n| match n.part() {
            Part::Menu(m) if m.label == label => Some((!m.disabled, m.entries.iter().map(line).collect())),
            _ => None,
        })
    }

    /// The titles of the dialogs, in order: the last one shows.
    pub fn dialogs(self) -> Vec<&'t str> {
        let title = |n: Shown<'t>| match n.part() {
            Part::Dialog(d) => Some(d.title.as_str()),
            _ => None,
        };
        self.nodes().into_iter().filter_map(title).collect()
    }

    /// The checkboxes: the label, the hint, whether it is checked, and whether it can be changed.
    pub fn boxes(self) -> Vec<(&'t str, &'t str, bool, bool)> {
        let of = |n: Shown<'t>| match n.part() {
            Part::Checkbox(c) => Some((
                c.label.as_str(),
                c.hint.as_deref().unwrap_or(""),
                c.checked,
                !c.disabled,
            )),
            _ => None,
        };
        self.nodes().into_iter().filter_map(of).collect()
    }

    /// The text of the field with this name.
    pub fn field(self, name: &str) -> Option<&'t str> {
        self.nodes().into_iter().find_map(|n| match n.part() {
            Part::Field(f) if f.name == name => Some(f.value.as_str()),
            _ => None,
        })
    }

    pub fn dialog(self, title: &str) -> Option<Shown<'t>> {
        let is = |n: &Shown| matches!(n.part(), Part::Dialog(d) if d.title == title);
        self.nodes().into_iter().find(is)
    }
}

fn submit<'t>(submits: &'t [Submit], label: &str) -> Option<&'t Submit> {
    submits.iter().find(|s| s.label == label)
}

/// What pressing a row opens.
pub fn press_of<'t>(row: Shown<'t>) -> Option<&'t Press> {
    match row.part() {
        Part::Row(r) => r.press.as_ref(),
        _ => None,
    }
}

fn texts(part: &Part) -> Vec<&str> {
    match part {
        Part::Text(t) => vec![&t.text],
        Part::Badge(b) => vec![&b.label],
        Part::Row(r) => vec![&r.title],
        Part::Section(s) => vec![&s.title],
        Part::Dialog(d) => vec![&d.title],
        Part::Disclosure(d) => vec![&d.summary],
        Part::Button(b) => vec![&b.label],
        Part::Checkbox(c) => vec![&c.label],
        Part::Code(c) => vec![&c.text],
        Part::Menu(m) => vec![&m.label],
        Part::Progress(p) => p.label.as_deref().into_iter().collect(),
        Part::Empty(e) => [Some(e.title.as_str()), e.body.as_deref()]
            .into_iter()
            .flatten()
            .collect(),
        Part::Callout(c) => [c.title.as_deref(), c.body.as_deref()].into_iter().flatten().collect(),
        Part::Form(f) => f.submits.iter().map(|s| s.label.as_str()).collect(),
        _ => Vec::new(),
    }
}

/// The tooltip of a badge or a button, or what an icon says.
fn hint(part: &Part) -> Option<&str> {
    match part {
        Part::Badge(b) => b.tooltip.as_deref(),
        Part::Button(b) => b.tooltip.as_deref(),
        Part::Menu(m) => m.tooltip.as_deref(),
        Part::Icon(i) => i.label.as_deref(),
        Part::Row(r) => r.icon.as_ref()?.label.as_deref(),
        _ => None,
    }
}
