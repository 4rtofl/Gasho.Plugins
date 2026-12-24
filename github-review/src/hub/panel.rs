// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The panel of a pull request, beside the review page: where the Agent's review is, with what its verdict calls for; the
//! review's comment; the checks of its head; its body; and its latest comments. A link to GitHub has the rest.

use std::rc::Rc;

use gasho_plugin::gh::parts::{self, Post};
use gasho_plugin::gh::{self, CheckState};
use gasho_plugin::reads::{Latest, Watch, WatchAll};
use gasho_plugin::tree::{Align, Gap, NodeRef, Target, Tone, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, Session, View, ViewContext};
use gasho_plugin::{PluginError, daemons, js};

use crate::hub::detail::{self, Check, DETAILS, Detail, IMAGES, Images, ImagesKey, PrRef};
use crate::hub::fit::{TEXTS_MAX, fitted, share};
use crate::hub::listing::{Item, Listing, Pr, Spot, State, page_items};
use crate::hub::lists::{self, LISTS, source};
use crate::hub::progress::{AskKind, progress_of};
use crate::hub::review::kept_query;
use crate::hub::row::{progress_badge, progress_hint, state_look};
use crate::hub::servers::Servers;
use crate::hub::told::{self, Told};
use crate::hub::when;
use crate::hub::work::{self, Underway, Work};
use crate::verdict::without_mark;

/// The id of the panel, in gasho-plugin.json.
pub const ID: &str = "pr";
pub const REFRESH: &str = "refresh";

pub struct PrPanel(Rc<Shown>);

struct Shown {
    instance: String,
    context: Context,
    /// The lists of the review page, for where the pull request is on every working server.
    lists: WatchAll<lists::Key, Listing>,
    detail: Watch<detail::Key, Detail>,
    images: Watch<ImagesKey, Images>,
}

/// The pull request of the panel's arguments, `repo` and `number`.
fn target(context: &ViewContext) -> Option<PrRef> {
    let repo = context.param("repo")?;
    let (owner, name) = repo.split_once('/')?;
    let is_name = |s: &str| !s.is_empty() && !s.contains(|c| c == '/' || js::is_space(c));
    let number = context.param("number")?.parse().ok()?;
    let valid = is_name(owner) && is_name(name) && (1..=1_000_000_000).contains(&number);
    valid.then_some(PrRef { repo, number })
}

/// What the panel shows, and where it is read.
struct Found {
    pr: PrRef,
    /// As the review page lists it; None when none of its lists holds it.
    item: Option<Item>,
    machine: String,
}

impl Shown {
    fn keys(&self) -> Vec<lists::Key> {
        let query = kept_query(&self.context.get());
        let ready = Servers::now().ready;
        ready.into_iter().map(|s| (query.clone(), s.id)).collect()
    }

    /// None: its arguments are not right, or no working server can read it.
    fn found(&self) -> Option<Found> {
        let context = self.context.get();
        let pr = target(&context)?;
        let query = kept_query(&context);
        let ready = Servers::now().ready;
        let sources: Vec<_> = ready.iter().map(|s| source(s, &query)).collect();
        let lists: Vec<(&str, &Listing)> = sources
            .iter()
            .filter_map(|s| Some((s.server.id.as_str(), s.listing.as_deref()?)))
            .collect();
        let page = page_items(&lists, &query);
        let below = page.groups.into_iter().flat_map(|g| g.items);
        let item = page.requested.into_iter().chain(below).find(|i| pr.is(&i.pr));
        let listed = item.as_ref().and_then(|i| i.spots.first()).map(|s| &s.machine);
        let machine = listed.or(ready.first().map(|s| &s.id))?.clone();
        Some(Found { pr, item, machine })
    }

