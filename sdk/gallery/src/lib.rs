// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The gallery of the parts of a view (WIT parts-2): a plugin with all of them, by kind, in each place a plugin shows
//! something. What the person presses, picks, types and moves comes back as an event, which the view shows as it came. It
//! is for whoever draws the parts (Gasho.Web, Gasho.GPUI), and an example of each for whoever writes a plugin. It is never
//! released (scripts/release.ts, checkPlugins).
//!
//! The hub part draws the pages and the home tiles, and the daemon part the panels of a session and the views of a
//! worktree: the code is the same, but for where the sessions and the worktrees come from (known.rs) and the exports.

pub mod contributions;
pub mod kinds;
pub mod known;
pub mod view;

mod events;
mod places;

#[cfg(any(feature = "daemon", feature = "hub"))]
mod part {
    use gasho_plugin::PluginError;
    use gasho_plugin::tree::{UiEvent, WitTree};
    use gasho_plugin::view::{Screen, Session, Worktree};

    use crate::contributions;
    use crate::known::Known;
    use crate::view::Gallery;

    /// The part: its views, and what it adds to Gasho's own lists.
    pub struct Part;

    macro_rules! exports {
        ($of:path) => {
            impl $of for Part {
                type View = Gallery;

                fn changed(what: String, _key: Option<String>) {
                    if matches!(what.as_str(), "sessions" | "worktrees") {
                        gasho_plugin::refresh();
                    }
                }

                fn contributions(place: String, session: Option<Session>, worktree: Option<Worktree>) -> WitTree {
                    contributions::contribution(&place, &Known::now(), session, worktree)
                }

                async fn contribution_event(place: String, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
                    contributions::contribution_event(place, event, screen).await
                }
            }
        };
    }

    #[cfg(feature = "daemon")]
    exports!(gasho_plugin::daemon::DaemonPlugin);
    #[cfg(feature = "hub")]
    exports!(gasho_plugin::hub::HubPlugin);

    #[cfg(feature = "daemon")]
    gasho_plugin::daemon_plugin!(Part);
    #[cfg(feature = "hub")]
    gasho_plugin::hub_plugin!(Part);
}
