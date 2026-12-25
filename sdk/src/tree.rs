// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A view's tree (WIT parts-2, revision 2), and a builder for it.
//!
//! WIT has no recursive types, so a tree is a flat list of nodes: the last one is the root, a part names the nodes it
//! holds by their index, only nodes before it, and a node is held at most once. [`Tree`] gives each node it is asked
//! for the next index, and a part takes only nodes made before it, so it cannot point forward. [`Tree::finish`] keeps
//! the nodes the root and the head hold, in the order they were made, with the root last.
//!
//! ```
//! use gasho_plugin::tree::{Target, Tree};
//!
//! let t = Tree::new();
//! let text = t.text("何度行っても、結果が変わらないこと。").selectable();
//! let retry = t.button("もう一度調べる", "retry").icon("refresh-cw");
//! let list = t.button("一覧", Target::page("list")).ghost();
//! let buttons = t.row([retry, list]);
//! let root = t.column([text, buttons]);
//! let tree = t.finish(root);
//! assert_eq!(tree.nodes.len(), 5);
//! ```
//!
//! What a part has to have is an argument, and the rest is given after it ([`NodeRef`]), as is what the parts of a part
//! have ([`MenuItem`], [`PickerOption`], [`Icon`], …). A method that is not for the part it is called on panics, so that
//! the plugin's tests tell. With a fake host ([`crate::testing::FakeHost`]), so does a tree of more than 10,000 nodes or
//! more than 64 deep, an icon that not every app draws, the menu of a card or a row that is no [`Tree::menu`] and no
//! [`Tree::popover`], and a key that is missing (of a field that keeps its draft, of a card of a board) or that two nodes
//! of the same part, or two fields that keep their drafts, have.

use std::cell::{Cell, RefCell};
use std::time::Duration;

pub use crate::bindings::parts::{
    Align, Badge, Board, BoardColumn, Button, ButtonStyle, Callout, Card, CardMove, Checkbox, CodeBlock, Column,
    Confirmation, Dialog, Direction, Disclosure, Dropped, Empty, EventValue, Field, FieldKind, FieldValue, Form, Gap,
    Group, Icon, Image, Link, Markdown, Menu, MenuEntry, MenuItem, MenuText, MessageInput, Node, Part, Picker,
    PickerOption, Place, Popover, Press, Progress, Row, ScrollArea, Section, Select, SelectOption, SessionPlace,
    SessionRef, Shortcut, Split, SplitNarrow, Stack, Submit, SubmitOn, Tab, Table, Tabs, Target, TaskChange, Terminal,
    Text, TextStyle, Time, TimeFormat, Tone, UiEvent, ViewHeader, WorktreePlace, WorktreeRef, WorktreeTab,
};
pub use icons::{AGENT_MARKS, ICON_ALIASES, ICONS};
pub use json::{event_to_json, tag, to_json};

#[path = "icons.rs"]
mod icons;
#[path = "tree_json.rs"]
mod json;

/// The tree a view's render gives (WIT parts-2.tree).
pub type WitTree = crate::bindings::parts::Tree;

/// The tree of a view that shows nothing now ([`Tree::nothing`]), and of a place the plugin adds nothing to.
pub fn nothing() -> WitTree {
    WitTree {
        nodes: Vec::new(),
        header: None,
        fill: false,
    }
}

/// A node of a [`Tree`] being built: its index, in the order it was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(u32);

/// The root of a view that shows nothing.
const NOTHING: NodeId = NodeId(u32::MAX);

impl NodeId {
    /// Its index in the tree being built.
    pub fn index(self) -> u32 {
        self.0
    }
}

/// A tree being built. Each part asked of it is a node with the next index; [`Tree::finish`] makes the WIT tree.
#[derive(Default)]
pub struct Tree {
    nodes: RefCell<Vec<Node>>,
    header: RefCell<Option<ViewHeader>>,
    fill: Cell<bool>,
}

/// A node just made, to give more of its part ([`NodeRef::key`], [`NodeRef::selectable`], …) or to put in another.
#[derive(Clone, Copy)]
pub struct NodeRef<'t> {
    tree: &'t Tree,
    id: NodeId,
}

impl<'t> From<NodeRef<'t>> for NodeId {
    fn from(n: NodeRef<'t>) -> Self {
        n.id
    }
}

fn ids<I: Into<NodeId>>(children: impl IntoIterator<Item = I>) -> Vec<u32> {
    children.into_iter().map(|c| c.into().0).collect()
}

fn pair(name: impl Into<String>, value: impl Into<String>) -> (String, String) {
    (name.into(), value.into())
}

impl Tree {
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of nodes made so far.
    pub fn len(&self) -> usize {
        self.nodes.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// A node of any part. A part names only nodes made before it (their [`NodeId::index`]).
    pub fn part(&self, part: Part) -> NodeRef<'_> {
        let mut nodes = self.nodes.borrow_mut();
        let id = NodeId(u32::try_from(nodes.len()).expect("a tree of more than 4 billion nodes"));
        for child in children(&part) {
            assert!(child < id.0, "node {} holds node {child}, which is not made yet", id.0);
        }
        nodes.push(Node {
            part,
            key: None,
            hints: Vec::new(),
        });
        NodeRef { tree: self, id }
    }

    // ---- the tree ----

