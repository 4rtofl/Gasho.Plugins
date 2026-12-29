// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! GitHub Review: the pull requests to review, their review worktrees and the Agent's verdicts. Its daemon part
//! (daemon.wasm) reads GitHub and git and works on each working server; its hub part (hub.wasm) puts their answers
//! together and draws the screen. One crate, a part a feature.

#[cfg(feature = "daemon")]
pub mod daemon;
#[cfg(feature = "hub")]
pub mod hub;

pub mod search;
pub mod verdict;
pub mod waiting;
