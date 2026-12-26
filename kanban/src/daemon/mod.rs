// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of カンバン: on each working server, the repositories that can be watched (from the folders Gasho can
//! start sessions in), and the worktrees and my pull requests of the watched ones, read with git and gh (read.rs,
//! reader.rs), with what their board plugins' `fetch` gives, as the cards of the board (cards.rs). The board plugins are
//! TypeScript in the kanban's folder of the working server (folder.rs), and run in a JavaScript engine (engine/): what
//! goes to the screens is where they put the cards, never their code. The hub part asks for the cards every minute while
//! the board shows, and for the board plugins every few seconds: they are read again when a file there was saved.
//! 「プラグインを作る」 makes a board plugin's folder here, and talks with Claude Code about it (chats.rs); while Claude
//! works on it, the board keeps the board plugins as they were (hold.rs).

#[cfg(not(target_family = "wasm"))]
mod before;
mod board;
mod cards;
mod chats;
mod code;
mod dates;
mod engine;
mod folder;
mod hold;
mod lock;
mod place;
mod read;
mod reader;
mod send;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::tasks::Stop;
use gasho_plugin::text::from_json;
use gasho_plugin::view::NoViews;
use serde_json::{Value, json};

use crate::card::Desk;

pub struct Kanban;

gasho_plugin::part_static! {
    /// Set once the files and the board plugins were read: the calls wait for it.
    static STARTED: Stop = Stop::new();
}

async fn start() {
    reader::load();
    folder::start().await;
    STARTED.with(Stop::stop);
}

/// Reads the board plugins again when one was saved. The reading for the new `fetch` starts first, so that the board
/// asked for says so.
async fn look() {
    let changed = folder::look().await;
    reader::plugins_changed(&changed);
}

/// What the panels show, with the board plugins as they are in the folder now.
fn desk() -> Desk {
    let held = hold::look();
    let (version, _, problems) = folder::now();
    let (working, version) = match held {
        Some((plugin, held)) => (Some(plugin), held.version.clone()),
        None => (None, version),
    };
    Desk {
        dir: folder::dir().to_string_lossy().into_owned(),
        version,
        names: folder::names(),
        problems,
        watched: reader::watched(),
        chats: chats::told(),
        working,
    }
}

/// { plugin, on }: a message was sent to the conversation of the board plugin from Gasho's own chat box, or the person
/// did not trust the folder, and nothing will be.
fn hold(params: &Value) -> Result<Value, PluginError> {
    let (Some(plugin), Some(on)) = (params["plugin"].as_str(), params["on"].as_bool()) else {
        return Err(PluginError::user("カンバン用のプラグインの指定が正しくありません。"));
    };
    if on {
        hold::wait(plugin, true);
    } else {
        hold::let_go(plugin);
    }
    Ok(json!({}))
}

impl DaemonPlugin for Kanban {
    type View = NoViews;

    fn init() -> Result<(), PluginError> {
        // A test does not run `run`.
        #[cfg(not(target_family = "wasm"))]
        gasho_plugin::spawn(start());
        Ok(())
    }

    #[cfg(target_family = "wasm")]
    async fn run() -> Result<(), PluginError> {
        gasho_plugin::futures::future::join(engine::serve(), start()).await;
        Ok(())
    }

    fn changed(what: String, _key: Option<String>) {
        if what != "sessions" {
            return;
        }
        // In a task: nothing can be waited for here, and in a component a file is.
        gasho_plugin::spawn(async {
            chats::follow();
            // The board plugins as they are when the work begins, and when it ended, also while no one looks at the board.
            if chats::working().is_some() || hold::holds() {
                STARTED.with(Stop::clone).stopped().await;
                look().await;
                hold::look();
            }
        });
    }

    async fn call(method: String, params: String, _: Call) -> Result<String, PluginError> {
        let p: Value = from_json(&params).unwrap_or_default();
        // Before anything is waited for: what was picked first is done first, in a worktree and for a board plugin.
        let turn = match method.as_str() {
            "send" | "start" => Some(send::turn(&p)?),
            "tell" | "open" | "forget" => Some(chats::turn(&p)?),
            _ => None,
        };
        STARTED.with(Stop::clone).stopped().await;
        let answer = match method.as_str() {
            // The repositories that can be watched (RepoOption[] of src/card.rs).
            "options" => json!(reader::shown().await),
            // What the board shows of this working server (Cards).
            "cards" => {
                look().await;
                json!(cards::board().await.cards)
            }
            // What the panels show of it (Desk).
            "desk" => {
                look().await;
                json!(desk())
            }
            // Sends an instruction of a card's menu, or starts a session in a worktree of the board (Done); sends a message
            // to the conversation of a board plugin, or opens it again (Done), or forgets it.
            "send" | "start" | "tell" | "open" | "forget" => {
                let Some((of, turn)) = turn else {
                    return Err(PluginError::internal("no worktree"));
                };
                turn.come().await;
                match method.as_str() {
                    "send" => {
                        look().await;
                        send::send(&p, &of).await?
                    }
                    "start" => send::start(&p, &of).await?,
                    "tell" => {
                        look().await;
                        json!(chats::tell(&p, &of).await?)
                    }
                    "open" => json!(chats::open(&of).await?),
                    _ => {
                        chats::forget(&of)?;
                        json!({})
                    }
                }
            }
            // Makes a new board plugin (Made), and has the board wait for it.
            "make" => {
                look().await;
                json!(chats::make(&p).await?)
            }
            "hold" => {
                look().await;
                hold(&p)?
            }
            // Reads now.
            "refresh" => reader::refresh(),
            // Watches others from now on, or places their cards with other board plugins (RepoChange).
            "choose" => {
                let change = serde_json::from_value(p)
                    .map_err(|_| PluginError::user("表示するリポジトリの指定が正しくありません。"))?;
                reader::choose(change).await?;
                json!({})
            }
            // Puts a card in "Blocked", or takes it out.
            "block" => reader::block(&p)?,
            "unblock" => reader::unblock(&p)?,
            #[cfg(not(target_family = "wasm"))]
            _ => before::call(&method, &p).await?,
            #[cfg(target_family = "wasm")]
            _ => return Err(PluginError::internal(format!("kanban has no method {method}"))),
        };
        Ok(answer.to_string())
    }
}
