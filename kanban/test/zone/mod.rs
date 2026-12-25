// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! `git config --type=expiry-date` in a time zone: the seconds since the epoch of local times, as git reads them.

use gasho_plugin::ExecError;
use gasho_plugin::daemon::process::Output;
use gasho_plugin::testing::RunCall;

/// The offset at the start, and from each time on (seconds since the epoch, seconds east of UTC).
pub struct Zone(pub i64, pub &'static [(i64, i64)]);

pub const TOKYO: Zone = Zone(9 * 3600, &[]);

/// The time that `local` (its seconds as if it were UTC) is in `zone`: in the hour a change of the clocks skips or
/// repeats, by the offset before it, as glibc has it.
fn time_of(local: i64, zone: &Zone) -> i64 {
    let mut offset = zone.0;
    for (from, next) in zone.1 {
        if local - offset >= *from {
            offset = *next;
        }
    }
    local - offset
}

/// The answer to the command that reads the time zone; none for another.
pub fn times_of(ran: &RunCall, zone: &Zone) -> Option<Result<Output, ExecError>> {
    if ran.command != "git" || !ran.args.iter().any(|a| a == "--type=expiry-date") {
        return None;
    }
    let given = String::from_utf8(ran.options.stdin.clone()?).ok()?;
    let times = given.lines().filter_map(|l| l.trim().strip_prefix("t = "));
    let stdout = times.map(|t| {
        let utc = gasho_plugin::js::time(&format!("{}Z", t.replace(' ', "T"))).expect("a time");
        format!("{}\n", time_of(utc / 1000, zone))
    });
    Some(Ok(Output {
        stdout: stdout.collect(),
        stderr: String::new(),
    }))
}