    /// The head of the page or the panel, in place of its label in gasho-plugin.json; elsewhere, at the top of the view.
    /// The last one said is the tree's.
    pub fn header(&self, title: impl Into<String>) -> HeaderRef<'_> {
        *self.header.borrow_mut() = Some(ViewHeader {
            title: title.into(),
            subtitle: None,
            icon: None,
            back: None,
            actions: Vec::new(),
        });
        HeaderRef(self)
    }

    /// The view is as high as its place, which does not scroll: a [`Tree::scroll`] without a height, a terminal, a
    /// transcript, a board and a split take the height the others leave.
    pub fn fill(&self) {
        self.fill.set(true);
    }

    /// The root of a view that has nothing to show now: its place is not drawn either, but for its head ([`Tree::header`]),
    /// with nothing below it.
    pub fn nothing(&self) -> NodeRef<'_> {
        NodeRef {
            tree: self,
            id: NOTHING,
        }
    }

    // ---- what lays out the others ----

    /// Children side by side, from the top down.
    pub fn column<I: Into<NodeId>>(&self, children: impl IntoIterator<Item = I>) -> NodeRef<'_> {
        self.stack(Direction::Column, Gap::Medium, children)
    }

    /// Children side by side, from the start to the end, their middles on one line ([`NodeRef::align`]).
    pub fn row<I: Into<NodeId>>(&self, children: impl IntoIterator<Item = I>) -> NodeRef<'_> {
        self.stack(Direction::Row, Gap::Small, children).align(Align::Center)
    }

    /// Children in `direction`, their starts on one line ([`NodeRef::align`]).
    pub fn stack<I: Into<NodeId>>(
        &self,
        direction: Direction,
        gap: Gap,
        children: impl IntoIterator<Item = I>,
    ) -> NodeRef<'_> {
        self.part(Part::Stack(Stack {
            direction,
            gap,
            align: Align::Start,
            spread: false,
            children: ids(children),
        }))
    }

    /// Two parts side by side, `side` the narrower one, after `main` unless [`NodeRef::side_first`]. Where there is no
    /// room for both, the side goes below ([`NodeRef::narrow`]).
    pub fn split(&self, main: impl Into<NodeId>, side: impl Into<NodeId>) -> NodeRef<'_> {
        self.part(Part::Split(Split {
            main: main.into().0,
            side: side.into().0,
            side_first: false,
            side_width: None,
            main_width: None,
            narrow: SplitNarrow::SideBelow,
        }))
    }

    /// Scrolls past `max_height` pixels: with none, past the height the others leave ([`Tree::fill`]).
    pub fn scroll(&self, child: impl Into<NodeId>, max_height: Option<u32>) -> NodeRef<'_> {
        self.part(Part::Scroll(ScrollArea {
            max_height,
            follow_end: false,
            child: child.into().0,
        }))
    }

    pub fn section<I: Into<NodeId>>(
        &self,
        title: impl Into<String>,
        children: impl IntoIterator<Item = I>,
    ) -> NodeRef<'_> {
        self.part(Part::Section(Section {
            title: title.into(),
            icon: None,
            trailing: Vec::new(),
            children: ids(children),
        }))
    }

    /// A frame around its children: one thing among others of its kind.
    pub fn card<I: Into<NodeId>>(&self, children: impl IntoIterator<Item = I>) -> NodeRef<'_> {
        self.part(Part::Card(Card {
            tone: Tone::Neutral,
            press: None,
            menu: None,
            selected: false,
            tooltip: None,
            children: ids(children),
        }))
    }

    pub fn divider(&self) -> NodeRef<'_> {
        self.part(Part::Divider)
    }

    // ---- what shows something ----

    pub fn text(&self, text: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Text(Text {
            text: text.into(),
            style: TextStyle::Normal,
            tone: Tone::Neutral,
            max_lines: None,
            selectable: false,
        }))
    }

    pub fn markdown(&self, markdown: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Markdown(Markdown {
            text: markdown.into(),
            images: Vec::new(),
            links: Vec::new(),
            on_task: None,
        }))
    }

    pub fn code(&self, text: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Code(CodeBlock {
            text: text.into(),
            language: None,
            max_lines: None,
            from_end: false,
            tones: Vec::new(),
        }))
    }

    /// A unified diff.
    pub fn diff(&self, diff: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Diff(diff.into()))
    }

    /// `src`: an https URL, a data: URL, or what `github::attachment_src` of the daemon part gave.
    pub fn image(&self, src: impl Into<String>, alt: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Image(Image {
            src: src.into(),
            alt: alt.into(),
            max_width: None,
            round: false,
            press: None,
        }))
    }

    pub fn badge(&self, label: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Badge(Badge {
            label: label.into(),
            tone: Tone::Neutral,
            icon: None,
            image: None,
            color: None,
            tooltip: None,
            press: None,
            on_remove: None,
        }))
    }

    /// One of Gasho's icons ([`ICONS`]): its name, or an [`Icon`] with a tone and what it says.
    pub fn icon(&self, icon: impl Into<Icon>) -> NodeRef<'_> {
        self.part(Part::Icon(icon.into()))
    }

    /// A time, in milliseconds since the Unix epoch.
    pub fn time(&self, at: u64, format: TimeFormat) -> NodeRef<'_> {
        self.part(Part::Time(Time { at, format }))
    }

    /// A spinner with a label, or a bar once it says how far it is ([`NodeRef::value`]).
    pub fn progress(&self, label: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Progress(Progress {
            label: Some(label.into()),
            value: None,
            tone: Tone::Neutral,
        }))
    }

    /// A spinner alone.
    pub fn spinner(&self) -> NodeRef<'_> {
        self.part(Part::Progress(Progress {
            label: None,
            value: None,
            tone: Tone::Neutral,
        }))
    }

    pub fn empty(&self, title: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Empty(Empty {
            title: title.into(),
            body: None,
            icon: None,
            actions: Vec::new(),
        }))
    }

    /// `body`: none when empty.
    pub fn callout<I: Into<NodeId>>(
        &self,
        tone: Tone,
        body: impl Into<String>,
        actions: impl IntoIterator<Item = I>,
    ) -> NodeRef<'_> {
        self.part(Part::Callout(Callout {
            tone,
            icon: None,
            title: None,
            body: Some(body.into()).filter(|b| !b.is_empty()),
            children: Vec::new(),
            actions: ids(actions),
        }))
    }

    // ---- what the person does something with ----

    /// A button. `press`: a text is the action that `handle` receives; a [`Target`] is gone to, and [`Press::Copy`]
    /// copies, without asking the plugin. A secondary one: [`NodeRef::primary`], [`NodeRef::ghost`] and
    /// [`NodeRef::danger`] change that. With an empty label, an icon only ([`NodeRef::icon`], [`NodeRef::tooltip`]).
    pub fn button(&self, label: impl Into<String>, press: impl Into<Press>) -> NodeRef<'_> {
        self.part(Part::Button(Button {
            label: label.into(),
            press: press.into(),
            style: ButtonStyle::Secondary,
            icon: None,
            tooltip: None,
            badge: None,
            pressed: None,
            busy: false,
            disabled: false,
            confirm: None,
            shortcut: None,
        }))
    }

    /// An https link, opened outside Gasho.
    pub fn link(&self, label: impl Into<String>, url: impl Into<String>) -> NodeRef<'_> {
        self.link_to(label, Target::url(url))
    }

    /// A link that does what `press` says.
    pub fn link_to(&self, label: impl Into<String>, press: impl Into<Press>) -> NodeRef<'_> {
        self.part(Part::Link(Link {
            label: label.into(),
            icon: None,
            press: press.into(),
        }))
    }

    /// A button that opens a list to press: of [`MenuItem`]s, or of [`MenuEntry`]s when there is more in it.
    pub fn menu<E: Into<MenuEntry>>(
        &self,
        label: impl Into<String>,
        entries: impl IntoIterator<Item = E>,
    ) -> NodeRef<'_> {
        self.part(Part::Menu(Menu {
            label: label.into(),
            icon: None,
            style: ButtonStyle::Secondary,
            tooltip: None,
            disabled: false,
            entries: entries.into_iter().map(Into::into).collect(),
        }))
    }

    /// A button that opens a list to search and pick from. `on_pick`: the action `handle` receives with what was picked,
    /// a text, or texts of a [`NodeRef::multiple`] one.
    pub fn picker(
        &self,
        label: impl Into<String>,
        on_pick: impl Into<String>,
        options: impl IntoIterator<Item = PickerOption>,
    ) -> NodeRef<'_> {
        self.part(Part::Picker(Picker {
            label: label.into(),
            icon: None,
            style: ButtonStyle::Secondary,
            tooltip: None,
            disabled: false,
            placeholder: None,
            options: options.into_iter().collect(),
            multiple: false,
            on_pick: on_pick.into(),
            on_search: None,
            on_open: None,
            on_create: None,
            busy: false,
            more: false,
            error: None,
        }))
    }

    /// A button that opens a small window beside it, with `children` in it.
    pub fn popover<I: Into<NodeId>>(
        &self,
        label: impl Into<String>,
        children: impl IntoIterator<Item = I>,
    ) -> NodeRef<'_> {
        self.part(Part::Popover(Popover {
            label: label.into(),
            icon: None,
            style: ButtonStyle::Secondary,
            tooltip: None,
            disabled: false,
            on_open: None,
            stay_open: false,
            children: ids(children),
        }))
    }

    /// `selected`: the id of the tab shown first. The app switches tabs by itself, at once, also while the action of
    /// [`NodeRef::on_change`] is on its way: a `selected` that only comes back from what was told does not undo what
    /// the person picked since.
    pub fn tabs(&self, selected: impl Into<String>, tabs: impl IntoIterator<Item = Tab>) -> NodeRef<'_> {
        self.part(Part::Tabs(Tabs {
            tabs: tabs.into_iter().collect(),
            selected: selected.into(),
            on_change: None,
        }))
    }

    pub fn disclosure<I: Into<NodeId>>(
        &self,
        summary: impl Into<String>,
        children: impl IntoIterator<Item = I>,
    ) -> NodeRef<'_> {
        self.part(Part::Disclosure(Disclosure {
            summary: summary.into(),
            icon: None,
            image: None,
            trailing: Vec::new(),
            open: false,
            on_toggle: None,
            children: ids(children),
        }))
    }

    /// Open for as long as it is in the tree, over the whole app.
    pub fn dialog<I: Into<NodeId>>(
        &self,
        title: impl Into<String>,
        children: impl IntoIterator<Item = I>,
    ) -> NodeRef<'_> {
        self.part(Part::Dialog(Dialog {
            title: title.into(),
            wide: false,
            children: ids(children),
            actions: Vec::new(),
            on_close: None,
        }))
    }

    /// Its fields are sent together by its buttons ([`Submit`]).
    pub fn form<I: Into<NodeId>>(
        &self,
        children: impl IntoIterator<Item = I>,
        submits: impl IntoIterator<Item = Submit>,
    ) -> NodeRef<'_> {
        self.part(Part::Form(Form {
            children: ids(children),
            submits: submits.into_iter().collect(),
            trailing: Vec::new(),
            submit_on: SubmitOn::Button,
            disabled: false,
            busy: false,
            reset: false,
        }))
    }

    /// A field of one line: [`NodeRef::multiline`] and [`NodeRef::kind`] change that. `name`: the key of its value in its
    /// form's event.
    pub fn field(&self, name: impl Into<String>, label: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Field(Field {
            name: name.into(),
            label: label.into(),
            kind: FieldKind::Text,
            value: String::new(),
            placeholder: None,
            hint: None,
            error: None,
            max_length: None,
            min: None,
            max: None,
            disabled: false,
            autofocus: false,
            keep_draft: false,
            on_change: None,
            on_edit: None,
        }))
    }

    /// `value`: the option picked, none when it is of no option.
    pub fn select(
        &self,
        name: impl Into<String>,
        label: impl Into<String>,
        value: impl Into<String>,
        options: impl IntoIterator<Item = SelectOption>,
    ) -> NodeRef<'_> {
        self.part(Part::Select(Select {
            name: name.into(),
            label: label.into(),
            options: options.into_iter().collect(),
            value: value.into(),
            hint: None,
            error: None,
            disabled: false,
            on_change: None,
        }))
    }

    pub fn checkbox(&self, name: impl Into<String>, label: impl Into<String>, checked: bool) -> NodeRef<'_> {
        self.part(Part::Checkbox(Checkbox {
            name: name.into(),
            label: label.into(),
            checked,
            switch: false,
            hint: None,
            disabled: false,
            on_change: None,
        }))
    }

    // ---- lists ----

    /// A list of [`Tree::item`]s.
    pub fn rows<I: Into<NodeId>>(&self, rows: impl IntoIterator<Item = I>) -> NodeRef<'_> {
        self.part(Part::Rows(ids(rows)))
    }

    /// A row of a list ([`Tree::rows`]).
    pub fn item(&self, title: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Row(Row {
            icon: None,
            title: title.into(),
            wrap: false,
            subtitle: None,
            meta: Vec::new(),
            trailing: Vec::new(),
            children: Vec::new(),
            press: None,
            menu: None,
            selected: false,
            tooltip: None,
        }))
    }

    /// `rows`: each row's cells, one a column.
    pub fn table<R: IntoIterator<Item = I>, I: Into<NodeId>>(
        &self,
        columns: impl IntoIterator<Item = Column>,
        rows: impl IntoIterator<Item = R>,
    ) -> NodeRef<'_> {
        self.part(Part::Table(Table {
            columns: columns.into_iter().collect(),
            rows: rows.into_iter().map(ids).collect(),
        }))
    }

    /// Columns of cards side by side.
    pub fn board(&self, columns: impl IntoIterator<Item = BoardColumn>) -> NodeRef<'_> {
        self.part(Part::Board(Board {
            columns: columns.into_iter().collect(),
            on_move: None,
        }))
    }

    // ---- Gasho's own ----

    /// The terminal of a session's folder (needs the permission "terminal").
    pub fn terminal(&self, machine: impl Into<String>, session_id: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Terminal(Terminal {
            session: SessionRef::new(machine, session_id),
            on_exit: None,
        }))
    }

    /// The conversation of a session.
    pub fn transcript(&self, machine: impl Into<String>, session_id: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Transcript(SessionRef::new(machine, session_id)))
    }

    /// The chat box of a session.
    pub fn message_input(&self, machine: impl Into<String>, session_id: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::MessageInput(MessageInput {
            session: SessionRef::new(machine, session_id),
            placeholder: None,
            pickers: false,
            autofocus: false,
            on_sent: None,
        }))
    }

    /// A group of the sidebar's lists (the contributions "session-categories" and "worktree-groupings"): a heading,
    /// which the person can fold, over its [`Tree::session_item`]s or [`Tree::worktree_item`]s. `id` is the same
    /// whenever it is drawn: Gasho keeps the folding and the order the person dragged the groups into by it.
    pub fn group<I: Into<NodeId>>(
        &self,
        id: impl Into<String>,
        title: impl Into<String>,
        children: impl IntoIterator<Item = I>,
    ) -> NodeRef<'_> {
        self.part(Part::Group(Group {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            tooltip: None,
            icon: None,
            collapsed: false,
            children: ids(children),
            launch: None,
            on_drop: None,
        }))
    }

    /// A session in the sidebar's lists, as Gasho draws its row.
    pub fn session_item(&self, machine: impl Into<String>, session_id: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::SessionItem(SessionRef::new(machine, session_id)))
    }

    /// A worktree in the sidebar's lists, as Gasho draws its row.
    pub fn worktree_item(&self, machine: impl Into<String>, path: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::WorktreeItem(WorktreeRef::new(machine, path)))
    }

    /// A tab beside the sessions of a worktree (the contribution "worktree-tabs"), which opens the worktree view `view` of
    /// the plugin with the arguments [`NodeRef::param`] gives.
    pub fn worktree_tab(&self, view: impl Into<String>, label: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::WorktreeTab(WorktreeTab {
            view: view.into(),
            params: Vec::new(),
            label: label.into(),
            icon: None,
            badge: None,
            tooltip: None,
        }))
    }

    /// The WIT tree of the nodes that `root` and the head hold, and of `root`, last: in the order they were made, so that
    /// each node names only nodes before it. Nodes they do not hold are left out. The builder is empty after it, for
    /// another tree.
    ///
    /// # Panics
    ///
    /// When a node is held twice: an app would draw it in two places. With a fake host, also for what an app would not
    /// draw as it was meant (see the module).
    pub fn finish(&self, root: impl Into<NodeId>) -> WitTree {
        let root = root.into();
        let mut nodes = std::mem::take(&mut *self.nodes.borrow_mut());
        let mut header = self.header.take();
        let fill = self.fill.take();
        let actions = header.as_mut().map(|h| &mut h.actions);
        // Without a root, the last node is one of the head's: that is how a tree says that there is nothing below it.
        let root = (root != NOTHING).then_some(root.0 as usize);
        assert!(
            root.is_none_or(|r| r < nodes.len()),
            "the root is not a node of this tree"
        );
        nodes = keep_held(nodes, root, actions);
        let tree = WitTree { nodes, header, fill };
        if crate::testing::current().is_some() {
            check(&tree);
        }
        tree
    }
}

