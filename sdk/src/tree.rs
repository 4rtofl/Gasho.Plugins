// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A view's tree (WIT parts, revision 1), and a builder for it.
//!
//! WIT has no recursive types, so a tree is a flat list of nodes: the last one is the root, a part names the nodes it
//! holds by their index, only nodes before it, and a node is held at most once. [`Tree`] gives each node it is asked
//! for the next index, and a part takes only nodes made before it, so it cannot point forward. [`Tree::finish`] keeps
//! the nodes the root holds, in the order they were made, with the root last.
//!
//! ```
//! use gasho_plugin::tree::Tree;
//!
//! let t = Tree::new();
//! let text = t.text("何度行っても、1 回行ったときと結果が変わらないこと。").selectable();
//! let retry = t.button("もう一度調べる", "retry").icon("refresh-cw");
//! let copy = t.button("コピー", "copy").icon("copy").ghost();
//! let buttons = t.row([retry, copy]);
//! let root = t.column([text, buttons]);
//! let tree = t.finish(root);
//! assert_eq!(tree.nodes.len(), 5);
//! ```

use std::cell::RefCell;

use serde_json::{Map, Value, json};

pub use crate::bindings::parts::{
    Align, Badge, Board, BoardColumn, Button, ButtonStyle, Callout, CardMove, Checkbox, CodeBlock, Column, Direction,
    Disclosure, Dropped, Empty, EventValue, Field, FieldKind, FieldValue, Form, Gap, Group, Image, Link, Menu,
    MenuItem, MessageInput, Node, Part, Progress, Row, ScrollArea, Section, Select, SelectOption, SessionRef, Stack,
    Tab, Table, Tabs, Text, TextStyle, Time, TimeFormat, Tone, UiEvent, WorktreeRef,
};

/// The tree a view's render gives (WIT parts.tree).
pub type WitTree = crate::bindings::parts::Tree;

/// A node of a [`Tree`] being built: its index, in the order it was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(u32);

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

/// Sets a field of the part when it is of that case: whether it was.
macro_rules! set {
    ($p:expr, $pat:pat => $body:expr) => {
        match $p {
            $pat => {
                $body;
                true
            }
            _ => false,
        }
    };
}

