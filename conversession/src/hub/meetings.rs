// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The meetings of all working servers: read once for all pages, and listed by day.

use std::cmp::Reverse;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, WorkingServer};
use gasho_plugin::reads::Reads;
use gasho_plugin::text::from_json;
use gasho_plugin::tree::{Icon, NodeRef, Target, Tone, Tree};

use super::PAGE;
use super::servers::name_of;
use crate::types::{Listed, Status, Summary, repository_name};

/// How often a list is read again while it is seen: the daemon part tells of no changes.
const EVERY: Duration = Duration::from_secs(8);

gasho_plugin::part_static! {
    /// By working server.
    pub static LISTS: Reads<String, Listed> = Reads::new(read).every(|_, _| Some(EVERY));
}

async fn read(machine: String, _fresh: bool) -> Result<Listed, PluginError> {
    let answer = daemons::call(&machine, "list", "{}").await?;
    from_json(&answer).map_err(|e| PluginError::internal(format!("list of {machine}: {e}")))
}

/// A meeting of a working server.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MeetingRef {
    pub machine: String,
    pub id: String,
}

impl MeetingRef {
    pub fn target(&self) -> Target {
        Target::page(PAGE)
            .param("machine", &*self.machine)
            .param("meeting", &*self.id)
    }
}

pub struct Item {
    pub at: MeetingRef,
    pub meeting: Summary,
}

/// Those of all working servers, the newest first.
pub fn sorted(mut items: Vec<Item>) -> Vec<Item> {
    items.sort_by_key(|i| Reverse((i.meeting.updated_at, i.meeting.created_at)));
    items
}

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// The day by the person's clock, which is `utc_offset` minutes ahead of UTC.
fn day_of(at: i64, utc_offset: i32) -> i64 {
    (at + i64::from(utc_offset) * 60_000).div_euclid(DAY_MS)
}

/// How long it is until the next day begins.
pub fn until_tomorrow(now: i64, utc_offset: i32) -> Duration {
    let into = (now + i64::from(utc_offset) * 60_000).rem_euclid(DAY_MS);
    Duration::from_millis((DAY_MS - into) as u64)
}

const DAYS: [&str; 3] = ["今日", "昨日", "それより前"];

/// Which of `DAYS` it was.
fn when(at: i64, now: i64, utc_offset: i32) -> usize {
    (day_of(now, utc_offset) - day_of(at, utc_offset)).clamp(0, 2) as usize
}

/// What the list shows besides the meetings.
pub struct Around<'a> {
    pub servers: &'a [WorkingServer],
    /// Why the meetings of a working server could not be read.
    pub errors: Vec<(String, String)>,
    pub all_read: bool,
    pub open: Option<&'a MeetingRef>,
    pub now: i64,
    pub utc_offset: i32,
}

/// The side of the page: the button for a new meeting, and the meetings.
pub fn side<'t>(t: &'t Tree, items: &[Item], around: &Around<'_>) -> NodeRef<'t> {
    let mut shown: Vec<NodeRef<'t>> = Vec::new();
    for (machine, error) in &around.errors {
        let text = format!("{}：{error}", name_of(around.servers, machine));
        shown.push(t.text(text).small().tone(Tone::Danger).key(format!("error-{machine}")));
    }
    if items.is_empty() {
        let text = if around.all_read {
            "会議はまだありません。"
        } else {
            "読み込み中…"
        };
        shown.push(t.text(text).small().key("none"));
    }
    for (n, day) in DAYS.iter().enumerate() {
        let of_day = items
            .iter()
            .filter(|i| when(i.meeting.updated_at, around.now, around.utc_offset) == n);
        let rows: Vec<_> = of_day.map(|i| row(t, i, around.open)).collect();
        if !rows.is_empty() {
            shown.push(t.section(*day, [t.rows(rows)]).key(*day));
        }
    }
    let new = t
        .button("新しい会議", Target::page(PAGE).param("new", "1"))
        .icon("plus")
        .key("new");
    let list = t.column(shown);
    t.column([new, t.scroll(list, None).key("meetings")])
}

fn row<'t>(t: &'t Tree, item: &Item, open: Option<&MeetingRef>) -> NodeRef<'t> {
    let (state, tone) = match &item.meeting {
        m if m.status == Status::Finished => ("終了", Tone::Neutral),
        m if m.paused => ("一時停止中", Tone::Warning),
        _ => ("進行中", Tone::Success),
    };
    let row = t
        .item(&*item.meeting.topic)
        .icon(Icon::new("dot").tone(tone).label(state))
        .press(item.at.target())
        .key(format!("{}/{}", item.at.machine, item.at.id))
        .when(open == Some(&item.at), NodeRef::selected);
    match &item.meeting.repository {
        Some(path) => row.subtitle(repository_name(path)),
        None => row,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 60 * 60 * 1000;

    #[test]
    fn a_day_is_the_persons_own() {
        // 2026-12-24 00:30 in Japan.
        let now = 1_798_039_800_000;
        let ago = |hours: i64| when(now - hours * HOUR, now, 540);
        assert_eq!([ago(0), ago(1), ago(24), ago(25)], [0, 1, 1, 2]);
        // It is still the 23rd in London.
        assert_eq!(when(now - HOUR, now, 0), 0);
        // One of a clock ahead of this one.
        assert_eq!(ago(-30), 0);
        assert_eq!(until_tomorrow(now, 540), Duration::from_secs(23 * 3600 + 1800));
        assert_eq!(until_tomorrow(now, -300), Duration::from_secs(13 * 3600 + 1800));
    }
}