/// The nodes that `root` and `actions` (those of the head) hold, and `root` last, with their new indexes. A node comes
/// after those it holds, which may have been made after it (a section's `trailing`, say).
fn keep_held(mut nodes: Vec<Node>, root: Option<usize>, actions: Option<&mut Vec<u32>>) -> Vec<Node> {
    let mut actions: Vec<&mut u32> = actions.into_iter().flatten().collect();
    let mut held = vec![false; nodes.len()];
    let mut left: Vec<usize> = root.into_iter().collect();
    left.iter().for_each(|i| held[*i] = true);
    let mut hold = |i: u32, left: &mut Vec<usize>| {
        let i = i as usize;
        assert!(!held[i], "node {i} is held twice");
        held[i] = true;
        left.push(i);
    };
    for i in &actions {
        hold(**i, &mut left);
    }
    while let Some(i) = left.pop() {
        for child in children(&nodes[i].part) {
            hold(child, &mut left);
        }
    }
    let mut new_index: Vec<Option<u32>> = vec![None; nodes.len()];
    let mut order: Vec<usize> = Vec::new();
    for i in (0..nodes.len()).filter(|i| held[*i] && Some(*i) != root).chain(root) {
        let mut left = vec![i];
        while let Some(&i) = left.last() {
            let before = left.len();
            if new_index[i].is_none() {
                let mut first = children(&nodes[i].part);
                first.retain(|c| new_index[*c as usize].is_none());
                left.extend(first.iter().rev().map(|c| *c as usize));
                if left.len() == before {
                    new_index[i] = Some(order.len() as u32);
                    order.push(i);
                }
            }
            if left.len() == before {
                left.pop();
            }
        }
    }
    let new = |old: &mut u32| *old = new_index[*old as usize].expect("a node held is kept");
    actions.iter_mut().for_each(|i| new(i));
    order
        .into_iter()
        .map(|i| {
            let mut node = Node {
                part: std::mem::replace(&mut nodes[i].part, Part::Divider),
                key: nodes[i].key.take(),
                hints: std::mem::take(&mut nodes[i].hints),
            };
            children_mut(&mut node.part).into_iter().for_each(new);
            node
        })
        .collect()
}

