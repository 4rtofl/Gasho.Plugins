// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The commits of a pull request, oldest first, each with its hash to copy and its page on GitHub.

use gasho_plugin::tree::{NodeRef, Press, Target, Tone, Tree};

use super::look::{ago, grouped, line};
use super::model::{Commit, Item};

/// As many characters of a hash as GitHub shows.
const SHORT: usize = 7;

pub fn commits<'t>(t: &'t Tree, item: &Item) -> NodeRef<'t> {
    if item.commits.is_empty() {
        return t.text("コミットはありません。").muted();
    }
    let read = item.commits.len() as u64;
    let more = item.commits_total.filter(|total| *total > read).map(|total| {
        let words = format!(
            "全 {} 件のうち、古いほうの {read} 件を出しています。新しいコミットは GitHub で読めます。",
            grouped(total)
        );
        let there = t.button("GitHub", Target::url(format!("{}/commits", item.url)));
        t.callout(Tone::Neutral, words, [there.icon("external-link").ghost()])
    });
    let all = item.commits.iter().map(|c| commit(t, item, c));
    t.column(more.into_iter().chain(all))
}

fn commit<'t>(t: &'t Tree, item: &Item, c: &Commit) -> NodeRef<'t> {
    let short: String = c.oid.chars().take(SHORT).collect();
    let title = if c.headline.is_empty() { &short } else { &c.headline };
    let page = Target::url(format!("{}/commits/{}", item.url, c.oid));
    let copy = t.button(&short, Press::Copy(c.oid.clone())).icon("copy").ghost();
    let author = c.author.as_ref().map(|a| t.text(a).small());
    let parts = [
        t.icon("git-commit"),
        t.link_to(title, page),
        copy.tooltip("コミットのハッシュをコピーする"),
    ];
    let when = (!c.committed_at.is_empty()).then(|| ago(t, &c.committed_at));
    line(t, parts.into_iter().chain(author).chain(when)).key(&c.oid)
}
