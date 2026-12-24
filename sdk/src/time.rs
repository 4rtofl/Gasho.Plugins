// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The time of day.

use std::time::SystemTime;

use crate::testing::current;

/// Now, in milliseconds since the Unix epoch (JavaScript's `Date.now()`). With the fake host, the time of its clock.
pub fn now() -> u64 {
    match current() {
        Some(f) => f.now_ms(),
        None => SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)),
    }
}