/// What a tree may have at most: gasho-daemon gives a larger or a deeper one to no app.
const MAX_NODES: usize = 10_000;
const MAX_DEPTH: u32 = 64;

/// What a tree has that an app would not draw, or not as it was meant: the plugin's tests fail with it.
fn check(tree: &WitTree) {
    let nodes = tree.nodes.len();
    assert!(nodes <= MAX_NODES, "the tree has {nodes} nodes: at most {MAX_NODES}");
    let mut depths: Vec<u32> = Vec::with_capacity(nodes);
    for node in &tree.nodes {
        let below = children(&node.part).into_iter().map(|c| depths[c as usize]).max();
        depths.push(1 + below.unwrap_or(0));
    }
    let depth = depths.into_iter().max().unwrap_or(0);
    assert!(depth <= MAX_DEPTH, "the tree is {depth} deep: at most {MAX_DEPTH}");

    /// The values of "icon" anywhere in the JSON of a tree.
    fn icons(v: &serde_json::Value) {
        use serde_json::Value;
        match v {
            Value::Object(o) => {
                let part = (o.get("tag").and_then(Value::as_str) == Some("icon")).then(|| &v["val"]);
                for icon in o.get("icon").into_iter().chain(part) {
                    let name = icon.as_str().or(icon["name"].as_str()).unwrap_or_default();
                    assert!(
                        icons::is_icon(name),
                        "no app is sure to draw the icon {name:?}: gasho_plugin::tree::ICONS has those that every app does"
                    );
                }
                o.values().for_each(icons);
            }
            Value::Array(a) => a.iter().for_each(icons),
            _ => {}
        }
    }
    icons(&to_json(tree));
    check_keys(tree);
    check_widths(tree);
    for node in &tree.nodes {
        let menu = match &node.part {
            Part::Card(c) => c.menu,
            Part::Row(r) => r.menu,
            _ => None,
        };
        let Some(menu) = menu else { continue };
        let menu = &tree.nodes[menu as usize].part;
        assert!(
            matches!(menu, Part::Menu(_) | Part::Popover(_)),
            "the menu of a {} is a {}, not a menu or a popover",
            tag(&node.part),
            tag(menu)
        );
    }
}

fn check_widths(tree: &WitTree) {
    for node in &tree.nodes {
        let widths: Vec<Option<u32>> = match &node.part {
            Part::Split(s) => vec![s.side_width, s.main_width],
            Part::Board(b) => b.columns.iter().map(|c| c.width).collect(),
            Part::Image(i) => vec![i.max_width],
            _ => continue,
        };
        assert!(
            !widths.contains(&Some(0)),
            "a {} has a width of 0 pixels",
            tag(&node.part)
        );
    }
}

/// What goes by a node's key, and has none or the key of another: nothing on the screen tells, but a draft is lost, a card
/// that was moved cannot be told, and what was typed in one node shows in another.
fn check_keys(tree: &WitTree) {
    let key = |i: &u32| tree.nodes[*i as usize].key.as_deref();
    let unlike = |held: &[u32], by: &str| {
        let mut seen = std::collections::BTreeSet::new();
        for key in held.iter().filter_map(key) {
            assert!(seen.insert(key), "two of what {by} holds have the key {key:?}");
        }
    };
    if let Some(header) = &tree.header {
        unlike(&header.actions, "the head");
    }
    let mut drafts = std::collections::BTreeSet::new();
    for node in &tree.nodes {
        unlike(&children(&node.part), &format!("a {}", tag(&node.part)));
        match &node.part {
            Part::Field(f) if f.keep_draft => {
                let Some(key) = &node.key else {
                    panic!("the field {:?} keeps its draft by its key, and has none", f.name);
                };
                // Whatever holds them: a draft goes by the view and the key alone.
                assert!(
                    drafts.insert(key),
                    "two fields that keep their drafts have the key {key:?}, and would share one: give each its own in the view"
                );
            }
            Part::Board(b) => {
                for c in &b.columns {
                    let all = c.cards.iter().all(|i| key(i).is_some());
                    assert!(all, "a card of the column {:?} has no key", c.id);
                }
            }
            _ => {}
        }
    }
}

macro_rules! held_by {
    ($name:ident $(, $m:tt)?) => {
        fn $name(part: &$($m)? Part) -> Vec<&$($m)? u32> {
            let mut out = Vec::new();
            match part {
                Part::Stack(p) => out.extend(&$($m)? p.children),
                Part::Split(p) => out.extend([&$($m)? p.main, &$($m)? p.side]),
                Part::Scroll(p) => out.push(&$($m)? p.child),
                Part::Section(p) => {
                    out.extend(&$($m)? p.trailing);
                    out.extend(&$($m)? p.children);
                }
                Part::Card(p) => {
                    out.extend(&$($m)? p.menu);
                    out.extend(&$($m)? p.children);
                }
                Part::Empty(p) => out.extend(&$($m)? p.actions),
                Part::Callout(p) => {
                    out.extend(&$($m)? p.children);
                    out.extend(&$($m)? p.actions);
                }
                Part::Popover(p) => out.extend(&$($m)? p.children),
                Part::Tabs(p) => {
                    for tab in &$($m)? p.tabs {
                        out.extend(&$($m)? tab.child);
                    }
                }
                Part::Disclosure(p) => {
                    out.extend(&$($m)? p.trailing);
                    out.extend(&$($m)? p.children);
                }
                Part::Dialog(p) => {
                    out.extend(&$($m)? p.children);
                    out.extend(&$($m)? p.actions);
                }
                Part::Form(p) => {
                    out.extend(&$($m)? p.children);
                    out.extend(&$($m)? p.trailing);
                }
                Part::Rows(p) => out.extend(p),
                Part::Row(p) => {
                    out.extend(&$($m)? p.meta);
                    out.extend(&$($m)? p.trailing);
                    out.extend(&$($m)? p.children);
                    out.extend(&$($m)? p.menu);
                }
                Part::Table(p) => {
                    for row in &$($m)? p.rows {
                        out.extend(row);
                    }
                }
                Part::Board(p) => {
                    for column in &$($m)? p.columns {
                        out.extend(&$($m)? column.trailing);
                        out.extend(&$($m)? column.cards);
                    }
                }
                Part::Group(p) => out.extend(&$($m)? p.children),
                Part::Divider
                | Part::Text(_)
                | Part::Markdown(_)
                | Part::Code(_)
                | Part::Diff(_)
                | Part::Image(_)
                | Part::Badge(_)
                | Part::Icon(_)
                | Part::Time(_)
                | Part::Progress(_)
                | Part::Button(_)
                | Part::Link(_)
                | Part::Menu(_)
                | Part::Picker(_)
                | Part::Field(_)
                | Part::Select(_)
                | Part::Checkbox(_)
                | Part::Terminal(_)
                | Part::Transcript(_)
                | Part::MessageInput(_)
                | Part::SessionItem(_)
                | Part::WorktreeItem(_)
                | Part::WorktreeTab(_) => {}
            }
            out
        }
    };
}

held_by!(children_ref);
held_by!(children_mut, mut);

/// The indexes of the nodes a part holds.
pub fn children(part: &Part) -> Vec<u32> {
    children_ref(part).into_iter().copied().collect()
}

/// The head of a tree ([`Tree::header`]), to give more of it.
#[derive(Clone, Copy)]
pub struct HeaderRef<'t>(&'t Tree);