fn ids<I: Into<NodeId>>(children: impl IntoIterator<Item = I>) -> Vec<u32> {
    children.into_iter().map(|c| c.into().0).collect()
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
        nodes.push(Node { part, key: None });
        NodeRef { tree: self, id }
    }

    /// Children side by side, from the top down.
    pub fn column<I: Into<NodeId>>(&self, children: impl IntoIterator<Item = I>) -> NodeRef<'_> {
        self.stack(Direction::Column, Gap::Medium, children)
    }

    /// Children side by side, from the start to the end.
    pub fn row<I: Into<NodeId>>(&self, children: impl IntoIterator<Item = I>) -> NodeRef<'_> {
        self.stack(Direction::Row, Gap::Small, children)
    }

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

    /// Scrolls past `max_height` pixels.
    pub fn scroll(&self, child: impl Into<NodeId>, max_height: Option<u32>) -> NodeRef<'_> {
        self.part(Part::Scroll(ScrollArea {
            max_height,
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
            trailing: Vec::new(),
            children: ids(children),
        }))
    }

    pub fn divider(&self) -> NodeRef<'_> {
        self.part(Part::Divider)
    }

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
        self.part(Part::Markdown(markdown.into()))
    }

    pub fn code(&self, text: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Code(CodeBlock {
            text: text.into(),
            language: None,
            max_lines: None,
        }))
    }

    /// A unified diff.
    pub fn diff(&self, diff: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Diff(diff.into()))
    }

    pub fn image(&self, src: impl Into<String>, alt: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Image(Image {
            src: src.into(),
            alt: alt.into(),
            max_width: None,
        }))
    }

    pub fn badge(&self, label: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Badge(Badge {
            label: label.into(),
            tone: Tone::Neutral,
            icon: None,
        }))
    }

    /// One of Gasho's icons, by name.
    pub fn icon(&self, name: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Icon(name.into()))
    }

    /// A time, in milliseconds since the Unix epoch.
    pub fn time(&self, at: u64, format: TimeFormat) -> NodeRef<'_> {
        self.part(Part::Time(Time { at, format }))
    }

    /// A spinner with a label.
    pub fn progress(&self, label: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Progress(Progress {
            label: Some(label.into()),
            value: None,
        }))
    }

    pub fn empty(&self, title: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Empty(Empty {
            title: title.into(),
            body: None,
            action: None,
        }))
    }

    pub fn callout<I: Into<NodeId>>(
        &self,
        tone: Tone,
        body: impl Into<String>,
        actions: impl IntoIterator<Item = I>,
    ) -> NodeRef<'_> {
        self.part(Part::Callout(Callout {
            tone,
            title: None,
            body: body.into(),
            actions: ids(actions),
        }))
    }

    /// A button: `handle` receives `action` when it is pressed. A secondary one: [`NodeRef::primary`],
    /// [`NodeRef::ghost`] and [`NodeRef::danger`] change that.
    pub fn button(&self, label: impl Into<String>, action: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Button(Button {
            label: label.into(),
            action: action.into(),
            style: ButtonStyle::Secondary,
            icon: None,
            disabled: false,
            confirm: None,
        }))
    }

    /// An https link, opened outside Gasho.
    pub fn link(&self, label: impl Into<String>, url: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Link(Link {
            label: label.into(),
            url: url.into(),
        }))
    }

    pub fn disclosure<I: Into<NodeId>>(
        &self,
        summary: impl Into<String>,
        children: impl IntoIterator<Item = I>,
    ) -> NodeRef<'_> {
        self.part(Part::Disclosure(Disclosure {
            summary: summary.into(),
            open: false,
            children: ids(children),
        }))
    }

    /// A list of [`Tree::item`]s.
    pub fn rows<I: Into<NodeId>>(&self, rows: impl IntoIterator<Item = I>) -> NodeRef<'_> {
        self.part(Part::Rows(ids(rows)))
    }

    /// A row of a list ([`Tree::rows`]).
    pub fn item(&self, title: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::Row(Row {
            title: title.into(),
            subtitle: None,
            icon: None,
            trailing: Vec::new(),
            action: None,
            selected: false,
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
            icon: None,
            collapsed: false,
            children: ids(children),
            on_drop: None,
        }))
    }

    /// A session in the sidebar's lists, as Gasho draws its row.
    pub fn session_item(&self, machine: impl Into<String>, session_id: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::SessionItem(SessionRef {
            machine: machine.into(),
            session_id: session_id.into(),
        }))
    }

    /// A worktree in the sidebar's lists, as Gasho draws its row.
    pub fn worktree_item(&self, machine: impl Into<String>, path: impl Into<String>) -> NodeRef<'_> {
        self.part(Part::WorktreeItem(WorktreeRef {
            machine: machine.into(),
            path: path.into(),
        }))
    }

    /// The WIT tree of the nodes `root` holds, and of `root`, last: in the order they were made, so that each node
    /// names only nodes before it. Nodes `root` does not hold are left out.
    ///
    /// # Panics
    ///
    /// When a node is held twice: an app would draw it in two places.
    /// The builder is empty after it, for another tree.
    pub fn finish(&self, root: impl Into<NodeId>) -> WitTree {
        let root = root.into().0 as usize;
        let mut nodes = std::mem::take(&mut *self.nodes.borrow_mut());
        assert!(root < nodes.len(), "the root is not a node of this tree");
        nodes.truncate(root + 1);
        let mut held = vec![false; nodes.len()];
        held[root] = true;
        // Children come before the node that holds them: from the root down, each node's own are marked.
        for i in (0..=root).rev() {
            if !held[i] {
                continue;
            }
            for child in children(&nodes[i].part) {
                assert!(!held[child as usize], "node {child} is held twice");
                held[child as usize] = true;
            }
        }
        let mut new_index = vec![u32::MAX; nodes.len()];
        let mut next = 0;
        for (i, h) in held.iter().enumerate() {
            if *h {
                new_index[i] = next;
                next += 1;
            }
        }
        let nodes = nodes
            .into_iter()
            .zip(held)
            .filter_map(|(mut node, h)| {
                h.then(|| {
                    for child in children_mut(&mut node.part) {
                        *child = new_index[*child as usize];
                    }
                    node
                })
            })
            .collect();
        WitTree { nodes }
    }
}

