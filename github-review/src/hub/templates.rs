// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The templates of the instructions sent to the session started in a review worktree: the setting "templates" (JSON, one
//! for the Gasho server).

use gasho_plugin::js;
use gasho_plugin::text::js_len;
use serde::Serialize;
use serde_json::Value;

/// The name of the setting.
pub const SETTING: &str = "templates";
pub const MAX_TEMPLATES: usize = 20;
/// In characters as JavaScript counts them, as the two after it.
pub const MAX_NAME: usize = 40;
pub const MAX_BODY: usize = 4000;
/// The setting holds up to this many characters of JSON (gasho-plugin.json `maxLength`).
const MAX_JSON: usize = 10_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Template {
    pub name: String,
    pub body: String,
}

/// The templates of the setting, and why some of it is left out: anything that is not a template is, so that a hand-edited
/// value never breaks the page, but the settings screen and the menu say so rather than lose them unseen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    pub templates: Vec<Template>,
    pub problem: Option<String>,
}

fn is_blank(text: &str) -> bool {
    js::trim(text).is_empty()
}

fn template(v: &Value) -> Option<Template> {
    let (name, body) = (js::trim(v["name"].as_str()?), v["body"].as_str()?);
    let fits = js_len(name) <= MAX_NAME && js_len(body) <= MAX_BODY;
    (!name.is_empty() && !is_blank(body) && fits).then(|| Template {
        name: name.into(),
        body: body.into(),
    })
}

pub fn read(setting: Option<&Value>) -> Read {
    let unusable = |why: &str| Read {
        templates: Vec::new(),
        problem: Some(format!(
            "設定のテンプレートの JSON {why}、テンプレートを使えません。設定画面で、JSON を直すか、テンプレートの欄で作り直して保存してください。"
        )),
    };
    let list = match setting {
        None | Some(Value::Null) => return Read::default(),
        Some(Value::String(text)) if is_blank(text) => return Read::default(),
        Some(Value::String(text)) => match gasho_plugin::text::from_json(text) {
            Ok(list) => list,
            Err(_) => return unusable("を読めないので"),
        },
        Some(other) => other.clone(),
    };
    let Value::Array(list) = list else {
        return unusable("が一覧（[ … ]）ではないので");
    };
    let mut templates: Vec<Template> = list.iter().filter_map(template).collect();
    templates.truncate(MAX_TEMPLATES);
    let left = list.len() - templates.len();
    let problem = (left > 0).then(|| {
        format!(
            "設定のテンプレートの JSON のうち {left} 個は、使えないので出していません（名前と本文が要り、名前は {MAX_NAME} 文字、本文は {MAX_BODY} 文字、テンプレートは {MAX_TEMPLATES} 個まで）。"
        )
    });
    Read { templates, problem }
}

/// The templates of the setting as it is now.
pub fn now() -> Read {
    read(gasho_plugin::hub::host::settings().get(SETTING))
}

/// The templates as they are saved: the names without the spaces around them (as the setting is read).
pub fn as_saved(list: &[Template]) -> Vec<Template> {
    let saved = |t: &Template| Template {
        name: js::trim(&t.name).into(),
        body: t.body.clone(),
    };
    list.iter().map(saved).collect()
}

/// The JSON of the setting.
pub fn to_setting(list: &[Template]) -> String {
    serde_json::to_string(list).unwrap_or_default()
}

/// Why the templates cannot be saved, if they cannot.
pub fn problem(list: &[Template]) -> Option<String> {
    let names = || list.iter().map(|t| js::trim(&t.name));
    if names().any(str::is_empty) {
        return Some("名前の無いテンプレートがあります。".into());
    }
    if list.iter().any(|t| is_blank(&t.body)) {
        return Some("本文の無いテンプレートがあります。".into());
    }
    if names().enumerate().any(|(i, name)| names().take(i).any(|n| n == name)) {
        return Some("同じ名前のテンプレートがあります。".into());
    }
    (js_len(&to_setting(list)) > MAX_JSON).then(|| "テンプレートが長すぎます（JSON で 10,000 文字まで）。".into())
}