impl HeaderRef<'_> {
    fn edit(self, f: impl FnOnce(&mut ViewHeader)) -> Self {
        f(self
            .0
            .header
            .borrow_mut()
            .as_mut()
            .expect("the tree has no head any more"));
        self
    }

    pub fn subtitle(self, subtitle: impl Into<String>) -> Self {
        self.edit(|h| h.subtitle = Some(subtitle.into()))
    }

    pub fn icon(self, icon: impl Into<Icon>) -> Self {
        self.edit(|h| h.icon = Some(icon.into()))
    }

    /// A button that goes back there.
    pub fn back(self, target: Target) -> Self {
        self.edit(|h| h.back = Some(target))
    }

    /// At its end: buttons, menus, links, badges, texts, times.
    pub fn actions<I: Into<NodeId>>(self, actions: impl IntoIterator<Item = I>) -> Self {
        self.edit(|h| h.actions = ids(actions))
    }
}

/// What [`NodeRef::value`] takes: how far a progress is, from 0 to 1, or the text of a field.
pub enum PartValue {
    Share(f32),
    Text(String),
}

impl From<f32> for PartValue {
    fn from(v: f32) -> Self {
        Self::Share(v)
    }
}

impl From<f64> for PartValue {
    fn from(v: f64) -> Self {
        Self::Share(v as f32)
    }
}

impl From<&str> for PartValue {
    fn from(v: &str) -> Self {
        Self::Text(v.into())
    }
}

impl From<String> for PartValue {
    fn from(v: String) -> Self {
        Self::Text(v)
    }
}

/// Changes the part of a node, of one of the cases named; any other panics with the name of the method.
macro_rules! edit {
    ($self:ident, $what:literal, $($case:ident)|+, $p:ident => $e:expr) => {
        $self.edit($what, |part| match part {
            $(Part::$case($p) => {
                $e;
                true
            })+
            _ => false,
        })
    };
}

impl<'t> NodeRef<'t> {
    /// Its index.
    pub fn id(self) -> NodeId {
        self.id
    }

    fn node(self, f: impl FnOnce(&mut Node)) -> Self {
        assert!(self.id != NOTHING, "Tree::nothing is no node");
        f(&mut self.tree.nodes.borrow_mut()[self.id.0 as usize]);
        self
    }

    fn edit(self, what: &str, f: impl FnOnce(&mut Part) -> bool) -> Self {
        self.node(|n| assert!(f(&mut n.part), "{what} is not for a {}", tag(&n.part)))
    }

    /// Keeps what the person typed, whether it is open and where it scrolled, across renders; events from it carry it.
    pub fn key(self, key: impl Into<String>) -> Self {
        self.node(|n| n.key = Some(key.into()))
    }

    /// A detail of its looks that a minor version of the plugin API after 2.2 names (WIT node.hints): an app leaves out
    /// one it does not know.
    pub fn look(self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.node(|n| n.hints.push(pair(name, value)))
    }

    /// `f` of it only when `on`: `.when(is_open, |b| b.danger())`.
    pub fn when(self, on: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if on { f(self) } else { self }
    }

    /// `f` of it with the value, when there is one.
    pub fn when_some<T>(self, value: Option<T>, f: impl FnOnce(Self, T) -> Self) -> Self {
        match value {
            Some(v) => f(self, v),
            None => self,
        }
    }

    // ---- what several parts take ----

    /// The tone of a text, a badge, a progress, or the frame of a card.
    pub fn tone(self, tone: Tone) -> Self {
        edit!(self, "tone", Text | Badge | Progress | Card, p => p.tone = tone)
    }

    /// An icon: its name, or, but for a badge and what is pressed (a button, a link, a menu, a picker, a popover), an
    /// [`Icon`] with a tone and what it says.
    pub fn icon(self, icon: impl Into<Icon>) -> Self {
        let icon = icon.into();
        self.edit("icon", |part| {
            let name = match part {
                Part::Badge(p) => &mut p.icon,
                Part::Button(p) => &mut p.icon,
                Part::Link(p) => &mut p.icon,
                Part::Menu(p) => &mut p.icon,
                Part::Picker(p) => &mut p.icon,
                Part::Popover(p) => &mut p.icon,
                _ => {
                    let whole = match part {
                        Part::Section(p) => &mut p.icon,
                        Part::Empty(p) => &mut p.icon,
                        Part::Callout(p) => &mut p.icon,
                        Part::Disclosure(p) => &mut p.icon,
                        Part::Row(p) => &mut p.icon,
                        Part::Group(p) => &mut p.icon,
                        Part::WorktreeTab(p) => &mut p.icon,
                        _ => return false,
                    };
                    *whole = Some(icon);
                    return true;
                }
            };
            assert!(
                icon.tone == Tone::Neutral && icon.label.is_none(),
                "the icon of a badge and of what is pressed has no tone and no label of its own"
            );
            *name = Some(icon.name);
            true
        })
    }

    /// Shown when pointed at. Of a button with an icon only: what it is called.
    pub fn tooltip(self, tooltip: impl Into<String>) -> Self {
        let tooltip = Some(tooltip.into());
        edit!(self, "tooltip", Card | Badge | Button | Menu | Picker | Popover | Row | Group | WorktreeTab, p => p.tooltip = tooltip)
    }

    /// What a press of a card, a row, an image or a badge does: a text is the action that `handle` receives.
    pub fn press(self, press: impl Into<Press>) -> Self {
        let press = Some(press.into());
        edit!(self, "press", Card | Row | Image | Badge, p => p.press = press)
    }

    /// What `handle` receives when the person presses a card, a row, an image or a badge: [`NodeRef::press`] of an
    /// action.
    pub fn action(self, action: impl Into<String>) -> Self {
        self.press(action.into())
    }

    /// In place of the press of a card or a row: the [`Tree::menu`] or the [`Tree::popover`] that one opens beside it.
    pub fn menu(self, menu: impl Into<NodeId>) -> Self {
        let menu = Some(menu.into().0);
        edit!(self, "menu", Card | Row, p => p.menu = menu)
    }

    /// A card or a row that is the one picked.
    pub fn selected(self) -> Self {
        edit!(self, "selected", Card | Row, p => p.selected = true)
    }

    /// At the end of a section's title, a disclosure's summary, a row, or beside the buttons of a form.
    pub fn trailing<I: Into<NodeId>>(self, trailing: impl IntoIterator<Item = I>) -> Self {
        let trailing = ids(trailing);
        edit!(self, "trailing", Section | Disclosure | Form | Row, p => p.trailing = trailing)
    }

    /// Under the text of a callout, or under a row.
    pub fn children<I: Into<NodeId>>(self, children: impl IntoIterator<Item = I>) -> Self {
        let children = ids(children);
        edit!(self, "children", Callout | Row, p => p.children = children)
    }

    /// The buttons of an empty state or a dialog.
    pub fn actions<I: Into<NodeId>>(self, actions: impl IntoIterator<Item = I>) -> Self {
        let actions = ids(actions);
        edit!(self, "actions", Empty | Dialog, p => p.actions = actions)
    }

    /// How far a progress is, from 0 to 1, or the text of a field.
    pub fn value(self, value: impl Into<PartValue>) -> Self {
        let value = value.into();
        self.edit("this value", |part| match (part, value) {
            (Part::Progress(p), PartValue::Share(v)) => {
                p.value = Some(v);
                true
            }
            (Part::Field(p), PartValue::Text(v)) => {
                p.value = v;
                true
            }
            _ => false,
        })
    }

    /// A count or a short word after the label of a button or a worktree's tab.
    pub fn badge(self, badge: impl Into<String>) -> Self {
        let badge = Some(badge.into());
        edit!(self, "badge", Button | WorktreeTab, p => p.badge = badge)
    }

    /// It cannot be pressed, or changed.
    pub fn disabled(self) -> Self {
        edit!(self, "disabled", Button | Menu | Picker | Popover | Form | Field | Select | Checkbox, p => p.disabled = true)
    }

    /// What a button or a form asked for is still going on; the options of a picker are being read.
    pub fn busy(self) -> Self {
        edit!(self, "busy", Button | Picker | Form, p => p.busy = true)
    }

    /// Of a field, the search box of a picker, or a chat box.
    pub fn placeholder(self, placeholder: impl Into<String>) -> Self {
        let placeholder = Some(placeholder.into());
        edit!(self, "placeholder", Picker | Field | MessageInput, p => p.placeholder = placeholder)
    }

