// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The models a meeting can be held with on a working server, and those picked until the person picks others.

use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, WorkingServer};
use gasho_plugin::reads::Reads;
use gasho_plugin::text::from_json;
use serde_json::json;

use super::servers::is_ready;
use crate::types::{Agent, ModelConfig, ModelInfo, Models};

/// The working server, and which lists are asked for (Codex's, Antigravity's).
pub type Asked = (String, bool, bool);

gasho_plugin::part_static! {
    /// The lists that the daemon part reads from the CLIs: gasho-daemon has them only once a session was connected.
    pub static READ: Reads<Asked, Models> = Reads::new(read).stale_after(Duration::from_secs(60));
}

async fn read((machine, codex, antigravity): Asked, _fresh: bool) -> Result<Models, PluginError> {
    let params = json!({ "wantCodex": codex, "wantAntigravity": antigravity });
    let answer = daemons::call(&machine, "models", &params.to_string()).await?;
    from_json(&answer).map_err(|e| PluginError::internal(format!("models of {machine}: {e}")))
}

/// What to ask the daemon part of the working server for, when gasho-daemon does not tell.
pub fn to_ask(server: &WorkingServer) -> Option<Asked> {
    let lists_none = |id: &str| agent(server, id).is_none_or(|a| a.models.is_empty());
    let status = |id: &str| agent(server, id).map(|a| &*a.status);
    let codex = lists_none("codex") && status("codex") != Some("loginRequired");
    let antigravity = lists_none("antigravity") && status("antigravity") == Some("available");
    (is_ready(server) && (codex || antigravity)).then(|| (server.machine.id.clone(), codex, antigravity))
}

fn agent<'s>(server: &'s WorkingServer, id: &str) -> Option<&'s daemons::Agent> {
    server.agents.iter().find(|a| a.id == id)
}

const fn id_of(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "claude",
        Agent::Codex => "codex",
        Agent::Antigravity => "antigravity",
    }
}

pub const fn name_of(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "Claude Code",
        Agent::Codex => "Codex",
        Agent::Antigravity => "Antigravity",
    }
}

/// How a select names a model.
pub fn key_of(config: &ModelConfig) -> String {
    format!("{}:{}", id_of(config.agent), config.model)
}

/// A model that can be picked.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub agent: Agent,
    /// Empty for the CLI's own.
    pub model: String,
    pub label: String,
    pub efforts: Vec<String>,
    default_effort: String,
}

impl Offer {
    fn new(agent: Agent, model: &str, label: &str, efforts: &[&str], default_effort: &str) -> Self {
        Self {
            agent,
            model: model.into(),
            label: label.into(),
            efforts: efforts.iter().map(|e| (*e).into()).collect(),
            default_effort: default_effort.into(),
        }
    }

    pub fn key(&self) -> String {
        format!("{}:{}", id_of(self.agent), self.model)
    }

