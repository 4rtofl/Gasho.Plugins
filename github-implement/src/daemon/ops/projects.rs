// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The projects (GitHub Projects) an issue or pull request is in, with the values of their fields, and the open projects
//! it can be put in (the repository's, its owner's and gh's own login's).

use std::collections::{BTreeMap, BTreeSet};

use gasho_plugin::ExecError;
use gasho_plugin::gh::{all_text, filled, github_url, json_num, list, num, text};
use gasho_plugin::text::js_head;
use serde_json::{Map, Value, json};

use super::Answer;
use crate::core::{ItemRead, failed};
use crate::gh::{graphql_of, map, no_item, nodes};

macro_rules! project {
    () => {
        "id number title url closed viewerCanUpdate"
    };
}
macro_rules! of {
    () => {
        "field { ... on ProjectV2FieldCommon { id } }"
    };
}
macro_rules! project_items {
    () => {
        concat!(
            "id projectItems(first: 20, includeArchived: false) { nodes { id project { ",
            project!(),
            " fields(first: 50) { nodes { ... on ProjectV2FieldCommon { id name dataType } ... on ProjectV2SingleSelectField { options { id name color } } } } } fieldValues(first: 50) { nodes { __typename ... on ProjectV2ItemFieldTextValue { text ",
            of!(),
            " } ... on ProjectV2ItemFieldNumberValue { number ",
            of!(),
            " } ... on ProjectV2ItemFieldDateValue { date ",
            of!(),
            " } ... on ProjectV2ItemFieldSingleSelectValue { optionId name ",
            of!(),
            " } ... on ProjectV2ItemFieldIterationValue { iterationId title ",
            of!(),
            " } } } } }"
        )
    };
}
macro_rules! open_projects {
    () => {
        concat!(
            "projectsV2(first: 30, orderBy: {field: UPDATED_AT, direction: DESC}) { nodes { ",
            project!(),
            " } }"
        )
    };
}
const QUERY: &str = concat!(
    "query($owner: String!, $name: String!, $number: Int!) { viewer { ",
    open_projects!(),
    " } repository(owner: $owner, name: $name) { issueOrPullRequest(number: $number) { ... on Issue { ",
    project_items!(),
    " } ... on PullRequest { ",
    project_items!(),
    " } } owner { ... on User { ",
    open_projects!(),
    " } ... on Organization { ",
    open_projects!(),
    " } } ",
    open_projects!(),
    " } }"
);

/// { repo, number, fresh? } → ProjectsRead. One GraphQL query (1 point), read when the screen shows, not in the
/// background. gh's login needs the scope "project" (or "read:project") for it; without it the answer is
/// { noScope: true }, so that the screen can say how to add it.
pub async fn projects(p: &Value) -> Answer {
    let item = ItemRead::of(p)?;
    let read = match item.json(graphql_of(item.repo, QUERY, item.number)).await {
        Err(e) if lacks_scope(&e) => return Ok(json!({ "noScope": true })),
        read => read.and_then(|answer| parse(&answer["data"]).ok_or_else(no_item)),
    };
    read.map_err(failed(&format!("read the projects of #{}", item.number)))
}

/// gh's login has no scope for projects: a classic token without "project" (and "read:project" for reading). GitHub names
/// the scopes it wants in quotes.
pub fn lacks_scope(e: &ExecError) -> bool {
    let text = all_text(e);
    text.contains("not been granted the required scopes")
        && (text.contains("'project'") || text.contains("'read:project'"))
}

/// A project by its id; whether it is closed, and what the screen takes of it.
fn project(raw: &Value) -> Option<(&str, bool, Value)> {
    let id = filled(&raw["id"])?;
    let project = json!({
        "id": id,
        "number": json_num(num(&raw["number"])?),
        "title": text(&raw["title"])?,
        "url": github_url(&raw["url"])?,
        // gh's login may change its items.
        "canUpdate": raw["viewerCanUpdate"] == true,
    });
    Some((id, raw["closed"] == true, project))
}

