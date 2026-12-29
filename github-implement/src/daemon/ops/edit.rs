// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The title, the body, the assignees and the labels of an issue or pull request.

use gasho_plugin::PluginError;
use gasho_plugin::gh::{list, number_or_text_arg, repo_arg, text};
use gasho_plugin::js;
use gasho_plugin::text::js_len;
use serde_json::Value;

use super::{Answer, changed, given};
use crate::args;
use crate::core::{ItemRead, failed, read_detail, write};
use crate::edit_was::{is_hash, text_hash};
use crate::gh::{Kind, is_name, text_arg};
use crate::text_file::TextFile;

/// { repo, kind, number, title?, body?, addAssignees?, removeAssignees?, addLabels?, removeLabels?, was? }. `was`
/// ({ title?, bodyHash? }) is the title, or the hash of the body, the screen's edit started from: GitHub's is read again
/// first, and the edit is refused when it is no longer that, as saving would undo what changed since (a session's
/// `gh pr edit`, a task list's checkbox).
pub async fn edit(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let kind = Kind::arg(&p["kind"])?;
    let number = number_or_text_arg(&p["number"])?;
    let was = given(p, "was").map(Was::arg).transpose()?.unwrap_or_default();
    let title = given(p, "title").map(|t| text_arg(t, "題", 256)).transpose()?;
    if title.is_some_and(|t| js::trim(t).is_empty()) {
        return Err(PluginError::user("題を空にはできません。"));
    }
    let body = given(p, "body").map(|b| text_arg(b, "本文", 65_536)).transpose()?;
    // Values go after "=" (--title=…), so that a text starting with "-" is never taken as a flag.
    let mut flags: Vec<String> = Vec::new();
    for (key, flag) in [("addAssignees", "add"), ("removeAssignees", "remove")] {
        let logins = logins_arg(given(p, key))?;
        flags.extend(logins.iter().map(|l| format!("--{flag}-assignee={l}")));
    }
    for (key, flag) in [("addLabels", "add"), ("removeLabels", "remove")] {
        let labels = labels_arg(given(p, key))?;
        flags.extend(labels.iter().map(|l| format!("--{flag}-label={}", csv_value(l))));
    }
    let item = ItemRead {
        repo,
        number,
        fresh: true,
    };
    was.check(item, kind).await?;

    let run = async {
        let mut args = args![kind.cmd(), "edit", number, "--repo", repo];
        args.extend(title.map(|t| format!("--title={t}")));
        let file = body.map(TextFile::new).transpose()?;
        args.extend(file.as_ref().map(|f| format!("--body-file={}", f.path())));
        args.extend(flags);
        write(repo, args).await
    };
    changed(&format!("edit {} #{number}", kind.as_str()), run.await)
}

/// One value of a flag that gh reads as CSV: without the quotes, it refuses a name with a quote in it (bug "a").
fn csv_value(v: &str) -> String {
    format!("\"{}\"", v.replace('"', "\"\""))
}

/// Logins, or "@me"; one of Enterprise Managed Users has an underscore.
fn logins_arg(v: Option<&Value>) -> Result<Vec<&str>, PluginError> {
    let is_login = |l: &str| l == "@me" || is_name(l, 39, "_-");
    texts_arg(v, 20, is_login).ok_or_else(|| PluginError::user("担当者の指定が正しくありません。"))
}

fn labels_arg(v: Option<&Value>) -> Result<Vec<&str>, PluginError> {
    let is_label = |l: &str| !js::trim(l).is_empty() && js_len(l) <= 100 && !l.contains(['\n', '\r', ',']);
    texts_arg(v, 50, is_label).ok_or_else(|| PluginError::user("ラベルの指定が正しくありません。"))
}

/// Up to `max` texts, each of which `is_one`; none when nothing is given.
pub fn texts_arg(v: Option<&Value>, max: usize, is_one: impl Fn(&str) -> bool) -> Option<Vec<&str>> {
    let Some(v) = v else { return Some(Vec::new()) };
    if !v.is_array() || list(v).len() > max {
        return None;
    }
    list(v).iter().map(|t| text(t).filter(|t| is_one(t))).collect()
}

/// What an edit started from; only what it edits. The title is only compared, so it has no limit of length: GitHub's
/// may be longer than a new one may be ([`text_arg`] counts UTF-16 units, two for an emoji).
#[derive(Default)]
struct Was<'a> {
    title: Option<&'a str>,
    body_hash: Option<&'a str>,
}

impl<'a> Was<'a> {
    fn arg(v: &'a Value) -> Result<Self, PluginError> {
        if !v.is_object() && !v.is_array() {
            return Err(PluginError::user("編集を始めたときの値の指定が正しくありません。"));
        }
        let title = given(v, "title")
            .map(|t| text(t).ok_or_else(|| PluginError::user("編集を始めたときの題の指定が正しくありません。")));
        let body_hash = given(v, "bodyHash").map(|h| {
            text(h)
                .filter(|h| is_hash(h))
                .ok_or_else(|| PluginError::user("編集を始めたときの本文の指定が正しくありません。"))
        });
        Ok(Self {
            title: title.transpose()?,
            body_hash: body_hash.transpose()?,
        })
    }

    /// Refuses the edit when GitHub has something else now.
    async fn check(&self, item: ItemRead<'_>, kind: Kind) -> Result<(), PluginError> {
        if self.title.is_none() && self.body_hash.is_none() {
            return Ok(());
        }
        // The screen's own read, made fresh: when the edit is refused, gasho-daemon already holds the changed item for
        // the screen's read right after, which then shows the change. A read with other args would leave the old one kept.
        let now = read_detail(item, kind).await;
        let now = now.map_err(failed(&format!("read {} #{}", kind.as_str(), item.number)))?;
        if self.title.is_some_and(|t| now["title"] != t) {
            return Err(PluginError::user(
                "編集を始めたあとに、GitHub で題が変わりました。保存していません。読み直した題を確かめてください。",
            ));
        }
        let body = text(&now["body"]).unwrap_or_default();
        if self.body_hash.is_some_and(|h| text_hash(body) != h) {
            return Err(PluginError::user(
                "画面に読み込んだあとに、GitHub で本文が変わりました。保存していません。読み直した本文を確かめてください。",
            ));
        }
        Ok(())
    }
}
