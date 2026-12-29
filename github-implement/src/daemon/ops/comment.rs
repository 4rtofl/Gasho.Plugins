// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A new comment, a comment's new text or its end, and the reactions. A comment is named by its node id, which the read
//! of the comments gives ([`super::comments`]).

use gasho_plugin::daemon::github;
use gasho_plugin::gh::{number_or_text_arg, repo_arg, text};
use gasho_plugin::{PluginError, js};
use serde_json::Value;

use super::comments::REACTIONS;
use super::{Answer, changed, given, parsed, yes_arg};
use crate::args;
use crate::core::{ItemRead, aged, failed, read_detail, write};
use crate::edit_was::{is_hash, text_hash};
use crate::gh::{Kind, is_node_id, mutation, text_arg};
use crate::text_file::TextFile;

/// { repo, kind, number, body }.
pub async fn comment(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let kind = Kind::arg(&p["kind"])?;
    let number = number_or_text_arg(&p["number"])?;
    let body = body_arg(p, "コメントが空です。")?;
    let run = async {
        let file = TextFile::new(body)?;
        let file = format!("--body-file={}", file.path());
        write(repo, args![kind.cmd(), "comment", number, "--repo", repo, file]).await
    };
    changed(&format!("comment on {} #{number}", kind.as_str()), run.await)
}

fn body_arg<'a>(p: &'a Value, empty: &str) -> Result<&'a str, PluginError> {
    let body = text_arg(&p["body"], "コメント", 65_536)?;
    if js::trim(body).is_empty() {
        return Err(PluginError::user(empty));
    }
    Ok(body)
}

/// { repo, id, body, was?, kind?, number? }. `was` ({ bodyHash }) is the hash of the comment the screen's change started
/// from: the comment is read again first, and the change refused when it is no longer that, as saving would undo what
/// changed since (a press of a task list's checkbox on a comment edited elsewhere). `kind` and `number`, of the item,
/// are needed with it.
pub async fn edit(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let id = node_id_arg(&p["id"])?;
    let body = body_arg(p, "コメントを空にはできません。消すときは削除してください。")?;
    let was = given(p, "was").map(|was| {
        text(&was["bodyHash"])
            .filter(|h| is_hash(h))
            .ok_or_else(|| PluginError::user("変える前のコメントの指定が正しくありません。"))
    });
    if let Some(hash) = was.transpose()? {
        check_unchanged(p, repo, id, hash).await?;
    }
    const EDIT: &str = "mutation($id: ID!, $body: String!) { updateIssueComment(input: { id: $id, body: $body }) { issueComment { id } } }";
    let run = async {
        let file = TextFile::new(body)?;
        let mut args = mutation(EDIT, &[("id", id)]);
        // gh reads the file for a field given so.
        args.extend(args!["-F", format!("body=@{}", file.path())]);
        write(repo, args).await
    };
    changed("edit a comment", run.await)
}

/// Refuses the change when the comment is not the one of `hash` on GitHub now (1 point).
async fn check_unchanged(p: &Value, repo: &str, id: &str, hash: &str) -> Result<(), PluginError> {
    const BODY: &str = "query($id: ID!) { node(id: $id) { ... on IssueComment { body } } }";
    let kind = Kind::arg(&p["kind"])?;
    let number = number_or_text_arg(&p["number"])?;
    let now = github::read(mutation(BODY, &[("id", id)]), aged(repo, 0.0)).await;
    let now = parsed(&now.map_err(failed("read a comment"))?.stdout)?;
    let now = text(&now["data"]["node"]["body"]);
    if now.is_some_and(|now| text_hash(now) == hash) {
        return Ok(());
    }
    // The screen reads the item again after a refusal: made fresh here, that read shows the comment as it is now.
    let item = ItemRead {
        repo,
        number,
        fresh: true,
    };
    let _ = read_detail(item, kind)
        .await
        .map_err(failed(&format!("read {} #{number}", kind.as_str())));
    Err(PluginError::user(match now {
        None => "GitHub でコメントが見つかりませんでした。消されたかもしれません。保存していません。",
        Some(_) => {
            "画面に読み込んだあとに、GitHub でコメントが変わりました。保存していません。読み直したコメントを確かめてください。"
        }
    }))
}

/// { repo, id }. GitHub cannot bring it back.
pub async fn delete(p: &Value) -> Answer {
    const DELETE: &str = "mutation($id: ID!) { deleteIssueComment(input: { id: $id }) { clientMutationId } }";
    let repo = repo_arg(&p["repo"])?;
    let id = node_id_arg(&p["id"])?;
    changed("delete a comment", write(repo, mutation(DELETE, &[("id", id)])).await)
}

/// Gives a reaction to the body or a comment, or takes it back: { repo, subject, content, add }, with the node id of the
/// issue, pull request or comment and one of [`REACTIONS`].
pub async fn reaction(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let subject = node_id_arg(&p["subject"])?;
    let content = text(&p["content"]).filter(|c| REACTIONS.contains(c));
    let content = content.ok_or_else(|| PluginError::user("リアクションの種類が正しくありません。"))?;
    let (what, field) = match yes_arg(&p["add"], "付けるか外すかの指定が正しくありません。")? {
        true => ("add", "addReaction"),
        false => ("remove", "removeReaction"),
    };
    let query = format!(
        "mutation($subject: ID!, $content: ReactionContent!) {{ {field}(input: {{ subjectId: $subject, content: $content }}) {{ reaction {{ content }} }} }}"
    );
    let args = mutation(&query, &[("subject", subject), ("content", content)]);
    changed(&format!("{what} a reaction"), write(repo, args).await)
}

fn node_id_arg(v: &Value) -> Result<&str, PluginError> {
    text(v)
        .filter(|id| id.len() >= 4 && is_node_id(id))
        .ok_or_else(|| PluginError::user("コメントなどの指定が正しくありません。"))
}
