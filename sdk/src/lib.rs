// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The SDK of Gasho's plugins of plugin API 2.x (WIT package gasho:plugin@2.2.0, in wit/): a plugin's part is a
//! WebAssembly component (wasm32-wasip3), made from a crate that depends on this one with the feature of its world.
//!
//! - feature `daemon`: the daemon part (daemon.wasm), run by gasho-daemon on every working server. [`daemon`] has what
//!   it gives, and [`daemon_plugin!`] exports a [`daemon::DaemonPlugin`]
//! - feature `hub`: the hub part (hub.wasm), run by gasho-plugin-host beside gasho-hub on the Gasho server. [`hub`]
//!   has what it gives, [`daemons`] the working servers, and [`hub_plugin!`] exports a [`hub::HubPlugin`]
//! - feature `app`: the app part (app.wasm), run by Gasho.GPUI on the person's machine. [`app`] has what it gives,
//!   [`app_plugin!`] exports an [`app::AppPlugin`], and [`daemons`] calls its daemon part
//!
//! An async import (`process::run`, `daemons::call`, …) is waited for with `.await`, wit-bindgen's async, and never
//! with a `block_on` of the plugin's own: the host counts the time a part waits inside it (a second or more) as
//! waiting, and the rest as running, so a part that spins a `block_on` on an import runs the whole time, and is stopped
//! at its time limit. ([`testing::block_on`] is for tests on the fake host only.)
//!
//! What is waited for is stopped by dropping it ([`time::with_timeout`], [`tasks::Stop`]), in an async function only: the
//! host stops a part that drops a wait under way, or a command it talks with, inside an export that is not async (`init`,
//! `changed`, `render`, `contributions`, a view's end). Keep them in the async functions, and tell these with a
//! [`tasks::Stop`].
//!
//! What the part keeps for as long as it runs is declared with [`part_static!`]: a `thread_local!` is not shared by the
//! part's calls on wasm32-wasip3, though a test on this machine's CPU does not show it.
//!
//! [`gh`] and [`git`] read what gh and git answer, for the plugins that use them, and [`gh::parts`] shows it.
//!
//! A view ([`view::View`]) gives its tree with the builder of [`tree`]; [`invalidate`] asks for it again, [`spawn`]
//! starts work that goes on after an event's handle returns, and [`screen_of`] is the view's screen for what comes of it.
//! [`reads`] keeps what the views read, once for all of them, and reads it again while they are seen.
//! [`time`] waits and tells the time, [`tasks`] does several things at once, [`files`] keeps the part's files, and
//! [`text`] cuts texts as JavaScript does. [`testing`] has a fake host, to test the parts on this machine's CPU with
//! `cargo test`.

#[cfg(feature = "app")]
pub mod app;
mod background;
pub mod bindings;
pub mod call;
#[cfg(feature = "daemon")]
pub mod daemon;
#[cfg(any(feature = "hub", feature = "app"))]
pub mod daemons;
pub mod error;
pub mod files;
pub mod gh;
pub mod git;
#[cfg(feature = "hub")]
pub mod hub;
pub mod js;
mod random;
pub mod reads;
#[cfg(feature = "daemon")]
pub mod samples;
#[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
pub mod shared;
pub mod tasks;
pub mod testing;
pub mod text;
pub mod time;
pub mod tree;
pub mod view;

use std::future::Future;

pub use error::{ExecError, PluginError};
/// The crate futures-util: more ways to wait for several things at once than [`tasks`] has.
pub use futures_util as futures;
pub use random::random_uuid;

#[cfg(feature = "app")]
use bindings::app::gasho::plugin::ui_host;
#[cfg(feature = "daemon")]
use bindings::daemon::gasho::plugin::ui_host;
#[cfg(feature = "hub")]
use bindings::hub::gasho::plugin::ui_host;

/// Writes an error to the host's log, whatever the world.
pub(crate) fn log_error(message: &str) {
    use bindings::types::LogLevel::Error;
    #[cfg(feature = "app")]
    app::host::log(Error, message);
    #[cfg(feature = "daemon")]
    daemon::host::log(Error, message);
    #[cfg(feature = "hub")]
    hub::host::log(Error, message);
    #[cfg(not(any(feature = "daemon", feature = "hub", feature = "app")))]
    match testing::current() {
        Some(f) => f.log(Error, message),
        None => panic!("gasho-plugin: the log needs a world: one of the features daemon, hub and app"),
    }
}

/// Asks the apps to draw the view `instance` again (ui-host.invalidate): what it shows changed.
pub fn invalidate(instance: &str) {
    match testing::current() {
        Some(f) => f.invalidate(instance),
        #[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
        None => ui_host::invalidate(instance),
        #[cfg(not(any(feature = "daemon", feature = "hub", feature = "app")))]
        None => panic!("gasho-plugin: invalidate needs a world: one of the features daemon, hub and app"),
    }
}

/// Asks every app to read the plugin's contributions again (ui-host.refresh).
pub fn refresh() {
    match testing::current() {
        Some(f) => f.refresh(),
        #[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
        None => ui_host::refresh(),
        #[cfg(not(any(feature = "daemon", feature = "hub", feature = "app")))]
        None => panic!("gasho-plugin: refresh needs a world: one of the features daemon, hub and app"),
    }
}

/// The screen of the view `instance`, for what comes after its handle returned (ui-host.screen-of): none once no app shows
/// the view.
pub fn screen_of(instance: &str) -> Option<view::Screen> {
    match testing::current() {
        Some(f) => f.screen_of(instance),
        #[cfg(any(feature = "daemon", feature = "hub", feature = "app"))]
        None => ui_host::screen_of(instance).map(Into::into),
        #[cfg(not(any(feature = "daemon", feature = "hub", feature = "app")))]
        None => panic!("gasho-plugin: screen_of needs a world: one of the features daemon, hub and app"),
    }
}

/// Starts work that goes on by itself, for as long as the part runs: a view's handle starts what takes long and returns,
/// and the work asks for render again ([`invalidate`]) once it is done.
///
/// It may be called anywhere, also where nothing can be waited for (a view's `new`, `update`, `render` and end, `changed`,
/// `contributions`, `init`): the work runs beside the part's `run`, after what calls this returned. It ends, where it
/// waits, once the part is stopped. With the fake host, it runs when the test asks
/// ([`testing::FakeHost::run_tasks`]).
pub fn spawn(task: impl Future<Output = ()> + 'static) {
    match testing::current() {
        Some(f) => f.spawn(Box::pin(task)),
        None => background::push(Box::pin(task)),
    }
}