/// The nodes a part holds, in its order.
pub fn children(part: &Part) -> Vec<u32> {
    let mut part = part.clone();
    children_mut(&mut part).into_iter().map(|c| *c).collect()
}

fn children_mut(part: &mut Part) -> Vec<&mut u32> {
    match part {
        Part::Stack(s) => s.children.iter_mut().collect(),
        Part::Scroll(s) => vec![&mut s.child],
        Part::Section(s) => s.trailing.iter_mut().chain(s.children.iter_mut()).collect(),
        Part::Empty(e) => e.action.iter_mut().collect(),
        Part::Callout(c) => c.actions.iter_mut().collect(),
        Part::Tabs(t) => t.tabs.iter_mut().map(|t| &mut t.child).collect(),
        Part::Disclosure(d) => d.children.iter_mut().collect(),
        Part::Form(f) => f.children.iter_mut().collect(),
        Part::Rows(r) => r.iter_mut().collect(),
        Part::Row(r) => r.trailing.iter_mut().collect(),
        Part::Table(t) => t.rows.iter_mut().flatten().collect(),
        Part::Board(b) => b.columns.iter_mut().flat_map(|c| c.cards.iter_mut()).collect(),
        Part::Group(g) => g.children.iter_mut().collect(),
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
        | Part::Field(_)
        | Part::Select(_)
        | Part::Checkbox(_)
        | Part::Terminal(_)
        | Part::Transcript(_)
        | Part::MessageInput(_)
        | Part::SessionItem(_)
        | Part::WorktreeItem(_) => Vec::new(),
    }
}

impl<'t> NodeRef<'t> {
    /// Its index.
    pub fn id(self) -> NodeId {
        self.id
    }

    fn edit(self, what: &str, f: impl FnOnce(&mut Part) -> bool) -> Self {
        let mut nodes = self.tree.nodes.borrow_mut();
        let part = &mut nodes[self.id.0 as usize].part;
        assert!(f(part), "{what} is not for {}", kind(part));
        drop(nodes);
        self
    }

    /// Keeps what the person typed, whether it is open and where it scrolled, across renders; events from it carry it.
    pub fn key(self, key: impl Into<String>) -> Self {
        self.tree.nodes.borrow_mut()[self.id.0 as usize].key = Some(key.into());
        self
    }

    /// A text the person can select and copy.
    pub fn selectable(self) -> Self {
        self.edit("selectable", |p| set!(p, Part::Text(t) => t.selectable = true))
    }

