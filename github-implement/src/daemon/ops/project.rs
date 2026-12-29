// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Puts the issue or pull request in a project, takes it out, and sets or clears the value of a field of it.

use gasho_plugin::daemon::github;
use gasho_plugin::gh::{filled, list, num, repo_arg, text};
use gasho_plugin::text::js_len;
use gasho_plugin::{ExecError, PluginError, js};
use serde_json::Value;

use super::projects::lacks_scope;
use super::{Answer, done, given, parsed};
use crate::core::{aged, failed, write};
use crate::gh::{is_node_id, mutation, nodes, own_words};

/// - { repo, action: "add", projectId, contentId, values? }: `values` ([{ fieldId, value }]) are set right after it is
///   put in (the Undo Toast of "remove" puts it back with what it held)
/// - { repo, action: "remove", projectId, contentId }: the item is found by the content, as the Undo Toast of "add" does
///   not know the new item's id
/// - { repo, action: "set", projectId, itemId, fieldId, value } and { repo, action: "clear", projectId, itemId, fieldId }
///
/// `value` is GitHub's ProjectV2FieldValue ([`FieldValue`]).
pub async fn project(p: &Value) -> Answer {
    let repo = repo_arg(&p["repo"])?;
    let project = node_arg(&p["projectId"], "Project")?;
    let content = || node_arg(&p["contentId"], "Issue や Pull request");
    let field = || {
        Ok::<_, PluginError>((
            node_arg(&p["itemId"], "Project の項目")?,
            node_arg(&p["fieldId"], "項目")?,
        ))
    };
    match text(&p["action"]) {
        Some("add") => add(repo, project, content()?, &values_arg(given(p, "values"))?).await?,
        Some("remove") => remove(repo, project, content()?).await?,
        Some("set") => {
            let (item, field) = field()?;
            let value = FieldValue::arg(&p["value"])?;
            set(repo, project, item, &[(field, value)], "set a project's field").await?;
        }
        Some("clear") => {
            const CLEAR: &str = "mutation($project: ID!, $item: ID!, $field: ID!) { clearProjectV2ItemFieldValue(input: {projectId: $project, itemId: $item, fieldId: $field}) { clientMutationId } }";
            let (item, field) = field()?;
            let args = mutation(CLEAR, &[("project", project), ("item", item), ("field", field)]);
            change(repo, args, "clear a project's field").await?;
        }
        _ => return Err(PluginError::user("Project の操作の指定が正しくありません。")),
    }
    done()
}

/// A write, whose failure for want of the scope "project" says how to add it.
async fn change(repo: &str, args: Vec<String>, what: &str) -> Result<String, PluginError> {
    write(repo, args).await.map_err(scoped).map_err(failed(what))
}

fn scoped(e: ExecError) -> ExecError {
    if lacks_scope(&e) {
        return own_words(
            "gh のログインに Projects の権限がありません。working server で gh auth refresh -s project を実行し、ブラウザーで許可してください。",
        );
    }
    e
}

