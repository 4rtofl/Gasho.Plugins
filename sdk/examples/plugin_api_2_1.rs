// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A daemon part that uses all that plugin API 2.1 added, for scripts/test/component.test.ts, which builds it as a
//! component and checks it as a release does (scripts/component.ts).

use gasho_plugin::PluginError;
use gasho_plugin::daemon::{Call, DaemonPlugin, files, github, sessions};
use gasho_plugin::view::NoViews;

struct Example;

impl DaemonPlugin for Example {
    type View = NoViews;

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
            _ => {
                sessions::can_ask_copy(&id).map_err(PluginError::User)?;
                sessions::ask_copy(&id, "?", sessions::AskOptions::default())?
                    .answer()
                    .await
            }
        }
    }
}

gasho_plugin::daemon_plugin!(Example);
