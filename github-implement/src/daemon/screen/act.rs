// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the person does on an item's screen that changes something on GitHub, and what leads to it. A change runs in the
//! handler of its press, whose error says why it failed: the app shows it at the part that was pressed or sent, and keeps
//! what was typed or picked there; once that part is gone, it shows it in a message.

use std::collections::BTreeMap;

use gasho_plugin::PluginError;
use gasho_plugin::tree::{EventValue, FieldValue, UiEvent};
use gasho_plugin::view::{Notice, NoticeTone, Screen};
use serde_json::Value;

use super::change::{self, Change, Made, Of, Op, Running, What};
use super::edit::Edit;
use super::labels::NewLabel;
use super::look::Scope;
use super::merged::Asking;
use super::model::Item;
use super::place::Place;
use super::search::{List, Search, Which};
use super::{
    ItemView, branches, checks, conversation, edit, labels, links, merge, merged, people, projects, reads, rows,
    search, state,
};
use crate::gh::WRITE_UNKNOWN;

/// The number of what it puts back follows.
const UNDO: &str = "undo";
/// Messages with a button that puts something back go away by themselves: more of them than ever show.
const UNDOS_MAX: usize = 20;
const ELSEWHERE: &str = "画面が別の番号に変わったので、何も送っていません。";
const OF_ANOTHER: &str = "画面が別の worktree に変わったので、何も消していません。";
const BUSY: &str = "ほかの変更を GitHub に送っています。終わってから、もう一度押してください。";

/// What the app sends by itself as the person types or opens a list.
const BY_ITSELF: [&str; 4] = [edit::TYPED, labels::NEW_TYPED, search::OPEN, search::SEARCH];

/// The event with its action alone, when it is of the item that shows ([`Scope::to`]). Of the one that showed before,
/// nothing is done: the error says so, unless the app sent it by itself (None). A message is of no item: it keeps its own
/// ([`Undos`]).
pub fn of_here(event: UiEvent, place: &Place) -> Result<Option<UiEvent>, PluginError> {
    let (of, action) = event.action.split_once(' ').unwrap_or(("", &event.action));
    if of == place.name() || of.is_empty() && action.starts_with(UNDO) {
        let action = action.to_owned();
        return Ok(Some(UiEvent { action, ..event }));
    }
    let name = action.split(':').next().unwrap_or_default();
    match BY_ITSELF.contains(&name) || matches!(event.value, EventValue::Flag(_)) {
        true => Ok(None),
        false => Err(PluginError::user(ELSEWHERE)),
    }
}

/// What puts back the changes made in a view, by the numbers their messages say.
#[derive(Default)]
pub struct Undos {
    last: u64,
    all: BTreeMap<u64, (Of, Op)>,
}

impl Undos {
    /// The action that does it.
    fn keep(&mut self, of: &Of, op: Op) -> String {
        self.last += 1;
        self.all.insert(self.last, (of.clone(), op));
        if self.all.len() > UNDOS_MAX {
            self.all.pop_first();
        }
        format!("{UNDO}:{}", self.last)
    }
}

/// An event by its parts.
struct Asked<'a> {
    action: &'a str,
    /// What follows the action.
    arg: &'a str,
    value: &'a EventValue,
}

impl<'a> Asked<'a> {
    fn of(event: &'a UiEvent) -> Self {
        let (action, arg) = event.action.split_once(':').unwrap_or((&event.action, ""));
        Self {
            action,
            arg,
            value: &event.value,
        }
    }

    /// What was picked or typed, or what follows the action.
    fn text(&self) -> &'a str {
        match self.value {
            EventValue::Text(text) => text,
            _ => self.arg,
        }
    }

    /// The texts of its form.
    fn fields(&self) -> BTreeMap<&'a str, &'a str> {
        let EventValue::Form(fields) = self.value else {
            return BTreeMap::new();
        };
        let text = |(name, value): &'a (String, FieldValue)| match value {
            FieldValue::Text(text) => Some((name.as_str(), text.as_str())),
            FieldValue::Flag(_) => None,
        };
        fields.iter().filter_map(text).collect()
    }

    fn field(&self, name: &str) -> &'a str {
        self.fields().get(name).copied().unwrap_or_default()
    }

    fn is_checked(&self, name: &str) -> bool {
        let EventValue::Form(fields) = self.value else {
            return false;
        };
        let is_it = |(n, value): &(String, FieldValue)| n == name && *value == FieldValue::Flag(true);
        fields.iter().any(is_it)
    }

    fn is_form(&self) -> bool {
        matches!(self.value, EventValue::Form(_))
    }
}