    /// What it reads goes by what it read before: the working server by the lists, the images by the texts.
    fn look(&self, found: Option<&Found>) -> (Latest<Detail>, Rc<Images>) {
        self.lists.update(&self.context, self.keys());
        self.detail
            .update(&self.context, found.map(|f| (f.machine.clone(), f.pr.clone())));
        let detail = self.detail.latest();
        let urls = detail.value.as_ref().map(|d| d.images()).filter(|u| !u.is_empty());
        let images = found.zip(urls).map(|(f, urls)| (f.machine.clone(), urls));
        self.images.update(&self.context, images);
        (detail, self.images.latest().value.unwrap_or_default())
    }
}

impl Told for Shown {
    fn changed(&self, what: &str) {
        if matches!(what, "machines" | "sessions" | work::WORK) {
            gasho_plugin::invalidate(&self.instance);
        }
    }
}

impl View for PrPanel {
    fn new(instance: String, context: Context) -> Self {
        let no_lists: [lists::Key; 0] = [];
        let shown = Rc::new(Shown {
            lists: LISTS.with(|r| r.watch_all(&instance, &context, no_lists)),
            detail: DETAILS.with(|r| r.watch(&instance, &context, None)),
            images: IMAGES.with(|r| r.watch(&instance, &context, None)),
            instance,
            context,
        });
        shown.look(shown.found().as_ref());
        told::add(&shown);
        Self(shown)
    }

    fn update(&self, _before: &ViewContext) {
        self.0.look(self.0.found().as_ref());
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let shown = &self.0;
        let context = shown.context.get();
        let found = shown.found();
        let (latest, images) = shown.look(found.as_ref());
        let Some(Found { pr, item, machine }) = found else {
            t.header("Pull request");
            let nothing: [NodeRef; 0] = [];
            return match target(&context) {
                Some(_) => t.callout(
                    Tone::Neutral,
                    "github-review の daemon の部分が動く working server がつながると、Pull request を読みます。",
                    nothing,
                ),
                None => t.callout(Tone::Danger, "Pull request の指定が正しくありません。", nothing),
            };
        };
        let item = item.or_else(|| Some(own_item(latest.value.as_deref()?, &machine)));
        let now = gasho_plugin::time::now();
        let sessions = daemons::sessions();
        let work = item.as_ref().map(|item| {
            let query = kept_query(&context);
            work::look(item, &sessions, now, || read_again(query, item.clone(), pr.clone()))
        });
        Panel {
            pr,
            item,
            work,
            latest,
            images: &images,
            sessions: &sessions,
            now: now as i64,
            utc_offset: context.app.utc_offset,
        }
        .draw(t)
    }

    async fn handle(&self, event: UiEvent, _screen: Screen) -> Result<(), PluginError> {
        if event.action == REFRESH {
            self.0.detail.reload();
        }
        Ok(())
    }
}

/// A pull request that no list holds, from what was read of it alone.
fn own_item(detail: &Detail, machine: &str) -> Item {
    let mut pr = detail.pr.clone();
    let place = pr.place.take();
    let spot = |place| Spot {
        machine: machine.to_owned(),
        place,
    };
    Item {
        pr,
        spots: place.map(spot).into_iter().collect(),
    }
}

/// Reads GitHub again for what is shown of a pull request: what was read of it alone, and the lists of the working servers
/// it is on.
async fn read_again(query: String, item: Item, pr: PrRef) {
    let mut machines: Vec<String> = item.spots.into_iter().map(|s| s.machine).collect();
    machines.dedup();
    detail::read_again(&machines, &pr).await;
    let lists = LISTS.with(Clone::clone);
    for machine in machines {
        // Why it failed is with the list.
        let _ = lists.read_again(&(query.clone(), machine)).await;
    }
}

/// What the panel is drawn from.
struct Panel<'a> {
    pr: PrRef,
    item: Option<Item>,
    work: Option<Work>,
    latest: Latest<Detail>,
    images: &'a Images,
    sessions: &'a [Session],
    /// In milliseconds since 1970.
    now: i64,
    /// How many minutes the person's clock is ahead of UTC.
    utc_offset: i32,
}

