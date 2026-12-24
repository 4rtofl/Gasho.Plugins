// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Under the inputs of the settings screen: how many points of GitHub's hourly limit the reads in the background take on
//! this working server, and how many worktrees each interval allows. The worktrees shown in the last hour are read every
//! round, the others of the last day every [`KEEP_MAX_SECONDS`] ([`crate::background`]). GitHub's GraphQL API allows
//! 5,000 points an hour per login, shared with every other use of gh (the kanban plugin, gh in a terminal).

use gasho_plugin::PluginError;
use gasho_plugin::daemon::host;
use gasho_plugin::reads::Watch;
use gasho_plugin::tree::{Column, NodeRef, Tone, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, View, ViewContext};

use super::look::grouped;
use super::model::Status;
use super::reads;
use crate::core::{KEEP_MAX_SECONDS, refresh_seconds};

const HOURLY_LIMIT: f64 = 5000.0;
/// What the reads in the background should keep to, leaving the rest to everything else.
const SHARE: f64 = HOURLY_LIMIT * 0.5;
/// Points one worktree takes per round while its issues and pull requests do not change: the read of its tabs.
const POINTS_PER_ROUND: f64 = 1.0;
/// What a round reads besides when they changed, or when what was read of them is [`KEEP_MAX_SECONDS`] old: the issue its
/// branch is named after (2 points) and one open pull request (1).
const POINTS_PER_REREAD: f64 = 3.0;
const INTERVALS: [f64; 5] = [30.0, 60.0, 120.0, 300.0, 600.0];

/// Points an hour while nothing changes, of `recent` worktrees shown in the last hour and `older` ones shown before that
/// in the last day. A recent one: its tabs every round, the rest at the first round [`KEEP_MAX_SECONDS`] after they were
/// read. An older one: all of it, at the first round that long after the background last read it.
fn points_per_hour(recent: u32, older: u32, seconds: f64) -> f64 {
    if seconds <= 0.0 {
        return 0.0;
    }
    let rereads = 3600.0 / (seconds * (KEEP_MAX_SECONDS / seconds).ceil());
    let of_recent = (3600.0 / seconds) * POINTS_PER_ROUND + rereads * POINTS_PER_REREAD;
    let of_older = rereads * (POINTS_PER_ROUND + POINTS_PER_REREAD);
    (f64::from(recent) * of_recent + f64::from(older) * of_older).ceil()
}

/// How many worktrees the share allows at the interval, when all were shown in the last hour.
fn recent_for(seconds: f64) -> u64 {
    (SHARE / points_per_hour(1, 0, seconds)) as u64
}

/// The same when all were shown before it.
fn older_for(seconds: f64) -> u64 {
    (SHARE / points_per_hour(0, 1, seconds)) as u64
}

fn number(n: f64) -> String {
    grouped(n as u64)
}

pub struct SettingsView {
    context: Context,
    status: Watch<(), Status>,
}

impl View for SettingsView {
    fn new(instance: String, context: Context) -> Self {
        Self {
            status: reads::status(&instance, &context),
            context,
        }
    }

    fn update(&self, _before: &ViewContext) {
        self.status.update(&self.context, ());
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let refresh = refresh_seconds();
        // Closed: the settings screen has one of these for each working server, with the same words.
        let rules = [t.text(explained()).small(), intervals(t, refresh)];
        let mut parts = vec![t.disclosure("読み直す間隔の決まり", rules)];
        parts.extend(self.status.latest().value.map(|status| load(t, &status)));
        t.column(parts)
    }

    async fn handle(&self, _event: UiEvent, _screen: Screen) -> Result<(), PluginError> {
        Ok(())
    }
}

