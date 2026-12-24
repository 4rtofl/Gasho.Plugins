// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The working server's time zone, for the dates of the board plugins: a component does not see it. git tells it:
//! `git config --type=expiry-date` gives the seconds since the epoch of a local time, for as many as it is given, and
//! needs no repository. It is asked for noon of every day of last year, this year and the next, and then around each
//! day whose offset is another than the day's before (the clocks change for summer time).
//!
//! A date outside those years gets the offset of the same day of a year inside.

use std::cell::RefCell;

use gasho_plugin::daemon::host;
use gasho_plugin::daemon::process::{RunOptions, run};
use gasho_plugin::time::now;

const DAY: i64 = 86_400;
const QUARTER: i64 = 900;
/// The zone is asked for again when what is known is this old (ms): the person may have changed it.
const KEEP_MS: u64 = 24 * 60 * 60 * 1000;
/// And after git failed.
const RETRY_MS: u64 = 60 * 1000;

#[derive(Default)]
struct Zone {
    /// When it is asked for again (ms since the epoch).
    until: u64,
    /// The year in the middle: this year.
    year: i64,
    /// From each time on (seconds since the epoch), the seconds east of UTC; the first from ever.
    offsets: Vec<(i64, i64)>,
}

gasho_plugin::part_static! {
    static ZONE: RefCell<Zone> = RefCell::default();
}

/// The days from 1970-01-01 to a day of the Gregorian calendar.
fn days_of(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// The year, the month and the day of a day since 1970-01-01.
fn date_of(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (year + era * 400 + i64::from(month <= 2), month, day)
}

/// The seconds the working server is east of UTC at `seconds` since the epoch.
pub fn offset_at(seconds: i64) -> i32 {
    ZONE.with(|zone| {
        let zone = zone.borrow();
        let (year, month, day) = date_of(seconds.div_euclid(DAY));
        let near = if (year - zone.year).abs() <= 1 {
            seconds
        } else {
            days_of(zone.year, month, day) * DAY + seconds.rem_euclid(DAY)
        };
        let offset = zone
            .offsets
            .iter()
            .rev()
            .find(|(from, _)| *from <= near)
            .map_or(0, |o| o.1);
        i32::try_from(offset).unwrap_or(0)
    })
}

/// The time of each of `locals` (seconds of a local time, as if it were UTC).
async fn times_of(locals: &[i64]) -> Result<Vec<i64>, String> {
    let mut given = String::from("[d]\n");
    for local in locals {
        let (year, month, day) = date_of(local.div_euclid(DAY));
        let clock = local.rem_euclid(DAY);
        let (hour, minute) = (clock / 3600, clock / 60 % 60);
        given.push_str(&format!("\tt = {year}-{month:02}-{day:02} {hour:02}:{minute:02}:00\n"));
    }
    let options = RunOptions {
        stdin: Some(given.into_bytes()),
        timeout_ms: Some(15_000),
        ..RunOptions::default()
    };
    let args = ["config", "--file", "-", "--type=expiry-date", "--get-all", "d.t"];
    let out = run("git", args, options)
        .await
        .map_err(|e| format!("{}\n{}", e.message, e.stderr))?;
    let times: Vec<i64> = out.stdout.lines().filter_map(|l| l.trim().parse().ok()).collect();
    match times.len() == locals.len() {
        true => Ok(times),
        false => Err(format!("git gave {} times for {}", times.len(), locals.len())),
    }
}

/// When the offset changes from `before` to `after`, when `local` is the first local time with the new one. What git
/// makes of a local time in the hour that is skipped or repeated differs between systems (and zones): the change is at
/// 1:00 UTC (Europe) or at 2:00 of the old time (most others) when one of the two readings is, and else what glibc
/// mostly does.
fn change_at(local: i64, before: i64, after: i64) -> i64 {
    let either = if after > before {
        [local - after, local - before]
    } else {
        [local - before, local - after]
    };
    let is = |hour: i64, offset: i64| either.into_iter().find(|t| (t + offset).rem_euclid(DAY) == hour * 3600);
    is(1, 0).or_else(|| is(2, before)).unwrap_or(either[0])
}

async fn read(year: i64) -> Result<Vec<(i64, i64)>, String> {
    let noons: Vec<i64> = (days_of(year - 2, 12, 31)..=days_of(year + 2, 1, 1))
        .map(|d| d * DAY + DAY / 2)
        .collect();
    let times = times_of(&noons).await?;
    let mut offsets = Vec::new();
    let mut last = None;
    for (noon, time) in noons.iter().zip(times) {
        let offset = noon - time;
        match last {
            None => offsets.push((i64::MIN, offset)),
            Some(before) if before != offset => {
                let locals: Vec<i64> = (1..=DAY / QUARTER).map(|n| noon - DAY + n * QUARTER).collect();
                let times = times_of(&locals).await?;
                let first = locals.iter().zip(times).find(|(local, time)| *local - time == offset);
                offsets.push((change_at(*first.map_or(noon, |f| f.0), before, offset), offset));
            }
            Some(_) => {}
        }
        last = Some(offset);
    }
    Ok(offsets)
}

/// Reads the time zone when what is known of it is old.
pub async fn refresh() {
    let now = now();
    let due = ZONE.with(|zone| {
        let mut zone = zone.borrow_mut();
        let due = zone.until <= now;
        if due {
            // The calls that come meanwhile go by what is known.
            zone.until = now + RETRY_MS;
        }
        due
    });
    if !due {
        return;
    }
    let year = date_of(i64::try_from(now / 1000).unwrap_or(0).div_euclid(DAY)).0;
    match read(year).await {
        Ok(offsets) => ZONE.with(|zone| {
            *zone.borrow_mut() = Zone {
                until: now + KEEP_MS,
                year,
                offsets,
            };
        }),
        Err(e) => host::log(
            host::LogLevel::Warn,
            &format!("kanban: could not read the time zone with git: {e}"),
        ),
    }
}