impl Panel<'_> {
    fn draw<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let PrRef { repo, number } = &self.pr;
        let pr = self.item.as_ref().map(|i| &i.pr);
        let title = pr.map_or_else(|| format!("#{number}"), |pr| pr.title.clone());
        let url = pr.map_or_else(
            || format!("https://github.com/{repo}/pull/{number}"),
            |pr| pr.url.clone(),
        );
        t.header(title).subtitle(format!("{repo} #{number}")).actions([
            self.latest.reload_button(t, REFRESH),
            t.button("GitHub", Target::url(url)).icon("external-link").ghost(),
        ]);
        let nothing: [NodeRef; 0] = [];
        let mut parts = Vec::new();
        if let Some(why) = &self.latest.error {
            parts.push(t.callout(Tone::Danger, why, nothing));
        }
        if let (Some(item), Some(work)) = (&self.item, &self.work) {
            parts.push(self.progress(t, item, work));
        }
        match &self.latest.value {
            Some(detail) => parts.extend(self.body(t, detail)),
            None if self.latest.reading => parts.push(t.progress("読み込み中…")),
            None => {}
        }
        t.column(parts).gap(Gap::Large)
    }

    /// Where the review is, and what its verdict calls for.
    fn progress<'t>(&self, t: &'t Tree, item: &Item, work: &Work) -> NodeRef<'t> {
        let pr = &item.pr;
        let is_open = pr.state == State::Open;
        let opened = when::opened(
            pr.author.as_deref(),
            pr.created_at.as_deref(),
            self.now,
            self.utc_offset,
        );
        let state = state_look(pr);
        let mut first = vec![
            t.icon(state.icon()),
            t.text(format!("{} · {opened} ·", state.label)).small(),
            t.text(head_name(pr)).mono(),
        ];
        if pr.fork {
            first.push(t.text("· fork から").small());
        }
        let progress = progress_of(item, self.sessions);
        let second = match progress {
            Some(p) => t.row([progress_badge(t, p), t.text(progress_hint(p)).small()]),
            None if is_open => t.text("Agent のレビュー結果はまだありません").small(),
            None => t.text("閉じられています").small(),
        };
        let mut lines = vec![t.row(first).align(Align::Center), second];
        let there = |s: &Spot| s.place.worktree.as_ref().is_some_and(|w| !w.missing);
        let is_placed = item.spots.iter().any(there);
        if let Some(shown) = work
            .shown
            .filter(|_| is_placed && (work.ask.is_some() || (pr.own && is_open)))
        {
            lines.push(running(t, shown, work.going.is_some()));
        }
        if is_placed && let Some(why) = work.ask.and_then(|a| a.blocked) {
            lines.push(t.text(why).small().tone(Tone::Warning));
        }
        if work.ask.is_some() && !is_placed {
            let why = "この Pull request の worktree が無いので、Agent に頼めません。";
            lines.push(t.text(why).small());
        }
        t.card(lines).key("progress")
    }

    fn body<'t>(&self, t: &'t Tree, detail: &Detail) -> Vec<NodeRef<'t>> {
        let pr = &detail.pr;
        let mark = self.item.as_ref().and_then(|i| i.pr.mark.as_ref()).map(|m| &m.url);
        // Each with its text as it shows, without the mark of the review.
        let texts: Vec<String> = detail.comments.iter().map(|c| without_mark(&c.body)).collect();
        let each = share(
            texts.iter().map(String::as_str).chain([detail.body.as_str()]),
            TEXTS_MAX,
        );
        let mut review = None;
        let mut others = Vec::new();
        for (c, text) in detail.comments.iter().zip(&texts) {
            let (text, is_cut) = fitted(text, each);
            let card = Post::new(c.author.as_deref(), c.at.as_deref().unwrap_or_default(), &text)
                .key(&c.url)
                .url(Some(&c.url))
                .images(self.images)
                .children(is_cut.then(|| rest(t, &c.url)))
                .draw(t);
            if review.is_none() && mark == Some(&c.url) {
                review = Some(card);
            } else {
                others.push(card);
            }
        }
        let review = match (review, mark) {
            (Some(card), _) => card,
            (None, Some(url)) => t.link("GitHub でレビュー結果のコメントを見る", url),
            (None, None) => said(t, "Agent のレビュー結果のコメントはまだありません。"),
        };

        let count = others.len() as u64 + detail.comments_more;
        let mut comments = Vec::new();
        if others.is_empty() {
            comments.push(said(t, "ほかのコメントはありません。"));
        } else if detail.comments_more > 0 {
            let older = format!("それより前の {} 件は GitHub で見る", detail.comments_more);
            comments.push(t.link(older, &pr.url));
        }
        comments.extend(others);

        let body = if js::trim(&detail.body).is_empty() {
            vec![said(t, "説明はありません。")]
        } else {
            let (text, is_cut) = fitted(&detail.body, each);
            let swaps = self.images.iter().filter(|(url, _)| text.contains(*url));
            let shown = swaps.fold(t.markdown(&*text), |m, (url, src)| m.swap_image(url, src));
            [shown].into_iter().chain(is_cut.then(|| rest(t, &pr.url))).collect()
        };
        vec![
            t.section("レビューの結果", [review]).key("review"),
            checks(t, &detail.checks),
            t.section("本文", [t.card(body)]).key("body"),
            t.section("コメント", comments)
                .trailing([t.text(format!("{count} 件")).small()])
                .key("comments"),
            t.link(
                "変更されたファイル・commit・レビューのコメントは GitHub で見る",
                &pr.url,
            ),
        ]
    }
}

