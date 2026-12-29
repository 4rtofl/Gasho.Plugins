// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The instructions sent to the sessions in the worktree of a pull request: a template, with how to post the review added
//! at its end, so that a template changed in the settings never loses the verdict; and what "マージしてもらう", "差し戻す"
//! and, on my own pull request, "修正してもらう" ask. Every value in them is what GitHub said to this working server right
//! before they were sent.

use gasho_plugin::daemon::host;
use gasho_plugin::js;
use serde::{Deserialize, Serialize};

use crate::daemon::gh::Pr;
use crate::daemon::verdict::Mark;
use crate::verdict::same_head;

/// The heading of the comments the Agent posts: they go out under my GitHub account.
const REVIEW_HEADING: &str = "## 🤖 Agent によるレビュー";

/// What a button of a pull request asks the Agent in its worktree.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Ask {
    Merge,
    SendBack,
    Fix,
}

impl Ask {
    /// The effort level its session is switched to: a merge and a send-back only follow steps, so they need no more than
    /// medium; mending the code keeps the session's (the review's high, unless changed since).
    pub fn effort(self) -> Option<&'static str> {
        (self != Self::Fix).then_some("medium")
    }

    /// What the verdict of a pull request calls for, with its mark: that of the head there is now.
    pub fn of(pr: &Pr) -> Option<(Self, &Mark)> {
        let mark = pr.mark.as_ref()?;
        if pr.state != "open" || !same_head(&mark.sha, pr.head.as_deref()) {
            return None;
        }
        let time = |at: &Option<String>| at.as_deref().and_then(js::time);
        let ask = match mark.verdict {
            "mergeable" => Self::Merge,
            // GitHub lets no one request changes on their own pull request: the Agent mends it instead.
            _ if pr.own => Self::Fix,
            // I requested changes after the review's comment: it is done.
            _ if time(&pr.changes_requested_at) >= time(&mark.at) && pr.changes_requested_at.is_some() => return None,
            _ => Self::SendBack,
        };
        Some((ask, mark))
    }
}

/// How "マージしてもらう" merges, by the settings of this working server.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeOptions {
    /// "merge", "squash" or "rebase".
    pub method: &'static str,
    /// The head branch is deleted after the merge (never one in a fork).
    pub delete_branch: bool,
}

impl MergeOptions {
    pub fn now() -> Self {
        let settings = host::settings();
        let method = settings.get("mergeMethod").and_then(|m| m.as_str());
        Self {
            method: match method {
                Some("squash") => "squash",
                Some("rebase") => "rebase",
                _ => "merge",
            },
            delete_branch: settings.get("deleteBranch").is_none_or(|d| d != false),
        }
    }
}

/// The branch of its head, with whose fork it is in.
fn head_name(pr: &Pr) -> String {
    match &pr.head_owner {
        Some(owner) if pr.fork => format!("{owner}:{}", pr.branch),
        _ => pr.branch.clone(),
    }
}

/// A gh command on the pull request.
fn gh(pr: &Pr, args: &str) -> String {
    format!("gh {} --repo {}", args.replace("{n}", &pr.number.to_string()), pr.repo)
}

/// The first placeholder of `text`: what is before it, its name, and what is after it.
fn placeholder(text: &str) -> Option<(&str, &str, &str)> {
    text.match_indices('{').find_map(|(at, _)| {
        let (name, after) = text[at + 1..].split_once('}')?;
        let known = ["number", "title", "branch", "url"].contains(&name);
        known.then_some((&text[..at], name, after))
    })
}

/// A template's body for a pull request. Each placeholder is replaced once, so a title holding "{url}" stays as it is. A
/// value that would start what is sent loses its leading spaces and symbols: Claude Code takes the text sent, trimmed,
/// as a command when it starts with "/", or a shell command with "!", and a title or a branch is anyone's words. What the
/// template itself starts with is kept; its text after a value that came to nothing would start it in the value's place,
/// so that loses them too.
fn fill(body: &str, pr: &Pr) -> String {
    fn lead(text: &str) -> &str {
        text.trim_start_matches(|c: char| !c.is_alphanumeric())
    }
    let is_blank = |out: &str| js::trim(out).is_empty();
    let mut out = String::new();
    let (mut rest, mut is_first) = (body, true);
    loop {
        let found = placeholder(rest);
        let text = found.map_or(rest, |(before, ..)| before);
        out.push_str(if !is_first && is_blank(&out) { lead(text) } else { text });
        let Some((_, name, after)) = found else { return out };
        let value = match name {
            "number" => pr.number.to_string(),
            "title" => pr.title.clone(),
            "branch" => head_name(pr),
            _ => pr.url.clone(),
        };
        out.push_str(if is_blank(&out) { lead(&value) } else { &value });
        (rest, is_first) = (after, false);
    }
}

