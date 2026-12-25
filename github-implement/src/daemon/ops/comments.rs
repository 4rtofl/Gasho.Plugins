// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the conversation needs of the body, the comments and the reviews besides gh's read of the item, which does not
//! tell which comments bots wrote (its authors are logins only), which reactions gh's login gave or who gave them, or the
//! pictures of the people: the node ids the changes name them by, those, and whether gh's login may change each comment,
//! and a pull request's threads of comments on lines of the code ([`crate::threads`]).

use std::collections::BTreeSet;

use gasho_plugin::ExecError;
use gasho_plugin::daemon::github::ReadOptions;
use gasho_plugin::gh::{filled, https_url, json_num, list, login, num, text};
use serde_json::{Map, Value, json};

use super::Answer;
use crate::args;
use crate::core::{ItemRead, failed, large};
use crate::detail::COMMENTS_MAX;
use crate::gh::{self, Kind, graphql_of, map, no_item, nodes};
use crate::threads::{self, threads_query};

/// GitHub's reactions, in the order GitHub shows them.
pub const REACTIONS: [&str; 8] = [
    "THUMBS_UP",
    "THUMBS_DOWN",
    "LAUGH",
    "HOORAY",
    "CONFUSED",
    "HEART",
    "ROCKET",
    "EYES",
];

// Twice the size the screen shows them at, for screens of 2x.
macro_rules! avatar {
    () => {
        "avatarUrl(size: 40)"
    };
}
// Reactors are bots, users, organizations and mannequins: all of them actors with a login. Who gave a reaction is read
// for the first 10, as GitHub's tooltip names them; it costs no more points.
macro_rules! groups {
    () => {
        "reactionGroups { content viewerHasReacted reactors(first: 10) { totalCount nodes { ... on Actor { login } } } }"
    };
}
macro_rules! subject {
    () => {
        concat!(
            "id author { __typename login ",
            avatar!(),
            " } assignees(first: 20) { nodes { login ",
            avatar!(),
            " } } ",
            groups!(),
            " comments(last: 100, before: $before) { pageInfo { hasPreviousPage startCursor } nodes { id url author { __typename login ",
            avatar!(),
            " } viewerDidAuthor viewerCanUpdate viewerCanDelete ",
            groups!(),
            " } }"
        )
    };
}
// GitHub counts the points of a query before it runs, so the reviews cost a point even of an issue unless left out.
const QUERY: &str = concat!(
    "query($owner: String!, $name: String!, $number: Int!, $before: String, $reviews: Boolean!) { repository(owner: $owner, name: $name) { issueOrPullRequest(number: $number) { ... on Issue { ",
    subject!(),
    " } ... on PullRequest { ",
    subject!(),
    " reviews(last: 100) @include(if: $reviews) { nodes { id url author { login ",
    avatar!(),
    " } comments { totalCount } ",
    groups!(),
    " } } reviewRequests(first: 20) @include(if: $reviews) { nodes { requestedReviewer { ... on Actor { login ",
    avatar!(),
    " } ... on Team { combinedSlug ",
    avatar!(),
    " } } } } ",
    threads_query!(avatar!()),
    " } } } }"
);

/// { repo, number, kind?, fresh? } → ConversationMeta. One GraphQL query per 100 comments, the latest ones as many as the
/// item's read keeps (1 point; 4 for the first of a pull request, which also reads its latest 100 reviews and 100
/// threads); read when the item's screen shows (its assignees and reviewers show the pictures too), not in the
/// background.
pub async fn comments(p: &Value) -> Answer {
    let item = ItemRead::of(p)?;
    let pull = match p.get("kind") {
        Some(kind) => Kind::arg(kind)? == Kind::Pulls,
        None => false,
    };
    let read = read(item, pull).await;
    read.map_err(failed(&format!("read the comments of #{}", item.number)))
}

/// `pull`: it is a pull request, whose latest reviews the first page reads.
async fn read(item: ItemRead<'_>, pull: bool) -> Result<Value, ExecError> {
    let (mut meta, mut before) = page(item, None, pull).await?;
    while let Some(cursor) = before.filter(|_| meta.comments.len() < COMMENTS_MAX) {
        let (older, next) = page(item, Some(&cursor), false).await?;
        meta.comments.splice(0..0, older.comments);
        for (who, picture) in older.avatars {
            meta.avatars.entry(who).or_insert(picture);
        }
        before = next;
    }
    Ok(json!({
        "id": meta.id,
        "reactions": meta.reactions,
        "comments": meta.comments,
        "reviews": meta.reviews,
        "avatars": meta.avatars,
    }))
}

struct Meta {
    /// The node id of the issue or pull request: what the body's reactions are given to.
    id: String,
    /// The body's.
    reactions: Value,
    /// Oldest first.
    comments: Vec<Value>,
    /// A pull request's latest ones.
    reviews: Vec<Value>,
    /// The pictures of the people the item's screen names, by login (a team's by org/slug): its author, its assignees,
    /// the reviewers asked, and the authors of the comments and reviews read. GitHub serves them to anyone, also those of
    /// a private repository's people, so the screen loads them itself.
    avatars: Map<String, Value>,
}

