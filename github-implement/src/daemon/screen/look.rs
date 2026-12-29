// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the parts of an item's screen share: how GitHub shows an issue or a pull request in its state, people, times,
//! and the Markdown of a body.

use std::cell::Cell;
use std::collections::BTreeSet;

use gasho_plugin::gh::parts::{self, Look, Post};
use gasho_plugin::gh::{CloseReason, State, cut};
use gasho_plugin::js;
use gasho_plugin::tree::{NodeRef, Target, TimeFormat, Tree};
use gasho_plugin::view::Worktree;

use super::Looks;
use super::change::Doing;
use super::model::Summary;
use super::place::{Place, is_same_repo};
use super::reads::Page;
use super::refs::{Named, replace_refs};
use crate::gh::Kind;

/// A title beside others in a line, in characters: the tooltip has the whole one.
const TITLE_MAX: usize = 24;
/// How many of the numbers in one text open here: anyone may write thousands of them, each of which is a link of the
/// tree. The others go to GitHub.
const LINKS_MAX: usize = 100;
/// About what a link has in the tree besides its addresses, in bytes.
const LINK_BYTES: usize = 200;

/// The parts and the bytes of text that the tree of a screen still takes: Gasho shows none of more than 10,000 parts, or
/// of more than 4 MiB as JSON.
pub struct Room(Cell<usize>);

/// What is drawn once there is no room is small: the rest of an entry, and what is around the conversation.
const PARTS_MAX: usize = 8_000;
const TEXT_MAX: usize = 2 * 1024 * 1024;

impl Default for Room {
    fn default() -> Self {
        Self(Cell::new(TEXT_MAX))
    }
}

impl Room {
    pub fn is_left(&self, t: &Tree) -> bool {
        self.0.get() > 0 && t.len() < PARTS_MAX
    }

    /// So many bytes of JSON are in it.
    pub fn take(&self, bytes: usize) {
        self.0.set(self.0.get().saturating_sub(bytes));
    }

    /// `text` is in it.
    pub fn take_text(&self, text: &str) {
        let escaped = |b: u8| match b {
            b'"' | b'\\' | b'\n' | b'\r' | b'\t' => 1,
            // \u0001
            0..=0x1f => 5,
            _ => 0,
        };
        self.take(text.len() + text.bytes().map(escaped).sum::<usize>());
    }
}

/// What the parts of a screen are drawn from.
pub struct Scope<'a> {
    pub place: &'a Place,
    pub page: &'a Page,
    /// The worktree's own issues and pull requests, which its tabs show.
    pub tabs: &'a [Summary],
    /// The one the screen is in.
    pub worktree: Option<&'a Worktree>,
    /// What was changed from here, and is being.
    pub doing: &'a Doing,
    /// How the person looks at it.
    pub looks: &'a Looks,
    pub room: Room,
}