/// What a session is sent to review: the template, then how to post the review with its mark, whatever the template says.
pub fn review(template: &str, pr: &Pr) -> String {
    let comment = gh(pr, "pr comment {n} --body-file <ファイル>");
    let head = gh(pr, "pr view {n} --json headRefOid -q .headRefOid");
    let how = [
        "",
        "---",
        "まず、Pull request の説明と、紐づく Issue の完了の条件を読んで、この Pull request の範囲を確かめてください。完了の条件は、書かれている以上に広げて解釈しないでください。",
        "次のどちらかに当たるものを、範囲内の指摘とします。",
        "- この Pull request が変更した内容の問題と、その変更で新しく起きる問題。変更していないコードで起きるものや、いまの main と合わせたときに起きるものも含みます。",
        "- Pull request の説明や Issue の完了の条件に書かれたことを満たしていないこと。前からある不具合でも、完了の条件に書かれていれば範囲内です。",
        "どちらにも当たらないものは範囲外です。High・Medium・Low には入れず、`### 範囲外（参考）` の見出しに短く書いてください。この Pull request での修正は求めません。",
        "",
        "範囲内の指摘は、次の基準で High・Medium・Low のどれかに分けてください。",
        "- High: マージすると実害が出るもの。バグ、データの消失、セキュリティの問題、既存の機能の破壊、ビルドやテストの失敗などです。",
        "- Medium: 直したほうがよいが、マージを止めるほどではないもの。保守しにくい実装、足りないテスト、影響の小さい特殊な場合の扱い、説明と実装のずれなどです。",
        "- Low: 好みや細かい改善。名前、書き方、コメントの言い回しなどです。",
        "- High か Medium かで迷ったら、どんな条件で何が起きるかを具体的に書けるかで決めます。書ければ High、書けなければ Medium です。",
        "",
        &format!(
            "レビューが終わったら、結果を Pull request #{} のコメントとして投稿してください（`{comment}`）。",
            pr.number
        ),
        &format!("- コメントは私の GitHub アカウントで投稿されるので、1行目を「{REVIEW_HEADING}」にしてください。"),
        "- 指摘は `### High`・`### Medium`・`### Low`・`### 範囲外（参考）` の4つの見出しに分けて書いてください。指摘がない見出しには「なし」と書きます。",
        &format!(
            "- 最後の行に、次の印をそのまま1行で入れてください。verdict は、High の指摘が1件以上あれば changes、High の指摘がなければ mergeable にします（Medium・Low だけのときも、指摘がないときも mergeable です）。範囲外（参考）の指摘は verdict に含めません。sha は、レビューした head の commit の SHA（40桁）です。`{head}` で確かめてください。"
        ),
        "  `<!-- gasho-review verdict=mergeable sha=<SHA> -->`",
        "- approve や request changes のレビューは付けないでください（あとで頼みます）。",
    ];
    format!("{}\n{}", fill(template, pr), how.join("\n"))
}

