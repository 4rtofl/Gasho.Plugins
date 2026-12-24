// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The changes that are one command of gh each.

use gasho_plugin::gh::{all_text, branch_arg, number_or_text_arg, repo_arg, text};
use gasho_plugin::js;
use gasho_plugin::text::js_len;
use gasho_plugin::{ExecError, PluginError};
use serde_json::{Map, Value, json};

use super::edit::texts_arg;
use super::{Answer, changed, given, yes_arg};
use crate::args;
use crate::core::{failed, write};
use crate::gh::{Kind, is_name, own_words, text_arg};

/// Close or reopen: { repo, kind, number, action: "close" | "reopen", reason?: "completed" | "not_planned" }. An issue
/// closes as done (completed) or as not planned; a pull request just closes.
pub async fn state(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let kind = Kind::arg(&p["kind"])?;
    let number = number_or_text_arg(&p["number"])?;
    let action = text(&p["action"]).filter(|a| matches!(*a, "close" | "reopen"));
    let action = action.ok_or_else(|| PluginError::user("閉じるか開き直すかの指定が正しくありません。"))?;
    let reason = given(p, "reason").map(|r| match text(r) {
        Some("completed") => Ok("completed"),
        Some("not_planned") => Ok("not planned"),
        _ => Err(PluginError::user("閉じる理由の指定が正しくありません。")),
    });
    let reason = reason
        .transpose()?
        .filter(|_| action == "close" && kind == Kind::Issues);
    let mut args = args![kind.cmd(), action, number, "--repo", repo];
    args.extend(reason.map(|r| format!("--reason={r}")));
    changed(
        &format!("{action} {} #{number}", kind.as_str()),
        write(repo, args).await,
    )
}

/// Locks the conversation (lock: true), so that only those with write access can comment, with a reason or none; or
/// unlocks it (lock: false): { repo, kind, number, lock, reason? }.
pub async fn lock(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let kind = Kind::arg(&p["kind"])?;
    let number = number_or_text_arg(&p["number"])?;
    let locks = yes_arg(&p["lock"], "ロックするかの指定が正しくありません。")?;
    let reason = given(p, "reason").map(|r| {
        text(r)
            .filter(|r| matches!(*r, "off_topic" | "too_heated" | "resolved" | "spam"))
            .ok_or_else(|| PluginError::user("ロックの理由の指定が正しくありません。"))
    });
    let reason = reason.transpose()?.filter(|_| locks);
    let action = if locks { "lock" } else { "unlock" };
    let mut args = args![kind.cmd(), action, number, "--repo", repo];
    args.extend(reason.map(|r| format!("--reason={r}")));
    changed(&format!("{action} #{number}"), write(repo, args).await)
}

/// Pins an issue to the top of its repository's issues (pin: true; GitHub allows 3), or unpins it (pin: false):
/// { repo, number, pin }.
pub async fn pin(p: &Value) -> Answer {
    let (repo, number) = item(p)?;
    let pins = yes_arg(&p["pin"], "ピン留めするかの指定が正しくありません。")?;
    let action = if pins { "pin" } else { "unpin" };
    let done = write(repo, args!["issue", action, number, "--repo", repo]).await;
    changed(&format!("{action} #{number}"), done)
}

/// Moves an issue to another repository of the same owner: { repo, number, to } → { url?, number? } of the issue in
/// `to`, where it has a number of its own. Afterwards GitHub's GraphQL (and so `gh issue view`) no longer finds the old
/// number, and the screen says where it went.
pub async fn transfer(p: &Value) -> Answer {
    let (repo, number) = item(p)?;
    let to = repo_arg(&p["to"])?;
    if to.eq_ignore_ascii_case(repo) {
        return Err(PluginError::user("移す先が、いまのリポジトリと同じです。"));
    }
    let owner = |repo: &str| repo.split('/').next().unwrap_or_default().to_ascii_lowercase();
    if owner(to) != owner(repo) {
        return Err(PluginError::user("Issue は、同じ owner のリポジトリにだけ移せます。"));
    }
    let moved = write(repo, args!["issue", "transfer", number, to, "--repo", repo]).await;
    let printed = moved.map_err(failed(&format!("transfer #{number} to {to}")))?;
    Ok(moved_to(&printed, to).into())
}

/// Where the issue went; gh prints its new address.
fn moved_to(printed: &str, to: &str) -> Map<String, Value> {
    let start = format!("https://github.com/{to}/issues/");
    let moved = printed.split('\n').map(js::trim).find_map(|line| {
        let (page, number) = line.split_at_checked(start.len())?;
        let is_number = (1..=9).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit());
        let number: u32 = number.parse().ok()?;
        (is_number && page.eq_ignore_ascii_case(&start)).then(|| json!({ "url": line, "number": number }))
    });
    match moved {
        Some(Value::Object(moved)) => moved,
        _ => Map::new(),
    }
}

/// The branch a pull request merges into: { repo, number, base }.
pub async fn base(p: &Value) -> Answer {
    let (repo, number) = item(p)?;
    let base = branch_arg(&p["base"])?.ok_or_else(|| PluginError::user("base のブランチを選んでください。"))?;
    let args = args!["pr", "edit", number, "--repo", repo, format!("--base={base}")];
    changed(&format!("change the base of #{number}"), write(repo, args).await)
}

