// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the panels and the tile both name: which list, of which repository of a session, and the panel that shows it.
//!
//! The panels of a session are `issues` and `pulls`, which the buttons of its header open: the list, and with the param
//! `number` one of it. The panel stays open from one to the other, and its button marked. `list` and `item` (with the param
//! `kind`) show the same for the links that people kept, and nothing leads to them any more.

use gasho_plugin::tree::Target;
use gasho_plugin::view::{GithubRepo, Session};

/// Which list of a GitHub repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Issues,
    Pulls,
}

impl Kind {
    pub const ALL: [Self; 2] = [Self::Issues, Self::Pulls];

    pub fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == name)
    }

    /// It is the id of its panel too.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Issues => "issues",
            Self::Pulls => "pulls",
        }
    }

    /// Of a list.
    pub fn title(self) -> &'static str {
        match self {
            Self::Issues => "Issues",
            Self::Pulls => "Pull requests",
        }
    }

    /// Of one of them.
    pub fn name(self) -> &'static str {
        match self {
            Self::Issues => "Issue",
            Self::Pulls => "Pull request",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Issues => "circle-dot",
            Self::Pulls => "git-pull-request",
        }
    }
}

/// A repository on GitHub that a session works in.
#[derive(Clone, Debug, PartialEq)]
pub struct Here {
    /// Where it is in the session's folder, when that holds repositories: the param `repo`.
    pub inside: Option<String>,
    pub github: GithubRepo,
}

impl Here {
    /// owner/name.
    pub fn path(&self) -> String {
        format!("{}/{}", self.github.owner, self.github.name)
    }
}

/// Those of the session's folder: the repositories it holds, or the one it is in.
pub fn repos_of(session: &Session) -> Vec<Here> {
    if session.repos.is_empty() {
        let here = |github| Here { inside: None, github };
        return session.github.clone().map(here).into_iter().collect();
    }
    let here = |r: &gasho_plugin::view::SessionRepo| {
        Some(Here {
            inside: Some(r.path.clone()),
            github: r.github.clone()?,
        })
    };
    session.repos.iter().filter_map(here).collect()
}

/// The params of the panel `issues` or `pulls`: `number` (none: the list) and `repo`.
pub fn params(number: Option<&str>, inside: Option<&str>) -> Vec<(String, String)> {
    let all = [("number", number), ("repo", inside)];
    let there = |(name, value): (&str, Option<&str>)| Some((name.to_owned(), value?.to_owned()));
    all.into_iter().filter_map(there).collect()
}

/// `target` with these params.
pub fn with(target: Target, params: Vec<(String, String)>) -> Target {
    params.into_iter().fold(target, |t, (name, value)| t.param(name, value))
}
