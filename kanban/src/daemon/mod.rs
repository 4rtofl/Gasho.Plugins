// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The daemon part of カンバン: on each working server, the repositories that can be watched (from the folders Gasho can
//! start sessions in), and the worktrees and my pull requests of the watched ones, read with git and gh (read.rs,
//! reader.rs), with what their board plugins' `fetch` gives. The board plugins are TypeScript in the kanban's folder of
//! the working server (folder.rs), and run here only, in a JavaScript engine (engine/): the web part sends the cards and
//! gets where they go (place.rs), never the plugins' code. The web part asks for the board every minute while it shows,
//! and for the plugins every few seconds: they are read again when a file there was saved. The board's
//! 「プラグインを作る」 panel makes a board plugin's folder here, and keeps the conversation last used for each plugin
//! (chats.rs).

mod board;
mod cards;
mod chats;
mod code;
mod dates;
mod engine;
mod folder;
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

/// Reads the board plugins again when one was saved. The reading for the new `fetch` starts first, so that the board the
/// web part asks for says so.
async fn look() {
    let changed = folder::look().await;
    reader::plugins_changed(&changed);
}

/// Makes the folder of a new board plugin { name }, a copy of the sample with { sample: true }.
async fn create_plugin(params: &Value) -> Result<Value, PluginError> {
    let sample = match params.get("sample") {
        None => Some(false),
        Some(sample) => sample.as_bool(),
    };
    let (Some(name), Some(sample)) = (params["name"].as_str(), sample) else {
        return Err(PluginError::user("作るプラグインの指定が正しくありません。"));
    };
    if let Some(problem) = board::new_plugin_problem(name, &folder::names()) {
        return Err(PluginError::user(problem));
    }
    let made = folder::create(name, sample).await;
    let changed = made.map_err(|e| PluginError::user(format!("{name} を作れませんでした：{e}")))?;
    reader::plugins_changed(&changed);
    Ok(folder::current())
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

    async fn call(method: String, params: String, _: Call) -> Result<String, PluginError> {
        let p: Value = from_json(&params).unwrap_or_default();
        // Before anything is waited for: in a worktree, what was picked first is done first.
        let turn = match method.as_str() {
            "send" | "start" => Some(send::turn(&p)?),
            _ => None,
        };
        STARTED.with(Stop::clone).stopped().await;
        let answer = match method.as_str() {
            // The repositories that can be watched (RepoOption[] of src/types.ts).
            "options" => json!(reader::shown().await),
            // The board as last read (Board); starts the next reading when one is due.
            "board" => {
                look().await;
                reader::board()
            }
            // What the board shows of this working server (Cards of src/card.rs).
            "cards" => {
                look().await;
                json!(cards::board().await.cards)
            }
            // Sends an instruction of a card's menu, or starts a session in a worktree of the board (Done of src/card.rs).
            "send" | "start" => {
                let Some((path, turn)) = turn else {
                    return Err(PluginError::internal("no worktree"));
                };
                turn.come().await;
                if method == "send" {
                    look().await;
                    send::send(&p, &path).await?
                } else {
                    send::start(&p, &path).await?
                }
            }
            // Reads now, and gives the board.
            "refresh" => reader::refresh(),
            // Watches { paths } from now on, with { plugins } (the board plugin of each, by path): the board.
            "watch" => reader::watch(&p).await?,
            // Puts a card in "Blocked", or takes it out: the board.
            "block" => reader::block(&p)?,
            "unblock" => reader::unblock(&p)?,
            // The board plugins in the folder, and why those that cannot be used cannot (PluginSet of src/board-code.ts).
            "plugins" => {
                look().await;
                folder::current()
            }
            // Where the board plugins put the cards of { version, repos } (PlaceAsk of src/places.ts): a PlaceAnswer.
            "place" => place::place(&p).await?,
            // Makes the folder of a new board plugin { name, sample }: the plugins read again (PluginSet).
            "createPlugin" => create_plugin(&p).await?,
            // The conversation last used for each board plugin in the board's panel: { plugin: sessionId }.
            "chats" => chats::all().into(),
            // Keeps { plugin, sessionId } as the plugin's conversation (forgets it without sessionId); all of them.
            "rememberChat" => chats::remember(&p)?.into(),
            _ => return Err(PluginError::internal(format!("kanban has no method {method}"))),
        };
        Ok(answer.to_string())
    }
}
