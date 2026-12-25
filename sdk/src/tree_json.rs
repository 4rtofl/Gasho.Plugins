// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A tree and an event as JSON, in the shape of jco's values that Gasho's protocol carries them in (PluginTree2,
//! PluginUiEvent2): a variant is `{ "tag": <case>, "val": <its value> }`, a record's fields are in camelCase, an enum is
//! its kebab-case string, a tuple is an array, and an option that is none is left out, as a node's hints are when there
//! are none. For tests, and for what compares with what Gasho.Web draws.

use serde_json::{Map, Value, json};

use super::*;

trait Json {
    fn json(&self) -> Value;

    /// As the field of a record: none is left out.
    fn field(&self) -> Option<Value> {
        Some(self.json())
    }
}

macro_rules! plain {
    ($($t:ty),+) => {
        $(impl Json for $t {
            fn json(&self) -> Value {
                json!(self)
            }
        })+
    };
}

plain!(String, bool, u32, u64, f32, f64);

impl<T: Json> Json for Option<T> {
    fn json(&self) -> Value {
        self.as_ref().map_or(Value::Null, Json::json)
    }

    fn field(&self) -> Option<Value> {
        self.as_ref().map(Json::json)
    }
}

impl<T: Json> Json for Vec<T> {
    fn json(&self) -> Value {
        self.iter().map(Json::json).collect()
    }
}

impl<A: Json, B: Json> Json for (A, B) {
    fn json(&self) -> Value {
        Value::Array(vec![self.0.json(), self.1.json()])
    }
}

/// "side_first" as "sideFirst".
fn camel(name: &str) -> String {
    let mut words = name.split('_');
    let mut out = words.next().unwrap_or_default().to_owned();
    for w in words {
        out.push_str(&w[..1].to_uppercase());
        out.push_str(&w[1..]);
    }
    out
}

macro_rules! records {
    ($($t:ident { $($f:ident),+ })+) => {
        $(impl Json for $t {
            fn json(&self) -> Value {
                let mut o = Map::new();
                $(if let Some(v) = self.$f.field() {
                    o.insert(camel(stringify!($f)), v);
                })+
                Value::Object(o)
            }
        })+
    };
}

macro_rules! enums {
    ($($t:ident { $($case:ident $name:literal),+ })+) => {
        $(impl Json for $t {
            fn json(&self) -> Value {
                json!(match self { $($t::$case => $name),+ })
            }
        })+
    };
}

/// The cases with a value, and after `;` those with none.
macro_rules! variants {
    ($($t:ident { $($case:ident $name:literal),+ ; $($unit:ident $unit_name:literal),* })+) => {
        $(impl Json for $t {
            fn json(&self) -> Value {
                match self {
                    $($t::$case(v) => json!({ "tag": $name, "val": v.json() }),)+
                    $($t::$unit => json!({ "tag": $unit_name }),)*
                }
            }
        })+
    };
}

enums! {
    Tone {
        Neutral "neutral", Accent "accent", Success "success", Warning "warning", Danger "danger", Merged "merged"
    }
    ButtonStyle { Primary "primary", Secondary "secondary", Ghost "ghost", Danger "danger" }
    Direction { Column "column", Row "row" }
    Gap { None "none", Small "small", Medium "medium", Large "large" }
    Align { Start "start", Center "center", End "end", Stretch "stretch" }
    SplitNarrow { SideAbove "side-above", SideBelow "side-below", MainOnly "main-only", SideOnly "side-only" }
    TextStyle {
        Normal "normal", Muted "muted", Strong "strong", Small "small", Heading "heading", Mono "mono"
    }
    TimeFormat {
        Relative "relative", Date "date", DateTime "date-time", TimeOfDay "time-of-day", Remaining "remaining",
        Elapsed "elapsed"
    }
    SubmitOn { Button "button", Enter "enter", ModEnter "mod-enter" }
    FieldKind { Text "text", Multiline "multiline", Number "number", Search "search", Date "date" }
}

variants! {
    Target {
        Page "page", Panel "panel", SessionPanel "session-panel", WorktreeView "worktree-view", Session "session",
        Url "url", Gasho "gasho";
    }
    Press { Action "action", Open "open", Copy "copy"; }
    MenuEntry { Item "item", Heading "heading", Text "text"; Divider "divider" }
    FieldValue { Text "text", Flag "flag"; }
    Dropped { Session "session", Worktree "worktree"; }
    EventValue {
        Text "text", Flag "flag", Texts "texts", Task "task", Form "form", Move "move", Drop "drop";
        None "none"
    }
}