/// A page of the latest comments, before `before` (a cursor of the page after it), and the cursor of the page before it
/// when there is one.
async fn page(item: ItemRead<'_>, before: Option<&str>, reviews: bool) -> Result<(Meta, Option<String>), ExecError> {
    let mut args = graphql_of(item.repo, QUERY, item.number);
    args.extend(args!["-F", format!("reviews={reviews}")]);
    if let Some(before) = before {
        args.extend(args!["-f", format!("before={before}")]);
    }
    // The first page of a pull request holds its threads too.
    let options = if reviews { large() } else { ReadOptions::default() };
    let answer = gh::parse(&item.read(args, options).await?.stdout)?;
    parse(&answer["data"]["repository"]["issueOrPullRequest"]).ok_or_else(no_item)
}

fn see(avatars: &mut Map<String, Value>, who: &Value) {
    let name = text(&who["login"]).or_else(|| text(&who["combinedSlug"]));
    if let (Some(name), Some(picture)) = (name.filter(|n| !n.is_empty()), https_url(&who["avatarUrl"])) {
        avatars.insert(name.into(), picture.into());
    }
}

fn parse(subject: &Value) -> Option<(Meta, Option<String>)> {
    let id = filled(&subject["id"])?.to_owned();
    let mut avatars = Map::new();
    let author = &subject["author"];
    see(&mut avatars, author);
    // gh names the author of an item a GitHub App opened app/<login> (of its comments and reviews, <login>).
    if let Some(app) = filled(&author["login"]).filter(|_| author["__typename"] == "Bot") {
        let app = json!({ "login": format!("app/{app}"), "avatarUrl": author["avatarUrl"] });
        see(&mut avatars, &app);
    }
    let asked = nodes(&subject["reviewRequests"])
        .iter()
        .map(|r| &r["requestedReviewer"]);
    for who in nodes(&subject["assignees"]).iter().chain(asked) {
        see(&mut avatars, who);
    }
    let mut comments = Vec::new();
    for c in nodes(&subject["comments"]) {
        see(&mut avatars, &c["author"]);
        let (Some(url), Some(id)) = (filled(&c["url"]), filled(&c["id"])) else {
            continue;
        };
        let mine = |can: &str| c["viewerDidAuthor"] == true && c[can] == true;
        comments.push(json!({
            // What the screen finds the comment by, and what the changes name it by.
            "url": url,
            "id": id,
            "bot": c["author"]["__typename"] == "Bot",
            // gh's login wrote it, and GitHub lets it change or delete it now (not when the conversation is locked, …).
            "editable": mine("viewerCanUpdate"),
            "deletable": mine("viewerCanDelete"),
            "reactions": reactions(&c["reactionGroups"]),
        }));
    }
    let read = nodes(&subject["reviews"]);
    let ids: BTreeSet<&str> = read.iter().filter_map(|r| filled(&r["id"])).collect();
    let mut threads = threads::by_review(&subject["reviewThreads"], &ids, |who| see(&mut avatars, who));
    let mut reviews = Vec::new();
    for r in read {
        see(&mut avatars, &r["author"]);
        let Some(id) = filled(&r["id"]) else { continue };
        let of = threads.remove(id).unwrap_or_default();
        // Its comments on lines of the code, also those of threads not read.
        let line_comments = num(&r["comments"]["totalCount"]).unwrap_or(0.0);
        reviews.push(Value::from(map([
            ("id", Some(id.into())),
            ("reactions", Some(reactions(&r["reactionGroups"]))),
            ("lineComments", Some(json_num(line_comments))),
            ("threads", Some(of.threads.into())),
            ("replies", Some(of.replies.into())),
            ("url", filled(&r["url"]).map(Into::into)),
        ])));
    }
    let page = &subject["comments"]["pageInfo"];
    let before = filled(&page["startCursor"]).filter(|_| page["hasPreviousPage"] == true);
    let meta = Meta {
        id,
        reactions: reactions(&subject["reactionGroups"]),
        comments,
        reviews,
        avatars,
    };
    Some((meta, before.map(Into::into)))
}

/// Only the reactions someone gave, in GitHub's order: how many gave each, the first of them, and whether gh's login is
/// one of them.
fn reactions(groups: &Value) -> Value {
    let given = REACTIONS.iter().flat_map(|content| {
        let of = list(groups).iter().filter(move |g| g["content"] == **content);
        of.map(move |g| (*content, g))
    });
    let reactions = given.filter_map(|(content, g)| {
        let count = num(&g["reactors"]["totalCount"]).filter(|n| *n > 0.0)?;
        let users: Vec<&str> = nodes(&g["reactors"]).iter().filter_map(login).collect();
        Some(json!({
            "content": content,
            "count": json_num(count),
            "users": users,
            "mine": g["viewerHasReacted"] == true,
        }))
    });
    reactions.collect()
}