    /// The style of a text.
    pub fn style(self, style: TextStyle) -> Self {
        self.edit("style", |p| set!(p, Part::Text(t) => t.style = style))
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

    /// The tone of a text or a badge.
    pub fn tone(self, tone: Tone) -> Self {
        self.edit("tone", |p| match p {
            Part::Text(t) => {
                t.tone = tone;
                true
            }
            Part::Badge(b) => {
                b.tone = tone;
                true
            }
            _ => false,
        })
    }

    /// The lines of a text or a code block shown before the rest is cut or folds.
    pub fn max_lines(self, lines: u32) -> Self {
        self.edit("max_lines", |p| match p {
            Part::Text(t) => {
                t.max_lines = Some(lines);
                true
            }
            Part::Code(c) => {
                c.max_lines = Some(lines);
                true
            }
            _ => false,
        })
    }

    /// The language of a code block ("rust", "ts", …).
    pub fn language(self, language: impl Into<String>) -> Self {
        self.edit(
            "language",
            |p| set!(p, Part::Code(c) => c.language = Some(language.into())),
        )
    }

    /// The icon of a button, a badge or a row of a list.
    pub fn icon(self, icon: impl Into<String>) -> Self {
        let icon = Some(icon.into());
        self.edit("icon", |p| match p {
            Part::Button(b) => {
                b.icon = icon;
                true
            }
            Part::Badge(b) => {
                b.icon = icon;
                true
            }
            Part::Row(r) => {
                r.icon = icon;
                true
            }
            _ => false,
        })
    }

    fn button_style(self, style: ButtonStyle) -> Self {
        self.edit("a button's style", |p| set!(p, Part::Button(b) => b.style = style))
    }

    pub fn primary(self) -> Self {
        self.button_style(ButtonStyle::Primary)
    }

    pub fn secondary(self) -> Self {
        self.button_style(ButtonStyle::Secondary)
    }

    pub fn ghost(self) -> Self {
        self.button_style(ButtonStyle::Ghost)
    }

    pub fn danger(self) -> Self {
        self.button_style(ButtonStyle::Danger)
    }

    /// A button that cannot be pressed.
    pub fn disabled(self) -> Self {
        self.edit("disabled", |p| set!(p, Part::Button(b) => b.disabled = true))
    }

    /// Asks the person with this text before a button's action.
    pub fn confirm(self, text: impl Into<String>) -> Self {
        self.edit("confirm", |p| set!(p, Part::Button(b) => b.confirm = Some(text.into())))
    }

    /// The space between a stack's children.
    pub fn gap(self, gap: Gap) -> Self {
        self.edit("gap", |p| set!(p, Part::Stack(s) => s.gap = gap))
    }

    /// How a stack's children align across it.
    pub fn align(self, align: Align) -> Self {
        self.edit("align", |p| set!(p, Part::Stack(s) => s.align = align))
    }

    /// A stack's children take its whole length, with the space between them.
    pub fn spread(self) -> Self {
        self.edit("spread", |p| set!(p, Part::Stack(s) => s.spread = true))
    }

    /// A disclosure open at first.
    pub fn open(self) -> Self {
        self.edit("open", |p| set!(p, Part::Disclosure(d) => d.open = true))
    }

    /// The body of an empty state.
    pub fn body(self, body: impl Into<String>) -> Self {
        self.edit("body", |p| set!(p, Part::Empty(e) => e.body = Some(body.into())))
    }

    /// The title of a callout.
    pub fn title(self, title: impl Into<String>) -> Self {
        self.edit("title", |p| set!(p, Part::Callout(c) => c.title = Some(title.into())))
    }

    /// The second line of a row of a list.
    pub fn subtitle(self, subtitle: impl Into<String>) -> Self {
        self.edit(
            "subtitle",
            |p| set!(p, Part::Row(r) => r.subtitle = Some(subtitle.into())),
        )
    }

    /// What `handle` receives when the person presses a row of a list.
    pub fn action(self, action: impl Into<String>) -> Self {
        self.edit("action", |p| set!(p, Part::Row(r) => r.action = Some(action.into())))
    }
}

fn kind(part: &Part) -> &'static str {
    tag(part)
}

