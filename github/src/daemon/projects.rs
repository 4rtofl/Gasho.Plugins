// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! GitHub Projects of a repository: those linked to it and the other ones of its owner (one GraphQL query, open and
//! closed ones apart, so that many closed ones do not leave open ones out), and one of them as a board: its single
//! select and iteration fields (what the columns can be made of) and its items with the options or iterations chosen in
//! them, read 100 at a time. gh's login needs read:project; without it, the answer says how to add it.
//! The owner is read as the repository's: `repository(owner:, name:)` still finds a repository by the name its clone's
//! origin says after its owner was renamed, while `repositoryOwner(login:)` finds no one by the old login.

use gasho_plugin::ExecError;
use gasho_plugin::daemon::github::ReadOptions;
use gasho_plugin::gh::{all_text, filled as text, github_url, list, num};
use serde_json::{Map, Value, json};

use crate::args;
use crate::gh::{filled, map, missing, nonzero, or_empty, read, read_json};

/// Pages of 100 items read per board.
const BOARD_PAGES: usize = 5;

/// The open or the closed projects (the first 50) of a repository or an owner.
macro_rules! projects_of {
    ($state:literal) => {
        concat!(
            $state,
            r#": projectsV2(first: 50, query: "is:"#,
            $state,
            r#"", orderBy: { field: UPDATED_AT, direction: DESC }) { totalCount nodes "#,
            "{ number title url closed shortDescription updatedAt items { totalCount } } }"
        )
    };
}

const PROJECTS_QUERY: &str = concat!(
    "query($owner: String!, $name: String!) {
  repository(owner: $owner, name: $name) {
    ",
    projects_of!("open"),
    "
    ",
    projects_of!("closed"),
    "
    owner {
      login
      ... on ProjectV2Owner {
        ",
    projects_of!("open"),
    "
        ",
    projects_of!("closed"),
    "
      }
    }
  }
}"
);

const BOARD_QUERY: &str = "query($owner: String!, $name: String!, $number: Int!, $cursor: String) {
  repository(owner: $owner, name: $name) {
    nameWithOwner
    owner {
      ... on ProjectV2Owner {
        projectV2(number: $number) {
          number title url closed shortDescription
          fields(first: 50) {
            nodes { __typename ... on ProjectV2SingleSelectField { id name options { id name color } } ... on ProjectV2IterationField { id name configuration { iterations { id title startDate } completedIterations { id title startDate } } } }
          }
          views(first: 20) {
            nodes { layout verticalGroupByFields(first: 1) { nodes { ... on ProjectV2SingleSelectField { id } ... on ProjectV2IterationField { id } } } }
          }
          items(first: 100, after: $cursor) {
            pageInfo { hasNextPage endCursor }
            nodes {
              id type isArchived
              content {
                __typename
                ... on Issue { number title url state stateReason repository { nameWithOwner } assignees(first: 5) { nodes { login } } }
                ... on PullRequest { number title url state isDraft repository { nameWithOwner } assignees(first: 5) { nodes { login } } }
                ... on DraftIssue { title assignees(first: 5) { nodes { login } } }
              }
              fieldValues(first: 30) {
                nodes {
                  __typename
                  ... on ProjectV2ItemFieldSingleSelectValue { optionId field { ... on ProjectV2SingleSelectField { id } } }
                  ... on ProjectV2ItemFieldIterationValue { iterationId field { ... on ProjectV2IterationField { id } } }
                }
              }
            }
          }
        }
      }
    }
  }
}";

/// The repository of a GraphQL answer; null when the answer has none, whatever it is: writing to a field of a list or a
/// text would stop the part.
fn repository(json: &str) -> Value {
    let mut answer = read_json(json);
    let repository = answer.get_mut("data").and_then(|data| data.get_mut("repository"));
    repository.map(Value::take).unwrap_or_default()
}