/// A pull request ready for review (ready: true), or back to a draft (ready: false): { repo, number, ready }.
pub async fn ready(p: &Value) -> Answer {
    let (repo, number) = item(p)?;
    let is_ready = yes_arg(&p["ready"], "Draft にするかの指定が正しくありません。")?;
    let mut args = args!["pr", "ready", number, "--repo", repo];
    if !is_ready {
        args.push("--undo".into());
    }
    let what = if is_ready { "ready" } else { "draft" };
    changed(&format!("mark #{number} {what}"), write(repo, args).await)
}

/// Asks for reviews, or takes the requests back: { repo, number, add?: string[], remove?: string[] }, each a login or a
/// team as org/slug. A review already sent stays.
pub async fn reviewers(p: &Value) -> Answer {
    let (repo, number) = item(p)?;
    // An organization's name never has the underscore that a login of Enterprise Managed Users has.
    let is_reviewer = |r: &str| match r.split_once('/') {
        None => is_name(r, 39, "_-"),
        Some((org, team)) => is_name(org, 39, "-") && is_name(team, 100, "._-"),
    };
    let arg = |key: &str| {
        texts_arg(given(p, key), 20, is_reviewer)
            .ok_or_else(|| PluginError::user("レビュアーの指定が正しくありません。"))
    };
    let (add, remove) = (arg("add")?, arg("remove")?);
    if add.is_empty() && remove.is_empty() {
        return Err(PluginError::user("レビュアーの指定がありません。"));
    }
    let mut args = args!["pr", "edit", number, "--repo", repo];
    args.extend(add.iter().map(|r| format!("--add-reviewer={r}")));
    args.extend(remove.iter().map(|r| format!("--remove-reviewer={r}")));
    changed(&format!("change the reviewers of #{number}"), write(repo, args).await)
}

/// Merges a pull request's base into its head on GitHub, as GitHub's "Update branch" does: { repo, number }. A worktree
/// of the head gets the merge with git pull.
pub async fn update_branch(p: &Value) -> Answer {
    let (repo, number) = item(p)?;
    let done = write(repo, args!["pr", "update-branch", number, "--repo", repo]).await;
    changed(&format!("update the branch of #{number}"), done)
}

/// Sets the milestone of an issue or pull request by its number, or takes it off (null): { repo, number, milestone }.
/// GitHub's REST API takes a pull request as an issue here, so one call does both kinds.
pub async fn milestone(p: &Value) -> Answer {
    let (repo, number) = item(p)?;
    // -F turns "null" into JSON null, which takes the milestone off.
    let milestone = match given(p, "milestone") {
        Some(Value::Null) => "null".into(),
        m => number_or_text_arg(m.unwrap_or(&Value::Null))?.to_string(),
    };
    let args = args![
        "api",
        "--method",
        "PATCH",
        format!("repos/{repo}/issues/{number}"),
        "-F",
        format!("milestone={milestone}"),
        "--silent",
    ];
    changed(&format!("set the milestone of #{number}"), write(repo, args).await)
}

/// A new label of the repository: { repo, name, color, description? }, with what GitHub takes as one (a name of 50
/// characters at most) and "edit" can put on (no ","). The screen puts it on the item with "edit" next.
pub async fn create_label(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let name = js::trim(text_arg(&p["name"], "ラベルの名前", 50)?);
    if name.is_empty() || name.contains(['\n', '\r', ',']) {
        return Err(PluginError::user(
            "ラベルの名前を入れてください（「,」と改行は使えません）。",
        ));
    }
    let color = text(&p["color"]).filter(|c| js_len(c) == 6 && c.bytes().all(|b| b.is_ascii_hexdigit()));
    let color =
        color.ok_or_else(|| PluginError::user("ラベルの色は 16 進数 6 桁（例: 1d76db）で指定してください。"))?;
    let description = given(p, "description").map(|d| text_arg(d, "ラベルの説明", 100));
    let description = js::trim(description.transpose()?.unwrap_or_default());
    let lines = description.split(['\n', '\r']).filter(|l| !l.is_empty());
    let description = lines.collect::<Vec<_>>().join(" ");
    // Each value goes after "name=" and the like, so that a name starting with "-" is never taken as a flag. No
    // --silent: GitHub says why it refused (already_exists) in the body, on stdout.
    let mut args = args![
        "api",
        "--method",
        "POST",
        format!("repos/{repo}/labels"),
        "-f",
        format!("name={name}"),
        "-f",
        format!("color={}", color.to_ascii_lowercase()),
    ];
    if !description.is_empty() {
        args.extend(args!["-f", format!("description={description}")]);
    }
    let already = |e: ExecError| {
        if all_text(&e).contains("already_exists") {
            return own_words(&format!(
                "ラベル「{name}」は、もうあります（大文字と小文字は区別されません）。"
            ));
        }
        e
    };
    let done = write(repo, args).await.map_err(already);
    changed(&format!("create the label {name}"), done)
}

fn item(p: &Value) -> Result<(&str, u32), PluginError> {
    Ok((repo_arg(&p["repo"])?, number_or_text_arg(&p["number"])?))
}