fn wrong(why: String) -> PluginError {
    PluginError::user(why)
}

/// The change that only the event says. Ok(None): there is nothing to change, or it is none of these.
fn change_of(s: &Scope<'_>, item: &Item, asked: &Asked<'_>) -> Result<Option<Change>, PluginError> {
    let (text, arg) = (asked.text(), asked.arg);
    let number = || links::number_from(asked.field("number"), s.repo()).map_err(wrong);
    let picked = text.parse::<u32>().ok();
    Ok(match asked.action {
        people::ASSIGN => Some(people::assign(s, text, text)),
        people::ASSIGN_ME => {
            let meta = s.page.repo.value.as_deref();
            meta.and_then(|m| m.me.as_ref()).map(|me| people::assign(s, me, me))
        }
        people::UNASSIGN => Some(people::unassign(s, arg)),
        people::ASK | people::ASK_AGAIN => Some(people::ask(s, text)),
        people::TAKE_BACK => Some(people::take_back(s, arg)),
        labels::PICK => match asked.value {
            EventValue::Texts(checked) => labels::pick(s, item, checked),
            _ => None,
        },
        labels::TAKE_OFF => Some(labels::take_off(s, arg)),
        rows::MILESTONE => picked.and_then(|n| rows::change_milestone(s, item, Some(n))),
        rows::NO_MILESTONE => rows::change_milestone(s, item, None),
        projects::ADD => projects::add(s, text),
        projects::TAKE_OUT => projects::take_out(s, arg),
        projects::SET if asked.is_form() => {
            projects::set(s, arg, projects::To::Typed(asked.field("value"))).map_err(wrong)?
        }
        projects::SET => projects::set(s, arg, projects::To::Picked(text)).map_err(wrong)?,
        projects::CLEAR => projects::set(s, arg, projects::To::Nothing).map_err(wrong)?,
        links::LINK => picked.map(|n| links::link(s, n, true)),
        links::UNLINK => picked.map(|n| links::link(s, n, false)),
        links::PARENT => Some(links::set_parent(s, item, number()?)),
        links::NO_PARENT => links::no_parent(s, item),
        links::SUB => Some(links::add_sub(s, item, number()?)),
        links::NO_SUB => links::no_sub(s, item, arg),
        branches::BASE => branches::change_base(s, item, text),
        branches::UPDATE => branches::take_in_base(s, item),
        checks::RERUN => arg.parse().ok().and_then(|run| checks::rerun(s, item, run)),
        conversation::REACT => conversation::react(s, item, arg),
        conversation::DELETE => Some(conversation::delete(s, arg)),
        action => merge::change(s, item, action).or_else(|| state::change(s, item, action, arg)),
    })
}