fn parse_ref(p: &Value) -> Option<Value> {
    let project = map([
        ("number", Some(nonzero(&p["number"])?)),
        ("title", Some(filled(&p["title"])?)),
        ("url", Some(github_url(&p["url"])?.into())),
        ("closed", Some((p["closed"] == true).into())),
        ("shortDescription", filled(&p["shortDescription"])),
        ("updatedAt", filled(&p["updatedAt"])),
        (
            "items",
            Some(nonzero(&p["items"]["totalCount"]).unwrap_or_else(|| 0.into())),
        ),
    ]);
    Some(project.into())
}

/// The open projects and then the closed ones of an answer's `open` and `closed`, and whether GitHub has more.
fn open_and_closed(of: &Value) -> (Vec<Value>, bool) {
    let lists = [&of["open"], &of["closed"]];
    let projects = lists
        .iter()
        .flat_map(|l| list(&l["nodes"]))
        .filter_map(parse_ref)
        .collect();
    let more = |l: &&Value| num(&l["totalCount"]).unwrap_or(0.0) > list(&l["nodes"]).len() as f64;
    (projects, lists.iter().any(more))
}

/// The answer of PROJECTS_QUERY: the repository's projects, and its owner's others (open ones first).
fn parse_projects(json: &str) -> Map<String, Value> {
    let repository = repository(json);
    let owner = &repository["owner"];
    let (linked, linked_truncated) = open_and_closed(&repository);
    let (mut others, owner_truncated) = open_and_closed(owner);
    others.retain(|p| !linked.iter().any(|l| l["number"] == p["number"]));
    map([
        ("linked", Some(linked.into())),
        ("owner", Some(others.into())),
        ("ownerLogin", or_empty(&owner["login"])),
        ("linkedTruncated", linked_truncated.then(|| true.into())),
        ("ownerTruncated", owner_truncated.then(|| true.into())),
    ])
}

fn item_state(kind: &str, content: &Value) -> Option<&'static str> {
    let word = |key: &str| content[key].as_str().unwrap_or_default();
    Some(match (word("state"), kind) {
        ("OPEN", "pull") if content["isDraft"] == true => "draft",
        ("OPEN", _) => "open",
        // How GitHub shows an issue closed for a reason other than done.
        ("CLOSED", "issue") => match word("stateReason") {
            "NOT_PLANNED" => "not_planned",
            "DUPLICATE" => "duplicate",
            _ => "closed",
        },
        ("CLOSED", _) => "closed",
        ("MERGED", _) => "merged",
        _ => return None,
    })
}

/// An item of the board; items of `repo` do not name their repository.
fn parse_item(n: &Value, repo: &str) -> Option<Value> {
    let id = filled(&n["id"])?;
    if n["isArchived"] == true {
        return None;
    }
    let c = &n["content"];
    let kind = match c["__typename"].as_str() {
        Some("Issue") => "issue",
        Some("PullRequest") => "pull",
        Some("DraftIssue") => "draft",
        _ => "redacted",
    };
    let mut values = Map::new();
    for v in list(&n["fieldValues"]["nodes"]) {
        let option = match v["__typename"].as_str() {
            Some("ProjectV2ItemFieldSingleSelectValue") => filled(&v["optionId"]),
            Some("ProjectV2ItemFieldIterationValue") => filled(&v["iterationId"]),
            _ => None,
        };
        if let (Some(field), Some(option)) = (text(&v["field"]["id"]), option) {
            values.insert(field.into(), option);
        }
    }
    // Items the login may not read (in a private repository) come without content.
    let untitled = if kind == "redacted" {
        "（読めない項目）"
    } else {
        ""
    };
    let other = text(&c["repository"]["nameWithOwner"]).filter(|r| r.to_lowercase() != repo.to_lowercase());
    let assignees: Vec<Value> = list(&c["assignees"]["nodes"])
        .iter()
        .filter_map(|a| filled(&a["login"]))
        .collect();
    let item = map([
        ("id", Some(id)),
        ("type", Some(kind.into())),
        ("title", Some(text(&c["title"]).unwrap_or(untitled).into())),
        ("number", nonzero(&c["number"])),
        ("url", github_url(&c["url"]).map(Into::into)),
        ("repo", other.map(Into::into)),
        ("state", item_state(kind, c).map(Into::into)),
        ("assignees", Some(assignees.into())),
        ("values", Some(values.into())),
    ]);
    Some(item.into())
}