records! {
    ViewHeader { title, subtitle, icon, back, actions }
    Icon { name, tone, label }
    SessionRef { machine, session_id }
    WorktreeRef { machine, path }
    Place { id, params }
    SessionPlace { session, panel, params }
    WorktreePlace { worktree, view, params }
    Confirmation { text, detail, button }
    Stack { direction, gap, align, spread, children }
    Split { main, side, side_first, side_width, main_width, narrow }
    ScrollArea { max_height, follow_end, child }
    Section { title, icon, trailing, children }
    Card { tone, press, menu, selected, tooltip, children }
    Text { text, style, tone, max_lines, selectable }
    Markdown { text, images, links, on_task }
    CodeBlock { text, language, max_lines, from_end, tones }
    Image { src, alt, max_width, round, press }
    Badge { label, tone, icon, image, color, tooltip, press, on_remove }
    Time { at, format }
    Progress { label, value, tone }
    Empty { title, body, icon, actions }
    Callout { tone, icon, title, body, children, actions }
    Shortcut { key, hold_ms }
    Button { label, press, style, icon, tooltip, badge, pressed, busy, disabled, confirm, shortcut }
    Link { label, icon, press }
    MenuItem { label, press, icon, hint, checked, danger, disabled, confirm }
    MenuText { text, tone }
    Menu { label, icon, style, tooltip, disabled, entries }
    PickerOption { value, label, hint, group, icon, image, color, checked, disabled }
    Picker {
        label, icon, style, tooltip, disabled, placeholder, options, multiple, on_pick, on_search, on_open, on_create,
        busy, more, error
    }
    Popover { label, icon, style, tooltip, disabled, on_open, stay_open, children }
    Tab { id, label, icon, badge, child }
    Tabs { tabs, selected, on_change }
    Disclosure { summary, icon, image, trailing, open, on_toggle, children }
    Dialog { title, wide, children, actions, on_close }
    Submit { label, action, style, icon, disabled, confirm }
    Form { children, submits, trailing, submit_on, disabled, busy, reset }
    Field {
        name, label, kind, value, placeholder, hint, error, max_length, min, max, disabled, autofocus, keep_draft,
        on_change, on_edit
    }
    SelectOption { value, label, hint, group, disabled }
    Select { name, label, options, value, hint, error, disabled, on_change }
    Checkbox { name, label, checked, switch, hint, disabled, on_change }
    Row { icon, title, wrap, subtitle, meta, trailing, children, press, menu, selected, tooltip }
    Column { label, numeric }
    Table { columns, rows }
    BoardColumn { id, title, icon, hint, count, width, trailing, cards }
    Board { columns, on_move }
    Terminal { session, on_exit }
    MessageInput { session, placeholder, pickers, autofocus, on_sent }
    Group { id, title, subtitle, tooltip, icon, collapsed, children, launch, on_drop }
    WorktreeTab { view, params, label, icon, badge, tooltip }
    TaskChange { index, checked }
    CardMove { card, from_column, to_column, index }
    UiEvent { action, key, value }
}

macro_rules! parts {
    ($($case:ident $name:literal),+ $(,)?) => {
        /// The name of a part's case in WIT ("stack", "message-input", …).
        pub fn tag(part: &Part) -> &'static str {
            match part {
                Part::Divider => "divider",
                $(Part::$case(_) => $name,)+
            }
        }

        impl Json for Part {
            fn json(&self) -> Value {
                match self {
                    Part::Divider => json!({ "tag": "divider" }),
                    $(Part::$case(v) => json!({ "tag": $name, "val": v.json() }),)+
                }
            }
        }
    };
}

parts! {
    Stack "stack", Split "split", Scroll "scroll", Section "section", Card "card", Text "text", Markdown "markdown",
    Code "code", Diff "diff", Image "image", Badge "badge", Icon "icon", Time "time", Progress "progress",
    Empty "empty", Callout "callout", Button "button", Link "link", Menu "menu", Picker "picker", Popover "popover",
    Tabs "tabs", Disclosure "disclosure", Dialog "dialog", Form "form", Field "field", Select "select",
    Checkbox "checkbox", Rows "rows", Row "row", Table "table", Board "board", Terminal "terminal",
    Transcript "transcript", MessageInput "message-input", Group "group", SessionItem "session-item",
    WorktreeItem "worktree-item", WorktreeTab "worktree-tab",
}

impl Json for Node {
    fn json(&self) -> Value {
        let mut o = Map::new();
        o.insert("part".into(), self.part.json());
        if let Some(key) = &self.key {
            o.insert("key".into(), json!(key));
        }
        if !self.hints.is_empty() {
            o.insert("hints".into(), self.hints.json());
        }
        Value::Object(o)
    }
}

/// A tree as JSON (PluginTree2).
pub fn to_json(tree: &WitTree) -> Value {
    let mut o = Map::new();
    o.insert("nodes".into(), tree.nodes.json());
    if let Some(header) = &tree.header {
        o.insert("header".into(), header.json());
    }
    o.insert("fill".into(), json!(tree.fill));
    Value::Object(o)
}

/// A ui-event as JSON.
pub fn event_to_json(event: &UiEvent) -> Value {
    event.json()
}