/// The name of a part's case in WIT ("stack", "message-input", …).
pub fn tag(part: &Part) -> &'static str {
    match part {
        Part::Stack(_) => "stack",
        Part::Scroll(_) => "scroll",
        Part::Section(_) => "section",
        Part::Divider => "divider",
        Part::Text(_) => "text",
        Part::Markdown(_) => "markdown",
        Part::Code(_) => "code",
        Part::Diff(_) => "diff",
        Part::Image(_) => "image",
        Part::Badge(_) => "badge",
        Part::Icon(_) => "icon",
        Part::Time(_) => "time",
        Part::Progress(_) => "progress",
        Part::Empty(_) => "empty",
        Part::Callout(_) => "callout",
        Part::Button(_) => "button",
        Part::Link(_) => "link",
        Part::Menu(_) => "menu",
        Part::Tabs(_) => "tabs",
        Part::Disclosure(_) => "disclosure",
        Part::Form(_) => "form",
        Part::Field(_) => "field",
        Part::Select(_) => "select",
        Part::Checkbox(_) => "checkbox",
        Part::Rows(_) => "rows",
        Part::Row(_) => "row",
        Part::Table(_) => "table",
        Part::Board(_) => "board",
        Part::Terminal(_) => "terminal",
        Part::Transcript(_) => "transcript",
        Part::MessageInput(_) => "message-input",
        Part::Group(_) => "group",
        Part::SessionItem(_) => "session-item",
        Part::WorktreeItem(_) => "worktree-item",
    }
}

/// A JSON object of the fields given, without those that are None (an option left out, as jco does).
fn object(fields: impl IntoIterator<Item = (&'static str, Option<Value>)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .filter_map(|(k, v)| v.map(|v| (k.to_owned(), v)))
            .collect::<Map<_, _>>(),
    )
}

fn some(v: impl Into<Value>) -> Option<Value> {
    Some(v.into())
}

fn opt<T: Into<Value> + Clone>(v: &Option<T>) -> Option<Value> {
    v.clone().map(Into::into)
}

fn variant(tag: &str, val: Option<Value>) -> Value {
    object([("tag", some(tag)), ("val", val)])
}

fn tone(t: Tone) -> &'static str {
    match t {
        Tone::Neutral => "neutral",
        Tone::Accent => "accent",
        Tone::Success => "success",
        Tone::Warning => "warning",
        Tone::Danger => "danger",
    }
}

fn session_ref(s: &SessionRef) -> Value {
    json!({ "machine": s.machine, "sessionId": s.session_id })
}

fn worktree_ref(w: &WorktreeRef) -> Value {
    json!({ "machine": w.machine, "path": w.path })
}