    /// With this effort, when the model has it.
    pub fn with(&self, effort: &str) -> ModelConfig {
        let has = self.efforts.iter().any(|e| e == effort);
        ModelConfig {
            agent: self.agent,
            model: self.model.clone(),
            model_label: self.label.clone(),
            effort: if has { effort } else { &self.default_effort }.into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Offers {
    /// For the participants and the router: Claude Code's and Codex's.
    pub talking: Vec<Offer>,
    /// For the minutes: Antigravity's too.
    pub minutes: Vec<Offer>,
    /// The agents that cannot be used there, and why.
    pub missing: Vec<(Agent, &'static str)>,
}

/// Why no meeting can be held with the agent there.
fn why_not(server: &WorkingServer, id: &str) -> Option<&'static str> {
    match agent(server, id).map(|a| &*a.status) {
        Some("available") => None,
        Some("loginRequired") => Some("ログインが要ります。"),
        Some(_) => Some("この working server では使えません。"),
        None => Some("この working server に入っていません。"),
    }
}

/// What can be picked on the working server. `read`: what its daemon part told, when it was asked.
pub fn offers(server: &WorkingServer, read: Option<&Models>) -> Offers {
    // A gasho-daemon that does not tell of its agents runs Claude Code, and may run Codex.
    let untold = server.agents.is_empty();
    let read_codex = read.map_or(&[][..], |m| &m.codex);
    let mut out = Offers::default();

    match why_not(server, "claude").filter(|_| !untold) {
        Some(why) => out.missing.push((Agent::Claude, why)),
        None => out.talking.extend(claude(server)),
    }
    match why_not(server, "codex").filter(|_| !untold || read_codex.is_empty()) {
        Some(why) => out.missing.push((Agent::Codex, why)),
        None => out.talking.extend(listed(server, Agent::Codex, read_codex)),
    }
    out.minutes = out.talking.clone();
    match why_not(server, "antigravity") {
        Some(why) => out.missing.push((Agent::Antigravity, why)),
        None => {
            let read = read.and_then(|m| m.antigravity.as_deref()).unwrap_or_default();
            out.minutes.extend(listed(server, Agent::Antigravity, read));
        }
    }
    out
}

const EVERY_EFFORT: &[&str] = &["low", "medium", "high", "xhigh", "max"];

fn claude(server: &WorkingServer) -> Vec<Offer> {
    let offer = |id: &str, name: &str| {
        let (efforts, usual) = match id {
            "opus" | "fable" | "sonnet" => (EVERY_EFFORT, "medium"),
            "haiku" => (&EVERY_EFFORT[..3], "low"),
            _ => (&EVERY_EFFORT[..3], "medium"),
        };
        Offer::new(Agent::Claude, id, name, efforts, usual)
    };
    let told = agent(server, "claude").map_or(&[][..], |a| &a.models);
    let told: Vec<_> = told.iter().filter(|m| m.id != "default").collect();
    if told.is_empty() {
        return [("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")]
            .map(|(id, name)| offer(id, name))
            .into();
    }
    told.into_iter().map(|m| offer(&m.id, &m.name)).collect()
}

/// The models gasho-daemon lists, else those its daemon part `read`, else the CLI's own.
fn listed(server: &WorkingServer, of: Agent, read: &[ModelInfo]) -> Vec<Offer> {
    let told = agent(server, id_of(of)).map_or(&[][..], |a| &a.models);
    let told: Vec<ModelInfo> = told
        .iter()
        .map(|m| ModelInfo {
            id: m.id.clone(),
            name: m.name.clone(),
            efforts: m.efforts.clone(),
            default_effort: m.default_effort.clone(),
        })
        .collect();
    let models = if told.is_empty() { read } else { &told };
    // Codex always takes an effort; a model of Antigravity may take none.
    let (usual, best): (&[&str], _) = match of {
        Agent::Antigravity => (&[], "high"),
        _ => (&EVERY_EFFORT[..3], "medium"),
    };
    if models.is_empty() {
        let efforts = if of == Agent::Antigravity {
            &EVERY_EFFORT[..4]
        } else {
            usual
        };
        return vec![Offer::new(of, "", name_of(of), efforts, best)];
    }
    models
        .iter()
        .map(|m| {
            let mut efforts: Vec<&str> = m.efforts.iter().map(String::as_str).collect();
            if efforts.is_empty() {
                efforts = usual.to_vec();
            }
            let default = [m.default_effort.as_deref(), Some(best), efforts.first().copied()];
            let default = default.into_iter().flatten().find(|e| efforts.contains(e));
            Offer::new(of, &m.id, &m.name, &efforts, default.unwrap_or_default())
        })
        .collect()
}

fn of_claude<'o>(offers: &'o [Offer], model: &str) -> Option<&'o Offer> {
    offers.iter().find(|o| o.agent == Agent::Claude && o.model == model)
}

/// Two: Claude Code and Codex where both can be used.
pub fn usual_participants(offers: &[Offer]) -> Vec<ModelConfig> {
    let first = |agent| offers.iter().find(|o| o.agent == agent);
    let two = match (first(Agent::Claude), first(Agent::Codex)) {
        (Some(claude), Some(codex)) => [of_claude(offers, "opus").unwrap_or(claude), codex],
        _ => match offers {
            [] => return Vec::new(),
            [only] => [only, only],
            [a, b, ..] => [a, b],
        },
    };
    two.map(|o| o.with("")).into()
}

pub fn usual_router(offers: &[Offer]) -> Option<ModelConfig> {
    let offer = of_claude(offers, "haiku").or(offers.first())?;
    Some(offer.with("low"))
}

/// Never Antigravity: the person picks that one knowingly.
pub fn usual_minutes_writer(offers: &[Offer]) -> Option<ModelConfig> {
    let others = || offers.iter().find(|o| o.agent != Agent::Antigravity);
    let offer = of_claude(offers, "opus").or_else(others)?;
    Some(offer.with("high"))
}

/// The one picked as it is offered now. None once it is not; the CLI's own, picked while its models were not known, is
/// then its first model.
pub fn still(offers: &[Offer], picked: &ModelConfig) -> Option<ModelConfig> {
    if offers
        .iter()
        .any(|o| o.agent == picked.agent && o.model == picked.model)
    {
        return Some(picked.clone());
    }
    let first = offers.iter().find(|o| o.agent == picked.agent);
    first
        .filter(|_| picked.model.is_empty() && picked.agent != Agent::Claude)
        .map(|o| o.with(&picked.effort))
}