fn explained() -> String {
    let minutes = KEEP_MAX_SECONDS / 60.0;
    format!(
        "GitHub の API は、1 時間に {limit} 点まで使えます。読み直すたびに、worktree 1 つにつき {POINTS_PER_ROUND} 点使います。Issue や Pull request が変わったときと、前に読んでから {minutes} 分たったときは、さらに最大 {POINTS_PER_REREAD} 点使います。1 時間以上開いていない worktree は、間隔が短くても {minutes} 分おきに読むので、1 つで 1 時間に {older} 点までです。ほかの gh（カンバンなど）の分を残すため、半分の {share} 点に収まる worktree の数を、どれも 1 時間以内に開いたもので、Issue や Pull request が変わらないものとして、間隔ごとに示します。1 時間以上開いていないものだけなら、{older_max} 個まで収まります。",
        limit = number(HOURLY_LIMIT),
        older = points_per_hour(0, 1, KEEP_MAX_SECONDS),
        share = number(SHARE),
        older_max = older_for(KEEP_MAX_SECONDS),
    )
}

/// The one that is set stands out.
fn intervals(t: &Tree, refresh: f64) -> NodeRef<'_> {
    let rows = INTERVALS.map(|seconds| {
        let words = [format!("{seconds} 秒"), format!("{} 個まで", recent_for(seconds))];
        words.map(|words| {
            let cell = t.text(words);
            if seconds == refresh {
                cell.strong()
            } else {
                cell.muted()
            }
        })
    });
    t.table([Column::new("間隔"), Column::new("worktree の数の目安")], rows)
}

/// What they take here while nothing changes, against the share kept to.
fn load<'t>(t: &'t Tree, status: &Status) -> NodeRef<'t> {
    let Status {
        worktrees,
        recent,
        refresh_seconds,
    } = *status;
    let points = points_per_hour(recent, worktrees.saturating_sub(recent), refresh_seconds);
    let is_over = points > SHARE;
    let reads = match refresh_seconds > 0.0 {
        true => format!(
            "{refresh_seconds} 秒おきに読み直すと、Issue や Pull request が変わらなければ 1 時間に {} 点使います。",
            number(points)
        ),
        false => "裏では読み直していません。".into(),
    };
    let words = format!(
        "{}：ここ 24 時間に開いた worktree は {worktrees} 個（うち 1 時間以内に開いたものは {recent} 個）です。{reads}{}",
        host::machine().name,
        if is_over {
            "多すぎるので、間隔を延ばしてください。"
        } else {
            ""
        }
    );
    let label = format!("1 時間に：{}（{} 点のうち）", number(points), number(SHARE));
    let tone = if is_over { Tone::Warning } else { Tone::Success };
    let gauge = t.progress(label).value((points / SHARE).min(1.0)).tone(tone);
    let words = t.text(words).small().when(is_over, |text| text.tone(Tone::Warning));
    t.card([gauge, words])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worktree_of_the_last_hour_is_counted_every_round_and_one_from_before_every_10_minutes() {
        // Its tabs every 60 seconds (60) and the rest every 10 minutes (18).
        assert_eq!(points_per_hour(1, 0, 60.0), 78.0);
        // All of it every 10 minutes: 6 × (1 + 3).
        assert_eq!(points_per_hour(0, 1, 60.0), 24.0);
        assert_eq!(points_per_hour(3, 23, 60.0), 786.0);
        assert_eq!(points_per_hour(26, 0, 60.0), 2028.0);
    }

    #[test]
    fn the_older_ones_are_read_every_10_minutes_up_to_that_interval_and_every_round_past_it() {
        for seconds in INTERVALS {
            assert_eq!(points_per_hour(0, 1, seconds), 24.0);
        }
        assert_eq!(points_per_hour(1, 0, 30.0), 138.0);
        assert_eq!(points_per_hour(0, 1, 900.0), points_per_hour(1, 0, 900.0));
        assert_eq!(points_per_hour(3, 23, 0.0), 0.0);
    }

    #[test]
    fn half_of_the_limit_allows_so_many_worktrees() {
        assert_eq!((recent_for(60.0), older_for(60.0)), (32, 104));
        assert_eq!((recent_for(600.0), older_for(600.0)), (104, 104));
    }
}
