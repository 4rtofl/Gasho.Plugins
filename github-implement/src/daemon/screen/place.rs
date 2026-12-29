// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Which issue or pull request a worktree's view shows, by the params it was opened with, and the way to another one: the
//! worktree's repository's by `kind` and `number`, the params of its tabs, and another repository's by `kind` and `ref`
//! (owner/name#number). Gasho shows a worktree tab as chosen while the view has every param of it, so another
//! repository's number in `number` would show the worktree's tab of the same number as chosen.

use gasho_plugin::js;
use gasho_plugin::tree::Target;
use gasho_plugin::view::{GithubRepo, ViewContext, Worktree};

use crate::gh::Kind;

/// The view of one issue or pull request (gasho-plugin.json `contributes.worktreeView`).
pub const VIEW: &str = "item";
pub const NUMBER_MAX: f64 = 1e9;

/// GitHub takes the names of owners and repositories in any case.
pub fn is_same_repo(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// owner/name.
pub fn full_name(github: &GithubRepo) -> String {
    format!("{}/{}", github.owner, github.name)
}

/// The repository and the number of owner/name#number.
pub fn parse_ref(text: &str) -> Option<(String, u32)> {
    let (repo, number) = text.split_once('#')?;
    let (owner, name) = repo.split_once('/')?;
    let is_name = |s: &str| {
        (1..=100).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    };
    let digits = (1..=9).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit());
    let number: u32 = number.parse().ok().filter(|n| digits && *n >= 1)?;
    (is_name(owner) && is_name(name) && !owner.starts_with('-')).then(|| (repo.to_owned(), number))
}

/// `Number(text)`, when it is one of an issue or pull request.
fn parse_number(text: &str) -> Option<u32> {
    let n = js::number(text);
    (n.fract() == 0.0 && (1.0..=NUMBER_MAX).contains(&n)).then_some(n as u32)
}

/// The worktree a view shows in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Home {
    pub machine: String,
    pub path: String,
    /// owner/name of its repository.
    pub repo: Option<String>,
}

impl Home {
    pub fn of(worktree: &Worktree) -> Self {
        Self {
            machine: worktree.machine.clone(),
            path: worktree.path.clone(),
            repo: worktree.github.as_ref().map(full_name),
        }
    }

    /// The params of the view of an item. Without `kind` (a #number of a text), it shows as the kind it is.
    pub fn params(&self, repo: &str, kind: Option<Kind>, number: u32) -> Vec<(String, String)> {
        let which = match &self.repo {
            Some(own) if is_same_repo(own, repo) => ("number".into(), number.to_string()),
            _ => ("ref".into(), format!("{repo}#{number}")),
        };
        let kind = kind.map(|k| ("kind".into(), k.as_str().into()));
        kind.into_iter().chain([which]).collect()
    }

    pub fn target(&self, repo: &str, kind: Option<Kind>, number: u32) -> Target {
        let view = Target::worktree_view(&self.machine, &self.path, VIEW);
        let params = self.params(repo, kind, number);
        params.into_iter().fold(view, |t, (name, value)| t.param(name, value))
    }
}

/// What a view was opened for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub home: Home,
    /// The kind of its params: it is read as an issue without one.
    pub kind: Option<Kind>,
    /// Of the item: none when its worktree has none on GitHub.
    pub repo: Option<String>,
    /// None when the params name none.
    pub number: Option<u32>,
}

impl Place {
    /// `last`: the place before. Right after its working server comes back, Gasho gives a worktree without its GitHub
    /// repository for a few seconds: the one known before stays, so that the screen does not go away meanwhile.
    pub fn of(context: &ViewContext, last: Option<&Place>) -> Self {
        let mut home = context.worktree.as_ref().map(Home::of).unwrap_or_default();
        if home.repo.is_none() {
            let last = last.filter(|l| l.home.path == home.path && l.home.machine == home.machine);
            home.repo = last.and_then(|l| l.home.repo.clone());
        }
        let kind = match context.param("kind").as_deref() {
            None => None,
            Some("pulls") => Some(Kind::Pulls),
            Some(_) => Some(Kind::Issues),
        };
        let (repo, number) = match context.param("ref") {
            Some(of) => parse_ref(&of).unzip(),
            None => {
                let number = context.param("number").as_deref().and_then(parse_number);
                (home.repo.clone(), number)
            }
        };
        Self {
            home,
            kind,
            repo,
            number,
        }
    }

    /// The repository and the number, when there is an item to read.
    pub fn item(&self) -> Option<(&str, u32)> {
        Some((self.repo.as_deref()?, self.number?))
    }

    /// The item as the actions of its screen name it: "owner/name#17".
    pub fn name(&self) -> String {
        self.item()
            .map_or("-".into(), |(repo, number)| format!("{repo}#{number}"))
    }
}