fn part_json(part: &Part) -> Value {
    let val = match part {
        Part::Stack(s) => some(json!({
            "direction": match s.direction { Direction::Column => "column", Direction::Row => "row" },
            "gap": match s.gap { Gap::None => "none", Gap::Small => "small", Gap::Medium => "medium", Gap::Large => "large" },
            "align": match s.align { Align::Start => "start", Align::Center => "center", Align::End => "end", Align::Stretch => "stretch" },
            "spread": s.spread,
            "children": s.children,
        })),
        Part::Scroll(s) => some(object([("maxHeight", opt(&s.max_height)), ("child", some(s.child))])),
        Part::Section(s) => some(json!({ "title": s.title, "trailing": s.trailing, "children": s.children })),
        Part::Divider => None,
        Part::Text(t) => some(object([
            ("text", some(t.text.clone())),
            (
                "style",
                some(match t.style {
                    TextStyle::Normal => "normal",
                    TextStyle::Muted => "muted",
                    TextStyle::Strong => "strong",
                    TextStyle::Small => "small",
                    TextStyle::Heading => "heading",
                }),
            ),
            ("tone", some(tone(t.tone))),
            ("maxLines", opt(&t.max_lines)),
            ("selectable", some(t.selectable)),
        ])),
        Part::Markdown(s) | Part::Diff(s) | Part::Icon(s) => some(s.clone()),
        Part::Code(c) => some(object([
            ("text", some(c.text.clone())),
            ("language", opt(&c.language)),
            ("maxLines", opt(&c.max_lines)),
        ])),
        Part::Image(i) => some(object([
            ("src", some(i.src.clone())),
            ("alt", some(i.alt.clone())),
            ("maxWidth", opt(&i.max_width)),
        ])),
        Part::Badge(b) => some(object([
            ("label", some(b.label.clone())),
            ("tone", some(tone(b.tone))),
            ("icon", opt(&b.icon)),
        ])),
        Part::Time(t) => some(json!({
            "at": t.at,
            "format": match t.format {
                TimeFormat::Relative => "relative",
                TimeFormat::Date => "date",
                TimeFormat::DateTime => "date-time",
                TimeFormat::TimeOfDay => "time-of-day",
            },
        })),
        Part::Progress(p) => some(object([("label", opt(&p.label)), ("value", p.value.map(|v| json!(v)))])),
        Part::Empty(e) => some(object([
            ("title", some(e.title.clone())),
            ("body", opt(&e.body)),
            ("action", opt(&e.action)),
        ])),
        Part::Callout(c) => some(object([
            ("tone", some(tone(c.tone))),
            ("title", opt(&c.title)),
            ("body", some(c.body.clone())),
            ("actions", some(c.actions.clone())),
        ])),
        Part::Button(b) => some(object([
            ("label", some(b.label.clone())),
            ("action", some(b.action.clone())),
            (
                "style",
                some(match b.style {
                    ButtonStyle::Primary => "primary",
                    ButtonStyle::Secondary => "secondary",
                    ButtonStyle::Ghost => "ghost",
                    ButtonStyle::Danger => "danger",
                }),
            ),
            ("icon", opt(&b.icon)),
            ("disabled", some(b.disabled)),
            ("confirm", opt(&b.confirm)),
        ])),
        Part::Link(l) => some(json!({ "label": l.label, "url": l.url })),
        Part::Menu(m) => some(object([
            ("label", some(m.label.clone())),
            ("icon", opt(&m.icon)),
            (
                "items",
                some(
                    m.items
                        .iter()
                        .map(|i| {
                            object([
                                ("label", some(i.label.clone())),
                                ("action", some(i.action.clone())),
                                ("icon", opt(&i.icon)),
                                ("danger", some(i.danger)),
                                ("disabled", some(i.disabled)),
                            ])
                        })
                        .collect::<Vec<_>>(),
                ),
            ),
        ])),
        Part::Tabs(t) => some(object([
            (
                "tabs",
                some(
                    t.tabs
                        .iter()
                        .map(|tab| {
                            object([
                                ("id", some(tab.id.clone())),
                                ("label", some(tab.label.clone())),
                                ("badge", opt(&tab.badge)),
                                ("child", some(tab.child)),
                            ])
                        })
                        .collect::<Vec<_>>(),
                ),
            ),
            ("selected", some(t.selected.clone())),
            ("onChange", opt(&t.on_change)),
        ])),
        Part::Disclosure(d) => some(json!({ "summary": d.summary, "open": d.open, "children": d.children })),
        Part::Form(f) => some(json!({ "action": f.action, "submitLabel": f.submit_label, "children": f.children })),
        Part::Field(f) => some(object([
            ("name", some(f.name.clone())),
            ("label", some(f.label.clone())),
            (
                "kind",
                some(match f.kind {
                    FieldKind::Text => "text",
                    FieldKind::Multiline => "multiline",
                    FieldKind::Number => "number",
                    FieldKind::Search => "search",
                }),
            ),
            ("value", some(f.value.clone())),
            ("placeholder", opt(&f.placeholder)),
            ("onChange", opt(&f.on_change)),
        ])),
        Part::Select(s) => some(object([
            ("name", some(s.name.clone())),
            ("label", some(s.label.clone())),
            (
                "options",
                some(
                    s.options
                        .iter()
                        .map(|o| json!({ "value": o.value, "label": o.label }))
                        .collect::<Vec<_>>(),
                ),
            ),
            ("value", some(s.value.clone())),
            ("onChange", opt(&s.on_change)),
        ])),
        Part::Checkbox(c) => some(object([
            ("name", some(c.name.clone())),
            ("label", some(c.label.clone())),
            ("checked", some(c.checked)),
            ("switch", some(c.switch)),
            ("onChange", opt(&c.on_change)),
        ])),
        Part::Rows(r) => some(json!(r)),
        Part::Row(r) => some(object([
            ("title", some(r.title.clone())),
            ("subtitle", opt(&r.subtitle)),
            ("icon", opt(&r.icon)),
            ("trailing", some(r.trailing.clone())),
            ("action", opt(&r.action)),
            ("selected", some(r.selected)),
        ])),
        Part::Table(t) => some(json!({
            "columns": t.columns.iter().map(|c| json!({ "label": c.label, "numeric": c.numeric })).collect::<Vec<_>>(),
            "rows": t.rows,
        })),
        Part::Board(b) => some(object([
            (
                "columns",
                some(
                    b.columns
                        .iter()
                        .map(|c| json!({ "id": c.id, "title": c.title, "cards": c.cards }))
                        .collect::<Vec<_>>(),
                ),
            ),
            ("onMove", opt(&b.on_move)),
        ])),
        Part::Terminal(s) | Part::Transcript(s) | Part::SessionItem(s) => some(session_ref(s)),
        Part::MessageInput(m) => some(object([
            ("session", some(session_ref(&m.session))),
            ("placeholder", opt(&m.placeholder)),
        ])),
        Part::Group(g) => some(object([
            ("id", some(g.id.clone())),
            ("title", some(g.title.clone())),
            ("icon", opt(&g.icon)),
            ("collapsed", some(g.collapsed)),
            ("children", some(g.children.clone())),
            ("onDrop", opt(&g.on_drop)),
        ])),
        Part::WorktreeItem(w) => some(worktree_ref(w)),
    };
    variant(tag(part), val)
}