    /// Under a field, a select or a checkbox.
    pub fn hint(self, hint: impl Into<String>) -> Self {
        let hint = Some(hint.into());
        edit!(self, "hint", Field | Select | Checkbox, p => p.hint = hint)
    }

    /// What is wrong with the value of a field or a select, or why the options of a picker could not be read.
    pub fn error(self, error: impl Into<String>) -> Self {
        let error = Some(error.into());
        edit!(self, "error", Picker | Field | Select, p => p.error = error)
    }

    /// Ready to type in when it appears: a field, or a chat box.
    pub fn autofocus(self) -> Self {
        edit!(self, "autofocus", Field | MessageInput, p => p.autofocus = true)
    }

    /// The action `handle` receives when the person picks another tab or option (a text), typed in a field (a text), or
    /// checks a checkbox (a flag).
    pub fn on_change(self, action: impl Into<String>) -> Self {
        let action = Some(action.into());
        edit!(self, "on_change", Tabs | Field | Select | Checkbox, p => p.on_change = action)
    }

    /// The action `handle` receives when a picker or a popover opens, for what is read only then.
    pub fn on_open(self, action: impl Into<String>) -> Self {
        let action = Some(action.into());
        edit!(self, "on_open", Picker | Popover, p => p.on_open = action)
    }

    /// The lines of a text or a code block shown before the rest is cut or folds.
    pub fn max_lines(self, lines: u32) -> Self {
        edit!(self, "max_lines", Text | Code, p => p.max_lines = Some(lines))
    }

    fn button_style(self, style: ButtonStyle) -> Self {
        edit!(self, "a button's style", Button | Menu | Picker | Popover, p => p.style = style)
    }

    /// The style of a button, or of the button that opens a menu, a picker or a popover.
    pub fn primary(self) -> Self {
        self.button_style(ButtonStyle::Primary)
    }

    /// As [`NodeRef::primary`]: that of one no style is given to.
    pub fn secondary(self) -> Self {
        self.button_style(ButtonStyle::Secondary)
    }

    /// As [`NodeRef::primary`].
    pub fn ghost(self) -> Self {
        self.button_style(ButtonStyle::Ghost)
    }

    /// As [`NodeRef::primary`].
    pub fn danger(self) -> Self {
        self.button_style(ButtonStyle::Danger)
    }

    // ---- what lays out the others ----

    /// The space between a stack's children.
    pub fn gap(self, gap: Gap) -> Self {
        edit!(self, "gap", Stack, p => p.gap = gap)
    }

    /// How a stack's children align across it. In a column, what is a place of its own (a section, a card, rows, a field,
    /// …) is as wide as the column anyway.
    pub fn align(self, align: Align) -> Self {
        edit!(self, "align", Stack, p => p.align = align)
    }

    /// A stack's children take its whole length, with the space between them.
    pub fn spread(self) -> Self {
        edit!(self, "spread", Stack, p => p.spread = true)
    }

    /// The side of a split comes before its main part.
    pub fn side_first(self) -> Self {
        edit!(self, "side_first", Split, p => p.side_first = true)
    }

    /// The width of a split's side, in pixels.
    pub fn side_width(self, pixels: u32) -> Self {
        edit!(self, "side_width", Split, p => p.side_width = Some(pixels))
    }

    /// The least width of a split's main part, in pixels: with less beside its side, it is narrow ([`NodeRef::narrow`]).
    pub fn main_width(self, pixels: u32) -> Self {
        edit!(self, "main_width", Split, p => p.main_width = Some(pixels))
    }

    /// What a split shows where there is no room for both of its parts.
    pub fn narrow(self, narrow: SplitNarrow) -> Self {
        edit!(self, "narrow", Split, p => p.narrow = narrow)
    }

    /// A scroll that shows its end first, and stays there while its child grows.
    pub fn follow_end(self) -> Self {
        edit!(self, "follow_end", Scroll, p => p.follow_end = true)
    }

    // ---- what shows something ----

    /// A text the person can select and copy.
    pub fn selectable(self) -> Self {
        edit!(self, "selectable", Text, p => p.selectable = true)
    }

    /// The style of a text.
    pub fn style(self, style: TextStyle) -> Self {
        edit!(self, "style", Text, p => p.style = style)
    }

    pub fn muted(self) -> Self {
        self.style(TextStyle::Muted)
    }

    pub fn strong(self) -> Self {
        self.style(TextStyle::Strong)
    }

    pub fn small(self) -> Self {
        self.style(TextStyle::Small)
    }

    pub fn heading(self) -> Self {
        self.style(TextStyle::Heading)
    }

    /// A text in letters of one width: the name of a branch, a commit.
    pub fn mono(self) -> Self {
        self.style(TextStyle::Mono)
    }

    /// Shows the image `src` ([`Tree::image`]) in a markdown where its text has the one at `url`.
    pub fn swap_image(self, url: impl Into<String>, src: impl Into<String>) -> Self {
        edit!(self, "swap_image", Markdown, p => p.images.push(pair(url, src)))
    }

    /// What a press of the links to `url` in a markdown does, in place of opening it.
    pub fn link_press(self, url: impl Into<String>, press: impl Into<Press>) -> Self {
        edit!(self, "link_press", Markdown, p => p.links.push((url.into(), press.into())))
    }

    /// The action `handle` receives when the person checks an item of a markdown's task lists ([`EventValue::Task`]).
    pub fn on_task(self, action: impl Into<String>) -> Self {
        edit!(self, "on_task", Markdown, p => p.on_task = Some(action.into()))
    }

    /// The language of a code block ("rust", "ts", …).
    pub fn language(self, language: impl Into<String>) -> Self {
        edit!(self, "language", Code, p => p.language = Some(language.into()))
    }

    /// The lines of a code block shown are the last ones (a log).
    pub fn from_end(self) -> Self {
        edit!(self, "from_end", Code, p => p.from_end = true)
    }

    /// Sets off a line of a code block, counted from 0.
    pub fn line_tone(self, line: u32, tone: Tone) -> Self {
        edit!(self, "line_tone", Code, p => p.tones.push((line, tone)))
    }

    /// The width of an image, in pixels, at most.
    pub fn max_width(self, pixels: u32) -> Self {
        edit!(self, "max_width", Image, p => p.max_width = Some(pixels))
    }

    /// An image cut to a circle.
    pub fn round(self) -> Self {
        edit!(self, "round", Image, p => p.round = true)
    }

    /// A small round picture before the label of a badge or the summary of a disclosure (what [`Tree::image`] takes).
    pub fn image(self, src: impl Into<String>) -> Self {
        edit!(self, "image", Badge | Disclosure, p => p.image = Some(src.into()))
    }

    /// The colour of a badge, in place of its tone: "#d73a4a".
    pub fn color(self, color: impl Into<String>) -> Self {
        edit!(self, "color", Badge, p => p.color = Some(color.into()))
    }

    /// The action `handle` receives when the person presses the × of a badge, which it then has.
    pub fn on_remove(self, action: impl Into<String>) -> Self {
        edit!(self, "on_remove", Badge, p => p.on_remove = Some(action.into()))
    }

    /// The body of an empty state.
    pub fn body(self, body: impl Into<String>) -> Self {
        edit!(self, "body", Empty, p => p.body = Some(body.into()))
    }

    /// The title of a callout.
    pub fn title(self, title: impl Into<String>) -> Self {
        edit!(self, "title", Callout, p => p.title = Some(title.into()))
    }

    // ---- what the person does something with ----

    /// Asks the person before a button's press: with a text, or a [`Confirmation`].
    pub fn confirm(self, confirm: impl Into<Confirmation>) -> Self {
        edit!(self, "confirm", Button, p => p.confirm = Some(confirm.into()))
    }

    /// Whether a button that turns something on and off is on.
    pub fn pressed(self, pressed: bool) -> Self {
        edit!(self, "pressed", Button, p => p.pressed = Some(pressed))
    }

    /// A key that presses a button while the view shows: "r", or a [`Shortcut`] to hold.
    pub fn shortcut(self, shortcut: impl Into<Shortcut>) -> Self {
        edit!(self, "shortcut", Button, p => p.shortcut = Some(shortcut.into()))
    }