/// A field's value as GitHub's mutations take it (ProjectV2FieldValue), and the name it shows with: the option's, the
/// iteration's title.
fn value(raw: &Value) -> Option<Map<String, Value>> {
    let (value, name) = match text(&raw["__typename"])? {
        "ProjectV2ItemFieldTextValue" => (json!({ "text": text(&raw["text"])? }), None),
        "ProjectV2ItemFieldNumberValue" => (json!({ "number": json_num(num(&raw["number"])?) }), None),
        "ProjectV2ItemFieldDateValue" => (json!({ "date": js_head(filled(&raw["date"])?, 10) }), None),
        "ProjectV2ItemFieldSingleSelectValue" => (
            json!({ "singleSelectOptionId": filled(&raw["optionId"])? }),
            Some(&raw["name"]),
        ),
        "ProjectV2ItemFieldIterationValue" => (
            json!({ "iterationId": filled(&raw["iterationId"])? }),
            Some(&raw["title"]),
        ),
        _ => return None,
    };
    let name = name.map(|n| text(n).unwrap_or_default().into());
    Some(map([("value", Some(value)), ("valueName", name)]))
}

/// The kinds of fields the screen shows; the others (title, assignees, labels, …) are the item's own.
fn field(raw: &Value, values: &BTreeMap<&str, Map<String, Value>>) -> Option<Value> {
    let id = filled(&raw["id"])?;
    let kind = match text(&raw["dataType"])? {
        "SINGLE_SELECT" => "single_select",
        "DATE" => "date",
        "NUMBER" => "number",
        "TEXT" => "text",
        "ITERATION" => "iteration",
        _ => return None,
    };
    let option = |o: &Value| {
        let color = filled(&o["color"]).map(Into::into);
        let name = text(&o["name"]).unwrap_or_default().into();
        Some(Value::from(map([
            ("id", Some(filled(&o["id"])?.into())),
            ("name", Some(name)),
            ("color", color),
        ])))
    };
    let options = (kind == "single_select").then(|| list(&raw["options"]).iter().filter_map(option).collect());
    let mut field = map([
        ("id", Some(id.into())),
        ("name", Some(text(&raw["name"]).unwrap_or_default().into())),
        ("type", Some(kind.into())),
        ("options", options),
    ]);
    field.extend(values.get(id).cloned().unwrap_or_default());
    Some(field.into())
}

/// The output of [`QUERY`]; None when the number is not an issue or pull request.
fn parse(data: &Value) -> Option<Value> {
    let repo = &data["repository"];
    let content = &repo["issueOrPullRequest"];
    let content_id = filled(&content["id"])?;
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut items = Vec::new();
    for raw in nodes(&content["projectItems"]) {
        let (Some(id), Some((project_id, _, project))) = (filled(&raw["id"]), project(&raw["project"])) else {
            continue;
        };
        let values = nodes(&raw["fieldValues"]).iter();
        let values = values
            .filter_map(|v| Some((filled(&v["field"]["id"])?, value(v)?)))
            .collect();
        let fields = nodes(&raw["project"]["fields"]).iter();
        let fields: Vec<Value> = fields.filter_map(|f| field(f, &values)).collect();
        items.push(json!({ "id": id, "project": project, "fields": fields }));
        seen.insert(project_id);
    }
    // Open ones that gh's login may change and that do not hold it yet.
    let mut choices = Vec::new();
    for raw in [&data["viewer"], &repo["owner"], repo]
        .iter()
        .flat_map(|of| nodes(&of["projectsV2"]))
    {
        let Some((id, closed, project)) = project(raw) else {
            continue;
        };
        if !closed && project["canUpdate"] == true && seen.insert(id) {
            choices.push(project);
        }
    }
    Some(json!({ "contentId": content_id, "items": items, "choices": choices }))
}