/// A tree as JSON, in the shape of jco's values that Gasho's protocol carries it in (PluginTree): a variant is
/// `{ "tag": <case>, "val": <its value> }`, a record's fields are in camelCase, an enum is its kebab-case string, and an
/// option that is none is left out. For tests, and for what compares with what Gasho.Web draws.
pub fn to_json(tree: &WitTree) -> Value {
    json!({
        "nodes": tree.nodes.iter().map(|n| object([("part", some(part_json(&n.part))), ("key", opt(&n.key))])).collect::<Vec<_>>(),
    })
}

/// A ui-event as JSON, in the shape of jco's values (PluginUiEvent).
pub fn event_to_json(event: &UiEvent) -> Value {
    let field = |v: &FieldValue| match v {
        FieldValue::Text(t) => variant("text", some(t.clone())),
        FieldValue::Flag(f) => variant("flag", some(*f)),
    };
    let value = match &event.value {
        EventValue::None => variant("none", None),
        EventValue::Text(t) => variant("text", some(t.clone())),
        EventValue::Flag(f) => variant("flag", some(*f)),
        EventValue::Form(fields) => variant(
            "form",
            some(fields.iter().map(|(k, v)| json!([k, field(v)])).collect::<Vec<_>>()),
        ),
        EventValue::Move(m) => variant(
            "move",
            some(json!({ "card": m.card, "fromColumn": m.from_column, "toColumn": m.to_column, "index": m.index })),
        ),
        EventValue::Drop(Dropped::Session(s)) => variant("drop", some(variant("session", some(session_ref(s))))),
        EventValue::Drop(Dropped::Worktree(w)) => variant("drop", some(variant("worktree", some(worktree_ref(w))))),
    };
    object([
        ("action", some(event.action.clone())),
        ("key", opt(&event.key)),
        ("value", some(value)),
    ])
}

/// A ui-event of an action, with no value: a button pressed.
pub fn action(action: impl Into<String>) -> UiEvent {
    UiEvent {
        action: action.into(),
        key: None,
        value: EventValue::None,
    }
}