/// Take in the base on a conflict, wait for the checks, approve (not my own: GitHub does not let me), then merge. The
/// approval comes after the conflict, so that a resolution that changes the content leaves none.
fn merge(pr: &Pr, mark: &Mark, how: &MergeOptions) -> String {
    let Pr {
        repo, branch, title, ..
    } = pr;
    let mergeable = gh(pr, "pr view {n} --json mergeable,mergeStateStatus");
    let conflict = if !pr.fork || pr.own || pr.can_modify {
        format!(
            "あれば、この worktree で base のブランチを取り込み（rebase ではなく merge）、解決して、head のブランチ（{branch}）に push します。解決で変更の中身が変わったとき（どちらかの側の変更を書き換えた・捨てた・足したとき）は、マージせずに、何をどう解決したかを Pull request にコメントして、ここで終わりにしてください（もう一度レビューします）。"
        )
    } else {
        "この Pull request の head には push できないので、コンフリクトがあれば、マージせずに、そのことを伝えて終わりにしてください。".into()
    };
    let approve = if pr.own {
        "これは私の Pull request なので、approve はできません。approve せずに進めてください。".into()
    } else {
        format!(
            "`{}` で approve します。本文は、レビューの結果を1〜3行に要約したものにしてください。",
            gh(pr, "pr review {n} --approve --body-file <ファイル>")
        )
    };
    // A ruleset that asks for an approval blocks my own pull request, which only I could approve; a bypass (`--admin`)
    // is how it merges. The checks were waited for above, so the bypass skips only the approval.
    let (admin, blocked) = if pr.own {
        (
            " --admin",
            "自分の Pull request には approve が付けられず、ブランチのルールで止められるので、`--admin` でルールを迂回します（チェックは前の手順で通っています）。迂回する権限が無いと言われたら、マージせずに、そのことを伝えて終わりにしてください。",
        )
    } else {
        (
            "",
            "approve してもブランチのルールで止められたときは（`--admin` は使わずに）、マージせずに、何が足りないと言われたかを伝えて終わりにしてください。",
        )
    };
    let command = gh(
        pr,
        &format!("pr merge {{n}} --{}{admin} --match-head-commit <SHA>", how.method),
    );
    let mut steps = vec![
        format!("base とのコンフリクトがあるか確かめます（`{mergeable}`）。{conflict}"),
        format!(
            "チェックが終わるのを待ちます（`{}`）。失敗したチェックがあれば、マージせずに、どれが失敗したかを伝えて終わりにしてください。",
            gh(pr, "pr checks {n} --watch")
        ),
        approve,
        format!(
            "`{command}` でマージします。SHA は、push しなかったときはレビューした {}、コンフリクトを解決して push したときは、その commit です。{blocked}head が違うと言われたら（ほかの人が push した）、マージせずに、そのことを伝えて終わりにしてください。",
            mark.sha
        ),
    ];
    if how.delete_branch && !pr.fork {
        steps.push(format!(
            "マージできたら、`gh api -X DELETE repos/{repo}/git/refs/heads/{branch}` で GitHub の head のブランチを消します（ローカルのブランチと worktree はそのままにしてください）。"
        ));
    }
    steps.push("終わったら、どうなったかを短く伝えてください。".into());
    let mut lines = vec![
        format!(
            "{} の Pull request #{}「{title}」をマージしてください。レビューの結果は {} のコメントです。",
            pr.url, pr.number, mark.url
        ),
        String::new(),
    ];
    lines.extend(steps.iter().enumerate().map(|(i, s)| format!("{}. {s}", i + 1)));
    lines.join("\n")
}

/// A review posted before the severities holds none: what it asked to mend is what must be mended.
const UNGRADED_REVIEW: &str = "コメントの指摘が High・Medium・Low に分かれていないとき（この分け方を始める前のレビュー）は、直すとされた点をすべて High の指摘として扱ってください。";

/// Request changes, from the review's comment.
fn send_back(pr: &Pr, mark: &Mark) -> String {
    let request = gh(pr, "pr review {n} --request-changes --body-file <ファイル>");
    [
        &format!("{} の Pull request #{}「{}」を差し戻してください。", pr.url, pr.number, pr.title),
        &format!(
            "{} のレビュー結果のコメントを元に、`{request}` で request changes のレビューを付けます。本文には、必ず直してほしい点として High の指摘を要約して書き、そのコメントへのリンクも入れてください。Medium・Low の指摘があれば、High とは分けて「参考」の見出しの下に、直さなくてもマージを止めないものとして書いてください。「範囲外（参考）」の指摘は、本文に入れないでください。",
            mark.url
        ),
        UNGRADED_REVIEW,
        "自分で直したり push したりはしないでください。終わったら、そのことを短く伝えてください。",
    ]
    .join("\n")
}

/// My own pull request cannot get request changes, so the Agent mends it instead.
fn fix(pr: &Pr, mark: &Mark) -> String {
    [
        &format!(
            "{} の Pull request #{}「{}」は私の Pull request なので、差し戻す代わりに直してください。",
            pr.url, pr.number, pr.title
        ),
        &format!(
            "{} のレビュー結果のコメントにある High の指摘をすべて、この worktree で直して commit し、head のブランチ（{}）に push します。",
            mark.url, pr.branch
        ),
        "Medium・Low の指摘は直さなくてかまいません。「範囲外（参考）」の指摘は、この Pull request では直さないでください。",
        UNGRADED_REVIEW,
        "push したあとは、もう一度レビューするまでマージしないでください。終わったら、何を直したかを短く伝えてください。",
    ]
    .join("\n")
}

/// What a button asks, for a pull request with the mark of its review.
pub fn ask(ask: Ask, pr: &Pr, mark: &Mark) -> String {
    match ask {
        Ask::Merge => merge(pr, mark, &MergeOptions::now()),
        Ask::SendBack => send_back(pr, mark),
        Ask::Fix => fix(pr, mark),
    }
}
