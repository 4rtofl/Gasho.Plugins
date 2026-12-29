// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A text of the item in a box: its title, its body, or a comment of gh's login. What is typed is kept on the person's
//! device by the text it was started from, so that it is there again when the screen is opened, and so that the screen
//! can tell that the text changed on GitHub meanwhile: the person then starts from the new one, or writes over it.

use gasho_plugin::gh::CUT_NOTE;
use gasho_plugin::tree::{ButtonStyle, NodeRef, Submit, SubmitOn, Tone, Tree};
use serde_json::json;

use super::change::{Change, Op, What};
use super::look::Scope;
use super::model::{Comment, CommentMeta, Item};
use super::place::Place;
use crate::edit_was::text_hash;

/// Which text follows, of all of these.
pub const EDIT: &str = "edit";
pub const SAVE: &str = "save";
pub const OVERWRITE: &str = "overwrite";
pub const RESTART: &str = "restart";
pub const CANCEL: &str = "cancel";
pub const TYPED: &str = "typed";
/// The form of a new comment.
pub const COMMENT: &str = "comment";
/// The name of the field in each form.
pub const TEXT: &str = "text";

/// How high the text on GitHub may be, in pixels.
const NOW_HEIGHT: u32 = 240;

impl What {
    fn name(&self) -> String {
        match self {
            Self::Title => "title".into(),
            Self::Body => "body".into(),
            Self::Comment(id) => format!("comment-{id}"),
        }
    }

    pub fn of(name: &str) -> Option<Self> {
        match name {
            "title" => Some(Self::Title),
            "body" => Some(Self::Body),
            name => name.strip_prefix("comment-").map(|id| Self::Comment(id.into())),
        }
    }

    /// The action with which text it is of.
    pub fn act(&self, action: &str) -> String {
        format!("{action}:{}", self.name())
    }

    fn noun(&self) -> &'static str {
        match self {
            Self::Title => "題",
            Self::Body => "本文",
            Self::Comment(_) => "コメント",
        }
    }

    /// The id of the change that saves it.
    fn saving(&self) -> String {
        format!("save-{}", self.name())
    }
}

/// A box that is open.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    /// The hash of GitHub's text when it was opened, which its draft is kept by.
    started: String,
    /// The hash of GitHub's text it goes on from: another one once it was saved from here.
    pub from: String,
    /// What the box was given: the app puts another one in place of what was typed.
    value: String,
    /// What it had when the person last stopped typing.
    pub typed: Option<String>,
    /// Opened by a press, not again with the screen.
    is_new: bool,
}

impl Edit {
    pub fn new(now: &str) -> Self {
        let hash = text_hash(now);
        Self {
            started: hash.clone(),
            from: hash,
            value: now.into(),
            typed: None,
            is_new: true,
        }
    }

    /// One the device has a draft of, started from the text of the hash `started`.
    pub fn again(now: &str, started: &str) -> Self {
        Self {
            started: started.into(),
            from: started.into(),
            is_new: false,
            ..Self::new(now)
        }
    }

    pub fn changed(&self, now: &str) -> bool {
        self.from != text_hash(now)
    }
}

/// The key of a box, up to the hash of the text it was started from.
fn key(place: &Place, what: &What) -> String {
    let (repo, number) = place.item().unwrap_or_default();
    format!("{}:{}#{number}:", what.name(), repo.to_ascii_lowercase())
}

/// The boxes the device has a draft of, each with the hash it was started from, the newest first.
pub fn drafts(place: &Place, keys: &[String]) -> Vec<(What, String)> {
    let of = |key_of: &String| {
        let what = What::of(key_of.split(':').next()?)?;
        let started = key_of.strip_prefix(&key(place, &what))?;
        Some((what, started.to_owned()))
    };
    keys.iter().filter_map(of).collect()
}

fn comment_of<'a>(s: &Scope<'a>, item: &'a Item, id: &str) -> Option<(&'a Comment, &'a CommentMeta)> {
    let meta = s.page.meta.value.as_deref()?.comments.iter().find(|m| m.id == id)?;
    let comment = item.comments.iter().find(|c| c.url.as_deref() == Some(&meta.url))?;
    Some((comment, meta))
}

/// Whether the comment can be written over here: gh's login wrote it, and all of it is here.
pub fn may_edit(c: &Comment, m: &CommentMeta) -> bool {
    m.editable && !c.minimized && !c.body.ends_with(CUT_NOTE)
}

/// The text as the item read last has it. None: it is not there, or cannot be changed.
pub fn read<'a>(s: &Scope<'a>, item: &'a Item, what: &What) -> Option<&'a str> {
    match what {
        What::Title => Some(&item.title),
        What::Body => Some(&item.body),
        What::Comment(id) => {
            let (c, m) = comment_of(s, item, id)?;
            may_edit(c, m).then_some(&*c.body)
        }
    }
}

