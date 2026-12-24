// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A daemon part that uses all that plugin API 2.1 and 2.2 added to it, for scripts/test/component.test.ts, which builds
//! it as a component and checks it as a release does (scripts/component.ts).

use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemon::sessions::LaunchOptions;
use gasho_plugin::daemon::worktrees::RemoveOptions;
use gasho_plugin::daemon::{Call, DaemonPlugin, files, github, sessions, worktrees};
use gasho_plugin::tree::{NodeRef, Target, Tree, UiEvent};
use gasho_plugin::view::{Context, Notice, Screen, View};

struct Example;

impl DaemonPlugin for Example {
    type View = Page;

    async fn call(method: String, id: String, _call: Call) -> Result<String, PluginError> {
        match method.as_str() {
            "image" => {
                let image = github::read_attachment(&id).await;
                let image = image.map_err(|e| PluginError::user(e.message))?;
                Ok(image.map_or(0, |i| i.data.len()).to_string())
            }
            "file" => {
                files::stat(&id).await?;
                files::read_folder(&id).await?;
                files::read_text(&files::real_path(&id).await?).await
            }
            "messages" => Ok(sessions::messages(&id, 1).await?.len().to_string()),
            "start" => {
                let options = LaunchOptions {
                    tables: true,
                    ..LaunchOptions::new(id)
                };
                let started = sessions::start(options).await;
                started
                    .map(|s| s.warning.unwrap_or(s.id))
                    .map_err(|e| PluginError::user(format!("{e:?}")))
            }
            "clean-up" => {
                let hour = Duration::from_secs(3600);
                let removed = worktrees::remove_unused(&id, RemoveOptions::default(), hour).await;
                removed
                    .map(|r| r.sessions.join(" "))
                    .map_err(|e| PluginError::user(format!("{e:?}")))
            }
            _ => {
                sessions::can_ask_copy(&id).map_err(PluginError::User)?;
                sessions::ask_copy(&id, "?", sessions::AskOptions::default())?
                    .answer()
                    .await
            }
        }
    }
}

struct Page {
    instance: String,
    context: Context,
}

impl View for Page {
    fn new(instance: String, context: Context) -> Self {
        Self { instance, context }
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let context = self.context.get();
        t.fill();
        t.header("見本").icon("info").back(Target::page("list"));
        let sort = context.app.kept("sort").unwrap_or_default();
        t.column([
            t.text(format!("{sort} {} {:?}", context.app.utc_offset, context.drafts)),
            t.button("足す", "add"),
        ])
    }

    async fn handle(&self, event: UiEvent, screen: Screen) -> Result<(), PluginError> {
        screen.keep("sort", Some("new"));
        let number = event.key.unwrap_or_default();
        let args = ["issue", "edit", &number, "--add-label", "bug"].map(str::to_owned);
        let written = github::write_noted("ラベルを足す", args, github::WriteOptions::repo("o/r")).await;
        written.map_err(|e| PluginError::user(e.message))?;
        let instance = self.instance.clone();
        gasho_plugin::spawn(async move {
            if let Some(screen) = gasho_plugin::screen_of(&instance) {
                screen.notify("足しました", Notice::default());
            }
        });
        Ok(())
    }
}

gasho_plugin::daemon_plugin!(Example);