impl<'a> Scope<'a> {
    /// owner/name of the item.
    pub fn repo(&self) -> &'a str {
        self.place.repo.as_deref().unwrap_or_default()
    }

    /// "#17", or "owner/name#17" of a repository that is not the worktree's, as the changes of the item say it: the
    /// operations log has nothing else to tell whose it is.
    pub fn id(&self) -> String {
        let number = self.place.number.unwrap_or_default();
        let is_own = |own: &String| is_same_repo(own, self.repo());
        match self.place.home.repo.as_ref().is_some_and(is_own) {
            true => format!("#{number}"),
            false => format!("{}#{number}", self.repo()),
        }
    }

    /// The action as the parts of the screen have it, with the item it is of before it. The view stays as another item
    /// comes to it, and a press of what was drawn before may come after that: it says of which item it was. An app also
    /// leaves the question of a button open for as long as a button of the same action shows.
    pub fn to(&self, action: impl AsRef<str>) -> String {
        format!("{} {}", self.place.name(), action.as_ref())
    }

    /// Something of the item is being changed: nothing else is, until that is done.
    pub fn waits(&self) -> bool {
        self.doing.busy.is_some()
    }

    /// `button` of the change `id`: it shows that it runs, and cannot be pressed while another one does.
    pub fn runs<'t>(&self, button: NodeRef<'t>, id: &str) -> NodeRef<'t> {
        match self.doing.busy.as_deref() {
            Some(busy) if busy == id => button.busy(),
            Some(_) => button.disabled(),
            None => button,
        }
    }

    /// `opens`, a button that opens `form` in a box, which makes the change `id`. The box is not disabled while its own
    /// change runs: an app closes one that is, and why the change failed shows in the box alone.
    pub fn sends_from<'t>(
        &self,
        opens: impl FnOnce(NodeRef<'t>) -> NodeRef<'t>,
        form: NodeRef<'t>,
        id: &str,
    ) -> NodeRef<'t> {
        let is_other = self.doing.busy.as_deref().is_some_and(|busy| busy != id);
        opens(self.runs(form, id)).when(is_other, NodeRef::disabled)
    }

    /// The words of a button of the change `id`: `doing` while it runs.
    pub fn or_doing<'w>(&self, label: &'w str, doing: &'w str, id: &str) -> &'w str {
        if self.doing.busy.as_deref() == Some(id) {
            doing
        } else {
            label
        }
    }

    /// A button that makes the change `id`.
    pub fn does<'t>(&self, t: &'t Tree, label: &str, doing: &str, action: &str, id: &str) -> NodeRef<'t> {
        self.runs(t.button(self.or_doing(label, doing, id), self.to(action)), id)
    }

    pub fn avatar(&self, login: Option<&str>) -> Option<&'a str> {
        let meta = self.page.meta.value.as_deref()?;
        meta.avatars.get(login?).map(String::as_str)
    }

    /// The kind of a number of `repo`, when a tab of the worktree shows it.
    fn kind_of(&self, repo: &str, number: u32) -> Option<Kind> {
        let own = self.place.home.repo.as_deref();
        let is_own = own.is_some_and(|own| is_same_repo(own, repo));
        let tab = self.tabs.iter().find(|i| i.number == number)?;
        is_own.then_some(tab.kind)
    }

    /// What someone wrote, with what its numbers of issues and pull requests open here, and its commits on GitHub.
    pub fn text(&self, body: &str) -> Text {
        let mut links: Vec<(String, Target)> = Vec::new();
        let mut found = BTreeSet::new();
        let body = replace_refs(body, |r| {
            let repo = r.repo.unwrap_or(self.repo());
            let url = match r.named {
                Named::Commit(sha) => format!("https://github.com/{repo}/commit/{sha}"),
                Named::Number(number) => {
                    let page = format!("https://github.com/{repo}/issues/{number}");
                    // Not the address alone: one written out in the text goes to GitHub, as it says.
                    let url = format!("{page}#ref");
                    if found.contains(&url) {
                        url
                    } else if links.len() < LINKS_MAX {
                        let target = self.place.home.target(repo, self.kind_of(repo, number), number);
                        links.push((url.clone(), target));
                        found.insert(url.clone());
                        url
                    } else {
                        page
                    }
                }
            };
            Some(format!("[{}]({url})", r.text))
        });
        self.room.take_text(&body);
        let home = &self.place.home;
        let each = LINK_BYTES + home.machine.len() + home.path.len();
        self.room.take(links.iter().map(|(url, _)| each + 2 * url.len()).sum());
        Text { body, links }
    }

    /// `text` as `author` wrote it at `at`, with their picture, and its images as the host read them.
    pub fn post<'p>(&'p self, author: Option<&'p str>, at: &'p str, text: &'p Text) -> Post<'p> {
        Post::new(author, at, &text.body)
            .avatar(self.avatar(author))
            .images(&self.page.images)
            .links(text.links.iter().cloned())
    }
}

/// A body, a comment or a review: GitHub's Markdown, and what its links open here.
pub struct Text {
    body: String,
    links: Vec<(String, Target)>,
}

/// How GitHub shows an issue or pull request in its state.
pub fn look(kind: Kind, state: State, is_draft: bool, reason: Option<CloseReason>) -> Look {
    match kind {
        Kind::Issues => parts::issue(state, reason),
        Kind::Pulls => parts::pull(state, is_draft),
    }
}

pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Issues => "Issue",
        Kind::Pulls => "Pull request",
    }
}

/// Someone whose account is gone has no login.
pub fn who(login: Option<&str>) -> &str {
    login.unwrap_or("不明")
}

pub fn short(title: &str) -> String {
    cut(title, TITLE_MAX, "…")
}

/// How long ago `iso` (ISO 8601) was.
pub fn ago<'t>(t: &'t Tree, iso: &str) -> NodeRef<'t> {
    let at = js::time(iso).and_then(|ms| u64::try_from(ms).ok());
    t.time(at.unwrap_or_default(), TimeFormat::Relative)
}

/// Someone's picture beside their name, when there is one.
pub fn picture<'t>(t: &'t Tree, src: Option<&str>) -> Option<NodeRef<'t>> {
    src.map(|src| t.image(src, "").round().max_width(16))
}

/// Words and what is among them in one line.
pub fn line<'t>(t: &'t Tree, parts: impl IntoIterator<Item = NodeRef<'t>>) -> NodeRef<'t> {
    t.row(parts)
}

/// `n` with a comma between each three digits.
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}

/// The days of 1970-01-01 to now, as a date. (Howard Hinnant's civil_from_days.)
fn date_of(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, doy - (153 * mp + 2) / 5 + 1)
}

/// "2026/12/4", of the day `iso` is in UTC.
pub fn utc_date(iso: &str) -> Option<String> {
    let (year, month, day) = date_of(js::time(iso)?.div_euclid(86_400_000));
    Some(format!("{year}/{month}/{day}"))
}
