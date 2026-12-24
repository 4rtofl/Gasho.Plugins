// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The tabs beside a worktree's sessions (the contribution "worktree-tabs"): one for each issue and pull request of the
//! worktree, the one its branch is named after first, then the pull requests of its branch. Each has the number of the
//! comments, reviews and finished checks that came since it was last open ([`super::news`]).

use gasho_plugin::gh::State;
use gasho_plugin::tree::{self, Tree, WitTree};
use gasho_plugin::view::Worktree;

use super::look::{kind_name, look};
use super::model::{News, Summary};
use super::news;
use super::place::VIEW;
use super::reads::{self, OfWorktree};
use crate::removal;

/// "コメント 2・終わったチェック 3"
fn words(n: &News) -> String {
    let counts = [
        ("コメント", n.comments),
        ("レビュー", n.reviews),
        ("終わったチェック", n.checks),
    ];
    let some = counts.into_iter().filter(|(_, count)| *count > 0);
    some.map(|(what, count)| format!("{what} {count}"))
        .collect::<Vec<_>>()
        .join("・")
}

/// The tabs of `worktree`: none for one that is not on GitHub, or was not read yet.
pub fn contribution(worktree: &Worktree) -> WitTree {
    let Some(of) = OfWorktree::of(worktree) else {
        return tree::nothing();
    };
    removal::shows(&worktree.path);
    let Some(items) = reads::tabs(&of).value else {
        return tree::nothing();
    };
    let items = items.in_order();
    // Those the background reads (background.rs): the open ones.
    let watched = items.iter().filter(|i| i.state == State::Open);
    let watched: Vec<_> = watched.map(|i| (i.kind, i.number)).collect();
    let news = if watched.is_empty() {
        None
    } else {
        reads::news(&of.repo, watched).value
    };
    let news_of = |i: &Summary| {
        let news = news.as_ref().and_then(|all| all.get(&i.number.to_string()));
        news::on_tab(&of.repo, i.number, news.copied())
    };
    let t = Tree::new();
    let tabs = items.iter().map(|i| {
        let news = news_of(i);
        let came = news.map(|n| format!("（新着：{}）", words(&n)));
        let title = format!(
            "{} #{}：{}{}",
            kind_name(i.kind),
            i.number,
            i.title,
            came.unwrap_or_default()
        );
        t.worktree_tab(VIEW, format!("#{}", i.number))
            .param("kind", i.kind.as_str())
            .param("number", i.number.to_string())
            .icon(look(i.kind, i.state, i.draft, i.state_reason).icon())
            .tooltip(title)
            .when_some(news, |tab, n| tab.badge(n.count().to_string()))
            .key(format!("#{}", i.number))
    });
    t.finish(t.rows(tabs))
}