async fn add(repo: &str, project: &str, content: &str, values: &[(&str, FieldValue<'_>)]) -> Result<(), PluginError> {
    const ADD: &str = "mutation($project: ID!, $content: ID!) { addProjectV2ItemById(input: {projectId: $project, contentId: $content}) { item { id } } }";
    let args = mutation(ADD, &[("project", project), ("content", content)]);
    let added = parsed(&change(repo, args, "add to a project").await?)?;
    if values.is_empty() {
        return Ok(());
    }
    let item = filled(&added["data"]["addProjectV2ItemById"]["item"]["id"])
        .ok_or_else(|| PluginError::user("Project に足しましたが、項目の値を戻せませんでした。"))?;
    set(repo, project, item, values, "set the values of a project's item").await
}

async fn remove(repo: &str, project: &str, content: &str) -> Result<(), PluginError> {
    const ITEMS: &str = "query($content: ID!) { node(id: $content) { ... on Issue { projectItems(first: 50) { nodes { id project { id } } } } ... on PullRequest { projectItems(first: 50) { nodes { id project { id } } } } } }";
    const REMOVE: &str = "mutation($project: ID!, $item: ID!) { deleteProjectV2Item(input: {projectId: $project, itemId: $item}) { deletedItemId } }";
    let read = github::read(mutation(ITEMS, &[("content", content)]), aged(repo, 0.0)).await;
    let read = read.map_err(scoped).map_err(failed("read the items of projects"))?;
    let read = parsed(&read.stdout)?;
    let items = nodes(&read["data"]["node"]["projectItems"]);
    let item = items.iter().find(|i| i["project"]["id"] == project);
    let item = item
        .and_then(|i| filled(&i["id"]))
        .ok_or_else(|| PluginError::user("この Project には入っていません。"))?;
    let args = mutation(REMOVE, &[("project", project), ("item", item)]);
    change(repo, args, "remove from a project").await?;
    Ok(())
}

/// Sets values of one item at once, an alias each. Texts and ids go as variables; a number goes into the query itself,
/// as gh sends a variable with a fraction as text, which GitHub refuses for a Float.
async fn set(
    repo: &str,
    project: &str,
    item: &str,
    values: &[(&str, FieldValue<'_>)],
    what: &str,
) -> Result<(), PluginError> {
    let mut declared = String::from("$project: ID!, $item: ID!");
    let mut sets = Vec::new();
    let mut variables = vec![("project".to_owned(), project), ("item".to_owned(), item)];
    for (i, (field, value)) in values.iter().enumerate() {
        declared += &format!(", $f{i}: ID!");
        variables.push((format!("f{i}"), field));
        let input = match value {
            FieldValue::Number(n) => format!("{{number: {}}}", written(*n)),
            FieldValue::Text { key, text, kind } => {
                declared += &format!(", $v{i}: {kind}!");
                variables.push((format!("v{i}"), text));
                format!("{{{key}: $v{i}}}")
            }
        };
        sets.push(format!("s{i}: updateProjectV2ItemFieldValue(input: {{projectId: $project, itemId: $item, fieldId: $f{i}, value: {input}}}) {{ clientMutationId }}"));
    }
    let query = format!("mutation({declared}) {{ {} }}", sets.join(" "));
    let variables: Vec<_> = variables.iter().map(|(key, v)| (&**key, *v)).collect();
    change(repo, mutation(&query, &variables), what).await?;
    Ok(())
}

/// A number as JavaScript writes it to JSON.
fn written(n: f64) -> String {
    match n.abs() {
        0.0 => "0".into(),
        1e-6..1e21 => n.to_string(),
        _ => format!("{n:e}").replace('e', "e+").replace("e+-", "e-"),
    }
}

/// One of { text }, { number }, { date: "YYYY-MM-DD" }, { singleSelectOptionId } and { iterationId }.
enum FieldValue<'a> {
    Number(f64),
    /// Under its key, with the type GitHub declares it with.
    Text {
        key: &'static str,
        text: &'a str,
        kind: &'static str,
    },
}

impl<'a> FieldValue<'a> {
    fn arg(v: &'a Value) -> Result<Self, PluginError> {
        let wrong = || PluginError::user("項目の値の指定が正しくありません。");
        let only = v.as_object().filter(|o| o.len() == 1).and_then(|o| o.iter().next());
        let (key, v) = only.ok_or_else(wrong)?;
        let text_of = |key, text, kind| Self::Text { key, text, kind };
        let one = match key.as_str() {
            "number" => num(v).map(Self::Number),
            "text" => text(v)
                .filter(|t| !js::trim(t).is_empty() && js_len(t) <= 1024)
                .map(|t| text_of("text", t, "String")),
            "date" => text(v).filter(|d| is_date(d)).map(|d| text_of("date", d, "Date")),
            "singleSelectOptionId" => {
                let option = node_arg(v, "選択肢")?;
                Some(text_of("singleSelectOptionId", option, "String"))
            }
            "iterationId" => {
                let iteration = node_arg(v, "イテレーション")?;
                Some(text_of("iterationId", iteration, "String"))
            }
            _ => None,
        };
        one.ok_or_else(wrong)
    }
}

/// YYYY-MM-DD.
fn is_date(text: &str) -> bool {
    let is_digit = |(i, b): (usize, u8)| match i {
        4 | 7 => b == b'-',
        _ => b.is_ascii_digit(),
    };
    text.len() == 10 && text.bytes().enumerate().all(is_digit)
}

fn values_arg(v: Option<&Value>) -> Result<Vec<(&str, FieldValue<'_>)>, PluginError> {
    let Some(v) = v else { return Ok(Vec::new()) };
    if !v.is_array() || list(v).len() > 50 {
        return Err(PluginError::user("項目の値の指定が正しくありません。"));
    }
    let values = list(v).iter();
    values
        .map(|x| Ok((node_arg(&x["fieldId"], "項目")?, FieldValue::arg(&x["value"])?)))
        .collect()
}

/// A node id of GitHub ("PVT_kwDO…", "I_kwDO…") or an option's id. `what` is what it is of, for the message.
fn node_arg<'a>(v: &'a Value, what: &str) -> Result<&'a str, PluginError> {
    text(v)
        .filter(|id| is_node_id(id))
        .ok_or_else(|| PluginError::user(format!("{what}の指定が正しくありません。")))
}