    /// Several options of a picker can be checked.
    pub fn multiple(self) -> Self {
        edit!(self, "multiple", Picker, p => p.multiple = true)
    }

    /// The action `handle` receives with what is typed in the search box of a picker (a text), to give its options:
    /// until it took what is typed now without an error, Enter picks none. Nothing is sent once the list closed.
    pub fn on_search(self, action: impl Into<String>) -> Self {
        edit!(self, "on_search", Picker, p => p.on_search = Some(action.into()))
    }

    /// The action `handle` receives with a name that no option of a picker has (a text), to make one.
    pub fn on_create(self, action: impl Into<String>) -> Self {
        edit!(self, "on_create", Picker, p => p.on_create = Some(action.into()))
    }

    /// There are more options than those given to a picker.
    pub fn more(self) -> Self {
        edit!(self, "more", Picker, p => p.more = true)
    }

    /// A popover that stays open after a press or a form in it.
    pub fn stay_open(self) -> Self {
        edit!(self, "stay_open", Popover, p => p.stay_open = true)
    }

    /// A disclosure open at first. The app opens and closes it by itself, as it switches tabs.
    pub fn open(self) -> Self {
        edit!(self, "open", Disclosure, p => p.open = true)
    }

    /// The action `handle` receives when the person opens or closes a disclosure (a flag: whether it is open now).
    pub fn on_toggle(self, action: impl Into<String>) -> Self {
        edit!(self, "on_toggle", Disclosure, p => p.on_toggle = Some(action.into()))
    }

    /// A dialog as wide as the screen has room for, up to a page.
    pub fn wide(self) -> Self {
        edit!(self, "wide", Dialog, p => p.wide = true)
    }

    /// The action `handle` receives when the person closes a dialog, which the view then leaves out. Without it, only its
    /// buttons close it.
    pub fn on_close(self, action: impl Into<String>) -> Self {
        edit!(self, "on_close", Dialog, p => p.on_close = Some(action.into()))
    }

    /// The keys that send a form.
    pub fn submit_on(self, on: SubmitOn) -> Self {
        edit!(self, "submit_on", Form, p => p.submit_on = on)
    }

    /// What was sent goes from the fields of a form, once `handle` took it without an error.
    pub fn reset(self) -> Self {
        edit!(self, "reset", Form, p => p.reset = true)
    }

    /// The kind of a field: a number, a date, …
    pub fn kind(self, kind: FieldKind) -> Self {
        edit!(self, "kind", Field, p => p.kind = kind)
    }

    /// A field of several lines.
    pub fn multiline(self) -> Self {
        self.kind(FieldKind::Multiline)
    }

    /// The most characters a field takes, as JavaScript counts them.
    pub fn max_length(self, length: u32) -> Self {
        edit!(self, "max_length", Field, p => p.max_length = Some(length))
    }

    /// The least number a field takes.
    pub fn min(self, min: f64) -> Self {
        edit!(self, "min", Field, p => p.min = Some(min))
    }

    /// The largest number a field takes.
    pub fn max(self, max: f64) -> Self {
        edit!(self, "max", Field, p => p.max = Some(max))
    }

    /// What is typed in a field stays on the device until its form is sent, by its key, which it has to have, and no
    /// other field of the view that keeps its draft may have, wherever it is: see [`crate::view::ViewContext::drafts`].
    pub fn keep_draft(self) -> Self {
        edit!(self, "keep_draft", Field, p => p.keep_draft = true)
    }

    /// The action `handle` receives when the person starts to write in a field, and when they emptied it (a flag:
    /// whether there is something in it).
    pub fn on_edit(self, action: impl Into<String>) -> Self {
        edit!(self, "on_edit", Field, p => p.on_edit = Some(action.into()))
    }

    /// A checkbox drawn as a switch.
    pub fn switch(self) -> Self {
        edit!(self, "switch", Checkbox, p => p.switch = true)
    }

    // ---- lists ----

    /// The second line of a row of a list. Of a group, the dimmer text after its title: what tells it from another of the
    /// same title, the working server it is on.
    pub fn subtitle(self, subtitle: impl Into<String>) -> Self {
        edit!(self, "subtitle", Row | Group, p => p.subtitle = Some(subtitle.into()))
    }

    /// Under the title of a row, one after the other: badges, texts, times.
    pub fn meta<I: Into<NodeId>>(self, meta: impl IntoIterator<Item = I>) -> Self {
        edit!(self, "meta", Row, p => p.meta = ids(meta))
    }

    /// The title of a row goes on in the next lines when it is long.
    pub fn wrap(self) -> Self {
        edit!(self, "wrap", Row, p => p.wrap = true)
    }

    /// The action `handle` receives when the person moves a card of a board ([`EventValue::Move`]).
    pub fn on_move(self, action: impl Into<String>) -> Self {
        edit!(self, "on_move", Board, p => p.on_move = Some(action.into()))
    }

    // ---- Gasho's own ----

    /// The action `handle` receives when the shell of a terminal ended.
    pub fn on_exit(self, action: impl Into<String>) -> Self {
        edit!(self, "on_exit", Terminal, p => p.on_exit = Some(action.into()))
    }

    /// A chat box with its buttons that pick the model and the effort level.
    pub fn pickers(self) -> Self {
        edit!(self, "pickers", MessageInput, p => p.pickers = true)
    }

    /// The action `handle` receives when a message was sent from a chat box.
    pub fn on_sent(self, action: impl Into<String>) -> Self {
        edit!(self, "on_sent", MessageInput, p => p.on_sent = Some(action.into()))
    }

    /// A group that is folded at first.
    pub fn collapsed(self) -> Self {
        edit!(self, "collapsed", Group, p => p.collapsed = true)
    }

    /// The worktree whose folder the "＋" at the right of a group's heading starts a session in, in the sidebar's lists.
    /// Without it, there is no "＋".
    pub fn launch(self, machine: impl Into<String>, path: impl Into<String>) -> Self {
        edit!(self, "launch", Group, p => p.launch = Some(WorktreeRef::new(machine, path)))
    }

    /// The action `contribution_event` receives when the person drops a session or a worktree in a group
    /// ([`EventValue::Drop`]).
    pub fn on_drop(self, action: impl Into<String>) -> Self {
        edit!(self, "on_drop", Group, p => p.on_drop = Some(action.into()))
    }

    /// An argument of the view that a worktree's tab opens.
    pub fn param(self, name: impl Into<String>, value: impl Into<String>) -> Self {
        edit!(self, "param", WorktreeTab, p => p.params.push(pair(name, value)))
    }
}

// ---- what the parts are made of ----

/// `$t` of a text: `From<&str>` and `From<String>`, by the expression for the text.
macro_rules! from_text {
    ($($t:ident, $text:ident => $e:expr;)+) => {
        $(impl From<String> for $t {
            fn from($text: String) -> Self {
                $e
            }
        }

        impl From<&str> for $t {
            fn from(text: &str) -> Self {
                Self::from(text.to_owned())
            }
        })+
    };
}

from_text! {
    Icon, name => Self { name, tone: Tone::Neutral, label: None };
    Press, action => Self::Action(action);
    Confirmation, text => Self { text, detail: None, button: None };
    Shortcut, key => Self { key, hold_ms: 0 };
}

impl Icon {
    /// One of [`ICONS`].
    pub fn new(name: impl Into<String>) -> Self {
        name.into().into()
    }

    pub fn tone(self, tone: Tone) -> Self {
        Self { tone, ..self }
    }

    /// What it says: its tooltip, read out by a screen reader.
    pub fn label(self, label: impl Into<String>) -> Self {
        Self {
            label: Some(label.into()),
            ..self
        }
    }
}

impl From<Target> for Press {
    fn from(target: Target) -> Self {
        Self::Open(target)
    }
}

impl Target {
    /// A page of the plugin, by its id in gasho-plugin.json `contributes`.
    pub fn page(id: impl Into<String>) -> Self {
        Self::Page(Place {
            id: id.into(),
            params: Vec::new(),
        })
    }

    /// A panel of the plugin, beside what the view shows with.
    pub fn panel(id: impl Into<String>) -> Self {
        Self::Panel(Place {
            id: id.into(),
            params: Vec::new(),
        })
    }