/// The text on GitHub now, as far as the screen knows.
pub fn now<'a>(s: &Scope<'a>, item: &'a Item, what: &What) -> Option<&'a str> {
    Some(s.doing.text(what, read(s, item, what)?))
}

/// Saves `text` over `base`, which is GitHub's.
pub fn save(s: &Scope<'_>, what: &What, text: &str, base: &str) -> Change {
    let id = s.id();
    let noun = match what {
        What::Comment(_) => "自分のコメント",
        what => what.noun(),
    };
    let op = |to: &str, over: &str, does: &str| over_op(what, to, over, format!("{id} の{noun}を{does}"));
    let change = op(text, base, "変える");
    Change::new(what.saving(), change, format!("{}を変えました", what.noun())).undo(op(base, text, "戻す"))
}

/// The operation that puts `text` in place of `over`.
pub fn over_op(what: &What, text: &str, over: &str, summary: String) -> Op {
    match what {
        What::Title => Op::new("edit", json!({ "title": text, "was": { "title": over } }), summary),
        What::Body => Op::new(
            "edit",
            json!({ "body": text, "was": { "bodyHash": text_hash(over) } }),
            summary,
        ),
        What::Comment(id) => Op::new(
            "comment-edit",
            json!({ "id": id, "body": text, "was": { "bodyHash": text_hash(over) } }),
            summary,
        ),
    }
}

/// The box, with what it can be done with.
pub fn form<'t>(t: &'t Tree, s: &Scope<'_>, item: &Item, what: &What, edit: &Edit) -> NodeRef<'t> {
    let now = now(s, item, what).unwrap_or_default();
    let (noun, changed) = (what.noun(), edit.changed(now));
    s.room.take_text(&edit.value);
    let field = t
        .field(TEXT, noun)
        .value(edit.value.as_str())
        .keep_draft()
        .on_change(s.to(what.act(TYPED)))
        .key(format!("{}{}", key(s.place, what), edit.started));
    let is_title = *what == What::Title;
    let field = if is_title {
        field.max_length(256)
    } else {
        field.multiline()
    };
    let field = field.when(is_title && edit.is_new, NodeRef::autofocus);
    let warning = changed.then(|| {
        let what_changed = match is_title {
            true => format!("題が「{now}」に"),
            false => format!("{noun}が"),
        };
        let words = format!(
            "編集を始めたあとに、GitHub で{what_changed}変わりました。このまま保存すると、その変更は消えます。"
        );
        let warning = t.callout(Tone::Warning, words, [] as [NodeRef<'_>; 0]);
        if is_title {
            return warning;
        }
        s.room.take_text(now);
        let text = t.scroll(t.code(now), Some(NOW_HEIGHT));
        t.column([warning, t.disclosure(format!("GitHub の今の{noun}"), [text])])
    });
    let is_saving = s.doing.busy.as_deref() == Some(&what.saving());
    let waits = s.waits();
    let submit = |label: String, action: &str, disabled: bool| {
        let submit = Submit::new(label, s.to(what.act(action)));
        if disabled { submit.disabled() } else { submit }
    };
    let beside = |submit: Submit| submit.style(ButtonStyle::Secondary);
    let mut submits = vec![
        submit("保存する".into(), SAVE, waits || changed),
        beside(submit("やめる".into(), CANCEL, is_saving)),
    ];
    if changed {
        submits.push(beside(submit(format!("今の{noun}から書き直す"), RESTART, waits)));
        submits.push(beside(submit(format!("自分の{noun}で上書きする"), OVERWRITE, waits)));
    }
    t.form([field].into_iter().chain(warning), submits)
        .when(is_saving, NodeRef::busy)
}

/// The box of a new comment.
pub fn new_comment<'t>(t: &'t Tree, s: &Scope<'_>) -> NodeRef<'t> {
    let number = s.place.number.unwrap_or_default();
    let field = t
        .field(TEXT, "")
        .placeholder("コメントを書く（Markdown。⌘ + Enter で送る）")
        .multiline()
        .keep_draft()
        .key(format!("new-comment:{}#{number}", s.repo().to_ascii_lowercase()));
    let send = Submit::new("コメントする", s.to(COMMENT));
    let is_sending = s.doing.busy.as_deref() == Some(COMMENT);
    let send = if s.waits() && !is_sending {
        send.disabled()
    } else {
        send
    };
    t.form([field], [send])
        .submit_on(SubmitOn::ModEnter)
        .reset()
        .when(is_sending, NodeRef::busy)
}

pub fn comments(s: &Scope<'_>, text: &str) -> Change {
    let op = Op::new("comment", json!({ "body": text }), format!("{} にコメントする", s.id()));
    Change::new(COMMENT, op, "コメントしました")
}