/// The branch of its head, with whose fork it is in.
fn head_name(pr: &Pr) -> String {
    match &pr.head_owner {
        Some(owner) if pr.fork => format!("{owner}:{}", pr.branch),
        _ => pr.branch.clone(),
    }
}

fn said<'t>(t: &'t Tree, text: &str) -> NodeRef<'t> {
    t.text(text).muted()
}

/// Under a text that was cut.
fn rest<'t>(t: &'t Tree, url: &str) -> NodeRef<'t> {
    t.link("長いので、ここから先は GitHub で見る", url)
}

/// What shows in place of the buttons that ask an Agent for something. `is_going`: not only until GitHub is read again.
pub fn running(t: &Tree, shown: Underway, is_going: bool) -> NodeRef<'_> {
    let (text, hint) = match shown {
        Underway::Asked(AskKind::Merge) => (
            "マージしてもらっています",
            "「マージしてもらう」を頼み、worktree のセッションが作業しています",
        ),
        Underway::Asked(AskKind::SendBack) => (
            "差し戻してもらっています",
            "「差し戻す」を頼み、worktree のセッションが作業しています",
        ),
        Underway::Asked(AskKind::Fix) => (
            "修正してもらっています",
            "「修正してもらう」を頼み、worktree のセッションが作業しています",
        ),
        Underway::Review => (
            "レビューしてもらっています",
            "worktree のセッションがレビューしています。終わると、結果に合うボタンが出ます",
        ),
        Underway::Session => (
            "セッションが作業しています",
            "worktree のセッションの作業が終わると、ボタンが出ます",
        ),
    };
    let hint = if is_going {
        hint
    } else {
        "セッションの作業が終わったので、Pull request の状態を GitHub から読み直しています"
    };
    t.row([t.spinner(), t.badge(text).tooltip(hint)])
        .gap(Gap::Small)
        .align(Align::Center)
}

fn checks<'t>(t: &'t Tree, checks: &[Check]) -> NodeRef<'t> {
    let checks: Vec<gh::Check> = checks.iter().map(Into::into).collect();
    let shown = parts::shown_checks(&checks);
    let failed = shown.iter().filter(|c| c.state == CheckState::Failure).count();
    let count = match (shown.len(), failed) {
        (0, _) => None,
        (all, 0) => Some(format!("{all} 件")),
        (all, failed) => Some(format!("{all} 件・失敗 {failed} 件")),
    };
    t.section("チェック", [parts::checks(t, &checks)])
        .trailing(count.map(|c| t.text(c).small()))
        .key("checks")
}