    /// A session panel of the plugin, beside that session.
    pub fn session_panel(machine: impl Into<String>, session_id: impl Into<String>, panel: impl Into<String>) -> Self {
        Self::SessionPanel(SessionPlace {
            session: SessionRef::new(machine, session_id),
            panel: panel.into(),
            params: Vec::new(),
        })
    }

    /// A worktree view of the plugin.
    pub fn worktree_view(machine: impl Into<String>, path: impl Into<String>, view: impl Into<String>) -> Self {
        Self::WorktreeView(WorktreePlace {
            worktree: WorktreeRef::new(machine, path),
            view: view.into(),
            params: Vec::new(),
        })
    }

    pub fn session(machine: impl Into<String>, session_id: impl Into<String>) -> Self {
        Self::Session(SessionRef::new(machine, session_id))
    }

    /// An https or http URL, opened outside Gasho.
    pub fn url(url: impl Into<String>) -> Self {
        Self::Url(url.into())
    }

    /// A screen of Gasho's own: "home", "settings" (this plugin's settings), "plugins".
    pub fn gasho(name: impl Into<String>) -> Self {
        Self::Gasho(name.into())
    }

    /// An argument that the page, the panel or the view is opened with.
    ///
    /// # Panics
    ///
    /// For a session, a URL and a screen of Gasho's own, which take none.
    pub fn param(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        let params = match &mut self {
            Self::Page(p) | Self::Panel(p) => &mut p.params,
            Self::SessionPanel(p) => &mut p.params,
            Self::WorktreeView(p) => &mut p.params,
            Self::Session(_) | Self::Url(_) | Self::Gasho(_) => panic!("{self:?} takes no param"),
        };
        params.push(pair(name, value));
        self
    }
}

impl SessionRef {
    pub fn new(machine: impl Into<String>, session_id: impl Into<String>) -> Self {
        Self {
            machine: machine.into(),
            session_id: session_id.into(),
        }
    }
}

impl WorktreeRef {
    pub fn new(machine: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            machine: machine.into(),
            path: path.into(),
        }
    }
}

impl Confirmation {
    pub fn new(text: impl Into<String>) -> Self {
        text.into().into()
    }

    pub fn detail(self, detail: impl Into<String>) -> Self {
        Self {
            detail: Some(detail.into()),
            ..self
        }
    }

    /// The label of the button that goes on.
    pub fn button(self, label: impl Into<String>) -> Self {
        Self {
            button: Some(label.into()),
            ..self
        }
    }
}

impl Shortcut {
    /// A key: "1", "r", …
    pub fn new(key: impl Into<String>) -> Self {
        key.into().into()
    }

    /// It has to be held for this long.
    pub fn hold(self, time: Duration) -> Self {
        Self {
            hold_ms: u32::try_from(time.as_millis()).unwrap_or(u32::MAX),
            ..self
        }
    }
}

/// Methods that set a field of a record: `name(value) => …` of an option of a text, and flags.
macro_rules! setters {
    ($t:ident { $($(#[$doc:meta])* $f:ident),* } flags { $($(#[$flag_doc:meta])* $flag:ident),* }) => {
        impl $t {
            $($(#[$doc])*
            pub fn $f(self, $f: impl Into<String>) -> Self {
                Self { $f: Some($f.into()), ..self }
            })*

            $($(#[$flag_doc])*
            pub fn $flag(self) -> Self {
                Self { $flag: true, ..self }
            })*
        }
    };
}

impl MenuItem {
    /// `press`: a text is the action that `handle` receives, as of [`Tree::button`].
    pub fn new(label: impl Into<String>, press: impl Into<Press>) -> Self {
        Self {
            label: label.into(),
            press: press.into(),
            icon: None,
            hint: None,
            checked: None,
            danger: false,
            disabled: false,
            confirm: None,
        }
    }

    /// Whether it is on, for one of several to choose from.
    pub fn checked(self, checked: bool) -> Self {
        Self {
            checked: Some(checked),
            ..self
        }
    }

    /// Asks the person before its press.
    pub fn confirm(self, confirm: impl Into<Confirmation>) -> Self {
        Self {
            confirm: Some(confirm.into()),
            ..self
        }
    }
}

setters!(MenuItem {
    icon,
    /// A second line: what it does, or why it is disabled.
    hint
} flags { danger, disabled });

impl From<MenuItem> for MenuEntry {
    fn from(item: MenuItem) -> Self {
        Self::Item(item)
    }
}

impl MenuText {
    /// A line of a menu that is not pressed.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Neutral,
        }
    }

    pub fn tone(self, tone: Tone) -> Self {
        Self { tone, ..self }
    }
}

impl From<MenuText> for MenuEntry {
    fn from(text: MenuText) -> Self {
        Self::Text(text)
    }
}

impl PickerOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            hint: None,
            group: None,
            icon: None,
            image: None,
            color: None,
            checked: false,
            disabled: false,
        }
    }
}

setters!(PickerOption {
    hint,
    /// The options of the same group follow each other, under its name.
    group,
    icon,
    /// A small round picture (what [`Tree::image`] takes).
    image,
    /// A dot of this colour: "#d73a4a".
    color
} flags { checked, disabled });

impl Tab {
    /// A tab without what it shows, for one that is not the tab shown: [`Tab::child`] gives it.
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            badge: None,
            child: None,
        }
    }

    pub fn icon(self, icon: impl Into<Icon>) -> Self {
        Self {
            icon: Some(icon.into()),
            ..self
        }
    }

    pub fn child(self, child: impl Into<NodeId>) -> Self {
        Self {
            child: Some(child.into().0),
            ..self
        }
    }
}

setters!(Tab {
    /// A count or a short word beside its label.
    badge
} flags {});

impl Submit {
    /// A button of a form: `handle` receives `action` with the values of its fields ([`EventValue::Form`]).
    pub fn new(label: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            action: action.into(),
            style: ButtonStyle::Primary,
            icon: None,
            disabled: false,
            confirm: None,
        }
    }

    /// [`ButtonStyle::Primary`] until then.
    pub fn style(self, style: ButtonStyle) -> Self {
        Self { style, ..self }
    }

    /// Asks the person before it is sent.
    pub fn confirm(self, confirm: impl Into<Confirmation>) -> Self {
        Self {
            confirm: Some(confirm.into()),
            ..self
        }
    }
}

setters!(Submit { icon } flags { disabled });

impl SelectOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            hint: None,
            group: None,
            disabled: false,
        }
    }
}

setters!(SelectOption {
    hint,
    /// The options of the same group follow each other, under its name.
    group
} flags { disabled });

impl Column {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            numeric: false,
        }
    }
}

setters!(Column {} flags {
    /// Its cells align to the end.
    numeric
});

impl BoardColumn {
    /// `cards`: nodes of any part, each with a key.
    pub fn new<I: Into<NodeId>>(
        id: impl Into<String>,
        title: impl Into<String>,
        cards: impl IntoIterator<Item = I>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            icon: None,
            hint: None,
            count: None,
            width: None,
            trailing: Vec::new(),
            cards: ids(cards),
        }
    }

    pub fn icon(self, icon: impl Into<Icon>) -> Self {
        Self {
            icon: Some(icon.into()),
            ..self
        }
    }

    /// The number after its title, in place of that of its cards: some are folded away, or one is no card.
    pub fn count(self, count: u32) -> Self {
        Self {
            count: Some(count),
            ..self
        }
    }

    /// How wide it is until the person changes it, in pixels.
    pub fn width(self, pixels: u32) -> Self {
        Self {
            width: Some(pixels),
            ..self
        }
    }

    /// At the end of its title: a menu, a button.
    pub fn trailing<I: Into<NodeId>>(self, trailing: impl IntoIterator<Item = I>) -> Self {
        Self {
            trailing: ids(trailing),
            ..self
        }
    }
}

setters!(BoardColumn {
    /// What the column is for, shown when its title is pointed at.
    hint
} flags {});

/// A ui-event of an action, with no value: a button pressed.
pub fn action(action: impl Into<String>) -> UiEvent {
    UiEvent {
        action: action.into(),
        key: None,
        value: EventValue::None,
    }
}