/// An iteration field's iterations as the options of its columns: those that ended, then the others, by their start.
fn iterations(configuration: &Value) -> Vec<Value> {
    let of = |key: &str, completed: bool| {
        let mut all: Vec<Value> = list(&configuration[key])
            .iter()
            .filter_map(|it| {
                let iteration = map([
                    ("id", Some(filled(&it["id"])?)),
                    ("name", Some(filled(&it["title"])?)),
                    ("startDate", filled(&it["startDate"])),
                    ("completed", completed.then(|| true.into())),
                ]);
                Some(iteration.into())
            })
            .collect();
        // Dates ("2026-11-20"): the order of their text.
        all.sort_by(|a, b| a["startDate"].as_str().cmp(&b["startDate"].as_str()));
        all
    };
    [of("completedIterations", true), of("iterations", false)].concat()
}

/// A field that columns can be made of.
fn parse_field(f: &Value) -> Option<Value> {
    let (id, name) = (filled(&f["id"])?, filled(&f["name"])?);
    match f["__typename"].as_str() {
        Some("ProjectV2IterationField") => {
            Some(json!({ "id": id, "name": name, "iteration": true, "options": iterations(&f["configuration"]) }))
        }
        Some("ProjectV2SingleSelectField") => {
            let options: Vec<Value> = list(&f["options"])
                .iter()
                .filter_map(|o| {
                    let option = map([
                        ("id", Some(filled(&o["id"])?)),
                        ("name", Some(filled(&o["name"])?)),
                        ("color", filled(&o["color"])),
                    ]);
                    Some(option.into())
                })
                .collect();
            Some(json!({ "id": id, "name": name, "options": options }))
        }
        _ => None,
    }
}

/// A page of BOARD_QUERY's answer.
struct BoardPage {
    /// The project, without its items.
    board: Map<String, Value>,
    items: Vec<Value>,
    /// The cursor of the next page.
    next: Option<String>,
}

/// None when there is no such project. Items of `repo` (owner/name, as GitHub names it now when the answer says) do not
/// name their repository.
fn parse_board_page(json: &str, repo: &str) -> Option<BoardPage> {
    let repository = repository(json);
    let p = &repository["owner"]["projectV2"];
    let current = text(&repository["nameWithOwner"]).unwrap_or(repo);
    let (number, url) = (nonzero(&p["number"])?, github_url(&p["url"])?);
    let fields: Vec<Value> = list(&p["fields"]["nodes"]).iter().filter_map(parse_field).collect();
    // The field the first board view makes its columns of, else "Status", else the first single select field.
    let view_field = list(&p["views"]["nodes"])
        .iter()
        .filter(|v| v["layout"] == "BOARD_LAYOUT")
        .find_map(|v| filled(&v["verticalGroupByFields"]["nodes"][0]["id"]))
        .filter(|id| fields.iter().any(|f| f["id"] == *id));
    let selects = || fields.iter().filter(|f| f["iteration"] != true);
    let status = |f: &&Value| f["name"].as_str().is_some_and(|n| n.to_lowercase() == "status");
    let default_field = view_field.or_else(|| Some(selects().find(status).or_else(|| selects().next())?["id"].clone()));
    let board = map([
        ("number", Some(number)),
        ("title", or_empty(&p["title"])),
        ("url", Some(url.into())),
        ("closed", Some((p["closed"] == true).into())),
        ("shortDescription", filled(&p["shortDescription"])),
        ("defaultField", default_field),
        ("fields", Some(fields.into())),
    ]);
    let items = list(&p["items"]["nodes"])
        .iter()
        .filter_map(|n| parse_item(n, current))
        .collect();
    let page = &p["items"]["pageInfo"];
    let next = text(&page["endCursor"]).filter(|_| page["hasNextPage"] == true);
    let next = next.map(Into::into);
    Some(BoardPage { board, items, next })
}

