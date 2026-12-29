// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The hub part with a fake host: the working servers "m1" (studio) and "m2" (laptop), whose daemon parts answer from
//! what the test puts in `Servers`.

mod common;
mod meetings;
mod new_meeting;
mod room;
mod settings;