impl ItemView {
    /// Whether the event was one of these.
    pub(super) async fn act(&self, event: &UiEvent, screen: &Screen) -> Result<bool, PluginError> {
        let asked = Asked::of(event);
        let is_removal = [merged::ASK, merged::NOW, merged::FORCED].contains(&asked.action);
        if is_removal && self.worktree_path().is_none_or(|path| path != asked.arg) {
            return Err(PluginError::user(OF_ANOTHER));
        }
        if [merged::NOW, merged::FORCED].contains(&asked.action) {
            let of = (&*self.instance, &self.context);
            let removal = self.scoped(|s| {
                let item = s.page.item.value.as_deref();
                let removes = |item| merged::remove(s, item, of, asked.arg, asked.action == merged::FORCED);
                item.map(removes).transpose().map(Option::flatten)
            });
            // What shows is of before: it is drawn again.
            let removal = removal.inspect_err(|_| gasho_plugin::invalidate(&self.instance))?;
            if let Some(removal) = removal {
                removal.leave(&self.context, screen).await;
            }
            return Ok(true);
        }
        if self.only_looks(&asked).await {
            return Ok(true);
        }
        let item = self.item();
        let Some((of, item)) = item else {
            return Ok(false);
        };
        let is_free = change::doing(&of.repo, of.number).busy.is_none();
        // A second press of the same, or one from another screen of the item. What a form was sent with has to stay.
        let refused = |what: &Asked<'_>| match what.value {
            EventValue::Form(_) | EventValue::Text(_) | EventValue::Texts(_) => Err(PluginError::user(BUSY)),
            _ => Ok(true),
        };
        let edited =
            What::of(asked.arg).filter(|_| [edit::SAVE, edit::OVERWRITE, conversation::TASK].contains(&asked.action));
        match asked.action {
            _ if edited.is_some() && !is_free => refused(&asked),
            edit::SAVE | edit::OVERWRITE => match edited {
                Some(what) => self.save(&of, &item, &what, &asked, screen).await.map(|()| true),
                None => Ok(false),
            },
            conversation::TASK => match (edited, asked.value) {
                (Some(what), EventValue::Task(pressed)) => {
                    let checked = self.scoped(|s| conversation::check(s, &item, &what, pressed));
                    let (change, text) = match checked {
                        Ok(Some(checked)) => checked,
                        Ok(None) => return Ok(true),
                        Err(e) => return Err(because("チェックを変えられませんでした", e)),
                    };
                    let over = self.scoped(|s| edit::read(s, &item, &what).unwrap_or_default().to_owned());
                    // It shows as pressed while it is being saved.
                    change::saved(&of, &item, &what, &text, &over);
                    let made = self.make(&of, change, screen).await;
                    match made {
                        // Again: what the item was read as while it was being saved may be from before it.
                        Ok(_) => change::saved(&of, &item, &what, &text, &over),
                        Err(_) => change::not_saved(&of),
                    }
                    made.map(|_| true)
                }
                _ => Ok(false),
            },
            UNDO => self.undo(asked.arg, screen).await.map(|()| true),
            edit::COMMENT | labels::MAKE | state::MOVE | state::REVERT if !is_free => refused(&asked),
            edit::COMMENT => {
                let text = asked.field(edit::TEXT);
                // As the button that cannot be pressed.
                if !text.trim().is_empty() {
                    let change = self.scoped(|s| edit::comments(s, text));
                    self.make(&of, change, screen).await?;
                }
                Ok(true)
            }
            labels::MAKE => self.make_label(&of, &asked, screen).await.map(|()| true),
            state::MOVE => {
                let Some(to) = self.looks.borrow_mut().moving.take() else {
                    return Ok(true);
                };
                let change = self.scoped(|s| state::moves(s, &to));
                let made = self.make(&of, change, screen).await;
                let Some(made) = self.or_told(made, screen)? else {
                    return Ok(true);
                };
                let at = serde_json::from_value(made).unwrap_or_default();
                change::made(&of, Made::Moved(to, at));
                Ok(true)
            }
            state::REVERT => {
                let op = self.scoped(|s| state::reverts(s, asked.is_checked("draft")));
                let made = self.send(&of, state::REVERT, &op).await?;
                let at: super::model::MadeAt = serde_json::from_value(made).unwrap_or_default();
                let number = at.number.unwrap_or_default();
                change::made(&of, Made::Reverted(at));
                let done = format!("Revert する Pull request #{number} を作りました");
                screen.notify(&done, Notice::default().tone(NoticeTone::Success));
                Ok(true)
            }
            _ => {
                let Some(change) = self.scoped(|s| change_of(s, &item, &asked))? else {
                    return Ok(false);
                };
                if !is_free {
                    return refused(&asked);
                }
                if asked.action == merge::NOW {
                    self.look(|l| l.merging.answered());
                    let made = self.make(&of, change, screen).await;
                    return self.or_told(made, screen).map(|_| true);
                }
                self.make(&of, change, screen).await?;
                Ok(true)
            }
        }
    }

    /// The item that shows, as it was read last.
    fn item(&self) -> Option<(Of, std::rc::Rc<Item>)> {
        self.scoped(|s| {
            let item = s.page.item.value.clone()?;
            let of = Of {
                repo: s.repo().into(),
                number: item.number,
                kind: item.kind,
            };
            Some((of, item))
        })
    }

    /// What changes nothing on GitHub: a box or a list is opened, or something is typed. Whether it was one of these.
    async fn only_looks(&self, asked: &Asked<'_>) -> bool {
        let (text, arg) = (asked.text(), asked.arg);
        match (asked.action, What::of(arg)) {
            (edit::EDIT | edit::RESTART, Some(what)) => self.edit(what, asked.action == edit::RESTART),
            (edit::CANCEL, Some(what)) => self.look(|l| drop(l.edits.remove(&what))),
            (edit::TYPED, Some(what)) => {
                if let Some(edit) = self.looks.borrow_mut().edits.get_mut(&what) {
                    edit.typed = Some(text.into());
                }
            }
            (search::OPEN | search::SEARCH, _) => match (Which::of(arg), List::of(arg)) {
                (Some(which), _) => self.search(which, asked).await,
                (_, Some(list)) => self.look(|l| l.lists.extend([list])),
                _ => return false,
            },
            (labels::NEW, _) => self.look(|l| l.new_label = Some(NewLabel::new(text))),
            (labels::NEW_TYPED, _) => self.new_label(|new| new.typed(arg, text)),
            (labels::NEW_COLOR, _) => self.new_label(|new| new.color(text)),
            (labels::NOT_NEW, _) => self.look(|l| l.new_label = None),
            (state::REASON, _) => self.look(|l| l.reason = state::reason_of(arg).unwrap_or(l.reason)),
            (state::MOVE_TO, _) => self.look(|l| l.moving = Some(text.into())),
            (state::STAY, _) => self.look(|l| l.moving = None),
            (state::NOTHING, _) => {}
            (merged::ASK, _) => {
                let path = self.worktree_path();
                self.look(|l| Asking::open(&mut l.removing, &self.instance, &path.unwrap_or_default()));
            }
            (merged::NOT, _) => {
                let path = self.worktree_path().unwrap_or_default();
                self.look(|l| Asking::close(&mut l.removing, &path));
            }
            (merged::BRANCH, _) => {
                let is_on = *asked.value == EventValue::Flag(true);
                self.look(|l| l.removing.iter_mut().for_each(|a| a.deletes_branch = is_on));
            }
            (action, _) => {
                let head = self.scoped(|s| s.page.merge.value.as_ref().and_then(|m| m.head_oid.clone()));
                let is_of_merge = self.looks.borrow_mut().merging.does(action, arg, head);
                if is_of_merge {
                    gasho_plugin::invalidate(&self.instance);
                }
                return is_of_merge;
            }
        }
        true
    }

    fn worktree_path(&self) -> Option<String> {
        self.context.get().worktree.as_ref().map(|w| w.path.clone())
    }

    fn new_label(&self, change: impl FnOnce(&mut NewLabel)) {
        self.look(|l| {
            if let Some(new) = &mut l.new_label {
                change(new);
            }
        });
    }

    /// Opens the box of a text: again with what the device has typed for it, unless it is to start from the text as it is
    /// now.
    fn edit(&self, what: What, anew: bool) {
        let place = self.place();
        let drafts = edit::drafts(&place, &self.context.get().drafts);
        let started = drafts.into_iter().find(|(of, _)| *of == what && !anew);
        let edit = self.scoped(|s| {
            let now = edit::now(s, s.page.item.value.as_deref()?, &what)?;
            Some(started.map_or_else(|| Edit::new(now), |(_, started)| Edit::again(now, &started)))
        });
        let Some(edit) = edit else {
            return;
        };
        self.look(|l| {
            if matches!(what, What::Comment(_)) {
                l.edits.retain(|of, _| !matches!(of, What::Comment(_)));
            }
            l.edits.insert(what, edit);
        });
    }

    /// Looks on GitHub for what was typed in a list, or for the first ones as it opens.
    async fn search(&self, which: Which, asked: &Asked<'_>) {
        let opens = asked.action == search::OPEN;
        if opens && which == Which::Labels {
            let has = self.scoped(|s| s.page.item.value.as_deref().map(labels::names_of));
            self.looks.borrow_mut().labels_had = has;
        }
        let typed = if opens { "" } else { asked.text() };
        let search = Search::new(which, typed);
        self.look(|l| l.search = Some(search.clone()));
        let place = self.place();
        let Some((repo, _)) = place.item() else {
            return;
        };
        if let Some(found) = search.read(repo).await {
            self.look(|l| {
                if let Some(now) = &mut l.search {
                    now.answer(&search, found);
                }
            });
        }
    }

    /// Sends a change, and has what it changed read again. One of the item runs at a time. The error says what was not
    /// done, and why.
    async fn send(&self, of: &Of, id: &str, op: &Op) -> Result<Value, PluginError> {
        let running = Running::start(of, id).ok_or_else(|| PluginError::user(BUSY))?;
        let sent = op.send(of).await;
        // Also when it failed: some of it may be done.
        reads::changed(of);
        drop(running);
        sent.map_err(|e| not_done(op, e))
    }

    /// As [`ItemView::look`], after a wait: another item may show by now, and how that is looked at is its own.
    fn look_at(&self, of: &Of, change: impl FnOnce(&mut super::Looks)) {
        if self.shows(of) {
            self.look(change);
        }
    }

    /// Whether the view is still there, and of this item.
    fn shows(&self, of: &Of) -> bool {
        self.place().item() == Some((&of.repo, of.number)) && gasho_plugin::screen_of(&self.instance).is_some()
    }

    /// Makes a change, and says that it was made.
    async fn make(&self, of: &Of, change: Change, screen: &Screen) -> Result<Value, PluginError> {
        let answer = self.send(of, &change.id, &change.op).await?;
        let mut notice = Notice::default().tone(NoticeTone::Success);
        if let Some(undo) = change.undo {
            notice = notice.action("元に戻す", self.undos.borrow_mut().keep(of, undo));
        }
        screen.notify(&change.done, notice);
        Ok(answer)
    }

    /// What came of a change whose button is gone as it is sent. None: it was not made, and a message says why, since an
    /// app drops the error of a button that is gone as it draws the view again. Once the view is closed, the app says it.
    fn or_told(&self, made: Result<Value, PluginError>, screen: &Screen) -> Result<Option<Value>, PluginError> {
        match made {
            Err(PluginError::User(why)) if gasho_plugin::screen_of(&self.instance).is_some() => {
                screen.notify(&why, Notice::default().tone(NoticeTone::Error));
                Ok(None)
            }
            made => made.map(Some),
        }
    }

    /// Saves what was typed in the box of a text over the one GitHub has.
    async fn save(
        &self,
        of: &Of,
        item: &Item,
        what: &What,
        asked: &Asked<'_>,
        screen: &Screen,
    ) -> Result<(), PluginError> {
        let sent = asked.field(edit::TEXT);
        // GitHub may drop the spaces around a title, and one that puts it back would then never find it.
        let text = if *what == What::Title { sent.trim() } else { sent };
        let there = self.scoped(|s| {
            let base = edit::now(s, item, what)?.to_owned();
            let changed = s.looks.edits.get(what)?.changed(&base);
            Some((edit::save(s, what, text, &base), base, changed))
        });
        let Some((change, base, changed)) = there else {
            return Err(PluginError::user("GitHub に、もうありません。"));
        };
        if changed && asked.action == edit::SAVE {
            // It came between the last drawing and the press: the box now says so.
            gasho_plugin::invalidate(&self.instance);
            return Err(PluginError::user(
                "編集を始めたあとに、GitHub で変わりました。保存していません。",
            ));
        }
        if text != base {
            self.make(of, change, screen).await?;
            change::saved(of, item, what, text, &base);
        }
        self.look_at(of, |l| {
            let Some(edit) = l.edits.get_mut(what) else {
                return;
            };
            // What was typed while it was being saved stays in the box, to be saved over the one just saved.
            if edit.typed.as_ref().is_some_and(|typed| typed != sent) {
                edit.from = crate::edit_was::text_hash(text);
            } else {
                l.edits.remove(what);
            }
        });
        Ok(())
    }

    /// Makes a label, and puts it on.
    async fn make_label(&self, of: &Of, asked: &Asked<'_>, screen: &Screen) -> Result<(), PluginError> {
        let made = self.scoped(|s| {
            let made = labels::Made::of(s, &asked.fields())?;
            Ok((made.op(s), made.put_on(s)))
        });
        let (op, put_on) = made.map_err(wrong)?;
        self.send(of, "make-label", &op).await?;
        reads::label_made(&of.repo);
        self.look_at(of, |l| l.new_label = None);
        self.make(of, put_on, screen).await.map(|_| ())
    }

    /// Puts back what a message says was done.
    async fn undo(&self, number: &str, screen: &Screen) -> Result<(), PluginError> {
        let number = number.parse().unwrap_or_default();
        let Some((of, mut op)) = self.undos.borrow_mut().all.remove(&number) else {
            return Ok(());
        };
        let kept = op.clone();
        op.summary += "（取り消し）";
        if change::doing(&of.repo, of.number).busy.is_some() {
            self.undos.borrow_mut().all.insert(number, (of, kept));
            // Its message is gone with the press: another one has the button. An error would drop it.
            let notice = Notice::default().tone(NoticeTone::Error).detail(BUSY);
            screen.notify(
                "元に戻せませんでした",
                notice.action("元に戻す", format!("{UNDO}:{number}")),
            );
            return Ok(());
        }
        let sent = self.send(&of, UNDO, &op).await;
        change::not_saved(&of);
        sent?;
        screen.notify("元に戻しました", Notice::default().tone(NoticeTone::Success));
        Ok(())
    }
}

/// Why `op` was not done. What is not for the person stays an error for the log. Of a change that GitHub may have made,
/// to look there first: a comment sent again would be there twice.
fn not_done(op: &Op, e: PluginError) -> PluginError {
    let summary = &op.summary;
    if e == PluginError::user(WRITE_UNKNOWN) {
        return PluginError::user(format!(
            "「{summary}」ができたか分かりません：{WRITE_UNKNOWN}もう一度行う前に、GitHub の今の内容を確かめてください。"
        ));
    }
    because(&format!("「{summary}」ができませんでした"), e)
}

fn because(what: &str, e: PluginError) -> PluginError {
    match e {
        PluginError::User(why) => PluginError::user(format!("{what}：{why}")),
        internal => internal,
    }
}