/// Runs a GraphQL read: what gh wrote, or the scope the login lacks.
async fn graphql(repo: &str, query: &str, vars: Vec<String>, max_age: u32) -> Result<Result<String, Value>, ExecError> {
    let mut args = args!["api", "graphql", "-f", format!("query={query}")];
    args.extend(vars);
    let options = ReadOptions {
        max_age_seconds: Some(max_age),
        timeout_ms: Some(30_000),
        max_output: Some(16 * 1024 * 1024),
        repo: Some(repo.into()),
    };
    match read(args, options).await {
        Ok(stdout) => {
            let answer = read_json(&stdout);
            let errors: Vec<&str> = list(&answer["errors"])
                .iter()
                .map(|e| text(&e["message"]).unwrap_or_default())
                .collect();
            Ok(missing(&errors.join("\n")).map_or(Ok(stdout), Err))
        }
        Err(e) => missing(&all_text(&e)).map(Err).ok_or(e),
    }
}

/// The variables of a query that say which repository (owner/name).
fn repository_vars(repo: &str) -> Vec<String> {
    let (owner, name) = repo.split_once('/').unwrap_or((repo, ""));
    args!["-f", format!("owner={owner}"), "-f", format!("name={name}")]
}

/// The projects of `repo` (owner/name) and of its owner.
pub async fn list_projects(repo: &str, max_age: u32) -> Result<Map<String, Value>, ExecError> {
    let read = graphql(repo, PROJECTS_QUERY, repository_vars(repo), max_age).await?;
    Ok(match read {
        Ok(stdout) => parse_projects(&stdout),
        Err(missing) => map([
            ("linked", Some(json!([]))),
            ("owner", Some(json!([]))),
            ("ownerLogin", repo.split('/').next().map(Into::into)),
            ("missing", Some(missing)),
        ]),
    })
}

/// Project `number` of `repo`'s owner as a board; none when there is no such project.
pub async fn read_board(repo: &str, number: u64, max_age: u32) -> Result<Option<Map<String, Value>>, ExecError> {
    let mut read: Option<(Map<String, Value>, Vec<Value>)> = None;
    let mut cursor: Option<String> = None;
    for _ in 0..BOARD_PAGES {
        let mut vars = repository_vars(repo);
        vars.extend(args!["-F", format!("number={number}")]);
        if let Some(cursor) = &cursor {
            vars.extend(args!["-f", format!("cursor={cursor}")]);
        }
        let stdout = match graphql(repo, BOARD_QUERY, vars, max_age).await? {
            Ok(stdout) => stdout,
            Err(missing) => {
                return Ok(Some(map([
                    ("number", Some(number.into())),
                    ("title", Some("".into())),
                    ("url", Some("".into())),
                    ("closed", Some(false.into())),
                    ("fields", Some(json!([]))),
                    ("items", Some(json!([]))),
                    ("truncated", Some(false.into())),
                    ("missing", Some(missing)),
                ])));
            }
        };
        // A page that cannot be read: the cursor stays, so the board is said to have more.
        let Some(BoardPage { board, items, next }) = parse_board_page(&stdout, repo) else {
            break;
        };
        match &mut read {
            Some((_, all)) => all.extend(items),
            None => read = Some((board, items)),
        }
        cursor = next;
        if cursor.is_none() {
            break;
        }
    }
    // Archived items count in totalCount but are left out: only a page not read means that some are missing.
    Ok(read.map(|(mut board, items)| {
        board.insert("items".into(), items.into());
        board.insert("truncated".into(), cursor.is_some().into());
        board
    }))
}
