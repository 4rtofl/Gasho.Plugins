// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The form of a new meeting: what is to be talked about, for how long, and by which AIs.

use std::cell::RefCell;

use gasho_plugin::PluginError;
use gasho_plugin::daemons::{self, CallOptions, WorkingServer};
use gasho_plugin::js::trim;
use gasho_plugin::reads::Watch;
use gasho_plugin::text::from_json;
use gasho_plugin::tree::{
    EventValue, FieldKind, FieldValue, Gap, HeaderRef, NodeRef, SelectOption, Submit, Target, Tone, Tree, UiEvent,
};
use gasho_plugin::view::{Context, Screen};
use serde::Deserialize;
use serde_json::json;

use super::PAGE;
use super::meetings::{LISTS, MeetingRef};
use super::models::{self, Asked, Offer, Offers};
use super::repositories;
use super::servers::{NOT_RUNNING, is_ready};
use crate::types::*;

/// What a participant is told apart by, besides its name: a sign and its colour.
pub const LOOKS: [(&str, &str); MAX_PARTICIPANTS] = [
    ("◆", "#fbbf24"),
    ("●", "#38bdf8"),
    ("▲", "#34d399"),
    ("■", "#a78bfa"),
    ("★", "#fb7185"),
];

/// Who has a part in the meeting: a participant by its number in the form, or one of the two that run it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Participant(u32),
    Router,
    MinutesWriter,
}

impl Role {
    fn key(self) -> String {
        match self {
            Self::Participant(n) => format!("ai-{n}"),
            Self::Router => "router".into(),
            Self::MinutesWriter => "minutes".into(),
        }
    }
}

/// A number of the form, as it was typed.
struct Number {
    name: &'static str,
    label: &'static str,
    min: i64,
    max: i64,
    /// Said when it is not between them.
    wrong: &'static str,
    unit: &'static str,
    typed: String,
}

impl Number {
    fn value(&self) -> Result<i64, String> {
        let number = self.typed.trim().parse::<f64>().unwrap_or(f64::NAN).trunc();
        if number >= self.min as f64 && number <= self.max as f64 {
            return Ok(number as i64);
        }
        let Self {
            wrong, min, max, unit, ..
        } = self;
        Err(format!("{wrong}は {min}〜{max} {unit}で入力してください。"))
    }

    fn draw<'t>(&self, t: &'t Tree, usual: i64) -> NodeRef<'t> {
        let field = t
            .field(self.name, self.label)
            .kind(FieldKind::Number)
            .value(usual.to_string())
            .min(self.min as f64)
            .max(self.max as f64)
            .on_change(self.name)
            .key(self.name);
        match self.value() {
            Ok(_) => field,
            Err(why) => field.error(why),
        }
    }
}

struct Draft {
    /// As it was told last: the field has it, and what was typed since.
    topic: String,
    /// There is something in the field, which is told at once.
    is_written: bool,
    minutes: Number,
    turns: Number,
    participants: Vec<(u32, ModelConfig)>,
    /// How many participants there have been, for their numbers.
    made: u32,
    router: Option<ModelConfig>,
    minutes_writer: Option<ModelConfig>,
    /// What the models were picked from.
    offers: Offers,
    /// The path of the one they are to talk about.
    repository: Option<String>,
    /// What it was picked from.
    repositories: Vec<Repository>,
    is_starting: bool,
}

impl Draft {
    fn new() -> Self {
        let mut out = Self {
            topic: String::new(),
            is_written: false,
            minutes: Number {
                name: "minutes",
                label: "制限時間（分）",
                min: MIN_DURATION_MINUTES,
                max: MAX_DURATION_MINUTES,
                wrong: "制限時間",
                unit: "分",
                typed: DEFAULT_DURATION_MINUTES.to_string(),
            },
            turns: Number {
                name: "turns",
                label: "発言数の上限（AI の合計）",
                min: MIN_MAX_TURNS,
                max: MAX_MAX_TURNS,
                wrong: "発言数の上限",
                unit: "",
                typed: DEFAULT_MAX_TURNS.to_string(),
            },
            participants: Vec::new(),
            made: 0,
            router: None,
            minutes_writer: None,
            offers: Offers::default(),
            repository: None,
            repositories: Vec::new(),
            is_starting: false,
        };
        out.offer(Offers::default());
        out
    }

    fn add(&mut self, config: ModelConfig) {
        self.made += 1;
        self.participants.push((self.made, config));
    }

    /// The models that can be picked now: those that were picked stay while they can.
    fn offer(&mut self, offers: Offers) {
        let still = |picked: &ModelConfig| models::still(&offers.talking, picked);
        let kept: Vec<_> = self
            .participants
            .iter()
            .filter_map(|(n, c)| Some((*n, still(c)?)))
            .collect();
        self.router = self
            .router
            .as_ref()
            .and_then(still)
            .or_else(|| models::usual_router(&offers.talking));
        let writer = self.minutes_writer.as_ref();
        self.minutes_writer = writer
            .and_then(|w| models::still(&offers.minutes, w))
            .or_else(|| models::usual_minutes_writer(&offers.minutes));
        self.participants = kept;
        if self.participants.len() < MIN_PARTICIPANTS {
            self.participants.clear();
            for config in models::usual_participants(&offers.talking) {
                self.add(config);
            }
        }
        self.offers = offers;
    }

    /// The repositories that can be picked now: the one that was picked stays while it can.
    fn offer_repositories(&mut self, repositories: &[Repository]) {
        self.repository
            .take_if(|picked| !repositories.iter().any(|r| r.path == *picked));
        self.repositories = repositories.to_vec();
    }

    fn pick_repository(&mut self, path: String) {
        self.repository = Some(path).filter(|p| !p.is_empty());
    }

    /// Those that get to see code of the repository: Claude Code reads it, and tells all that have a part of it.
    fn companies(&self) -> Vec<&'static str> {
        let others = [&self.router, &self.minutes_writer].into_iter().flatten();
        let agents: Vec<_> = self
            .participants
            .iter()
            .map(|(_, c)| c)
            .chain(others)
            .map(|c| c.agent)
            .collect();
        let all = [(Agent::Codex, "OpenAI"), (Agent::Antigravity, "Google")];
        let there = all.into_iter().filter(|(agent, _)| agents.contains(agent));
        ["Anthropic"].into_iter().chain(there.map(|(_, name)| name)).collect()
    }

    fn roles(&self) -> Vec<Role> {
        let participants = self.participants.iter().map(|(n, _)| Role::Participant(*n));
        participants.chain([Role::Router, Role::MinutesWriter]).collect()
    }

    fn picked(&mut self, role: Role) -> Option<&mut ModelConfig> {
        match role {
            Role::Participant(n) => self.participants.iter_mut().find(|(of, _)| *of == n).map(|(_, c)| c),
            Role::Router => self.router.as_mut(),
            Role::MinutesWriter => self.minutes_writer.as_mut(),
        }
    }

    fn offered(&self, role: Role) -> &[Offer] {
        match role {
            Role::MinutesWriter => &self.offers.minutes,
            _ => &self.offers.talking,
        }
    }

    /// A select was changed: "model" to a model, which keeps the effort when it has it, or "effort" to one of its own.
    fn pick(&mut self, what: &str, role: Role, value: &str) {
        let Some(now) = self.picked(role).cloned() else { return };
        let (key, effort) = match what {
            "model" => (value.to_owned(), &*now.effort),
            _ => (models::key_of(&now), value),
        };
        let found = self.offered(role).iter().find(|o| o.key() == key);
        let next = found.map(|o| o.with(effort));
        if let (Some(next), Some(picked)) = (next, self.picked(role)) {
            *picked = next;
        }
    }

    /// The values of the form, as they were when it was sent.
    fn take(&mut self, fields: &[(String, FieldValue)]) {
        let text = |name: &str| {
            fields.iter().find_map(|(n, v)| match v {
                FieldValue::Text(text) if n == name => Some(text.clone()),
                _ => None,
            })
        };
        if let Some(topic) = text("topic") {
            self.is_written = !topic.is_empty();
            self.topic = topic;
        }
        if let Some(path) = text("repository") {
            self.pick_repository(path);
        }
        for number in [&mut self.minutes, &mut self.turns] {
            number.typed = text(number.name).unwrap_or(std::mem::take(&mut number.typed));
        }
        for role in self.roles() {
            for what in ["model", "effort"] {
                if let Some(value) = text(&format!("{what} {}", role.key())) {
                    self.pick(what, role, &value);
                }
            }
        }
    }

    /// The topic as the field may have it: it is told a little after it is typed.
    fn has_topic(&self) -> bool {
        self.is_written && (self.topic.is_empty() || !trim(&self.topic).is_empty())
    }

    /// What `start` takes, or what is wrong with it.
    fn params(&self) -> Result<serde_json::Value, String> {
        let topic = trim(&self.topic);
        if topic.is_empty() {
            return Err("議題を入力してください。".into());
        }
        let (minutes, turns) = (self.minutes.value()?, self.turns.value()?);
        let participants: Vec<_> = self.participants.iter().map(|(_, c)| c).collect();
        let mut params = json!({
            "topic": topic,
            "durationMinutes": minutes,
            "maxTurns": turns,
            "participants": participants,
            "router": self.router,
            "minutesWriter": self.minutes_writer,
        });
        if let Some(path) = &self.repository {
            params["repository"] = json!(path);
        }
        Ok(params)
    }
}

/// Where the meeting is to be held.
pub struct Place<'a> {
    pub server: Option<&'a WorkingServer>,
    /// Which one was chosen is not known yet.
    pub is_reading: bool,
    /// The meeting that goes on there: no other can be started.
    pub active: Option<MeetingRef>,
    /// The screen has no room for an AI's selects beside its name.
    pub is_narrow: bool,
}

impl Place<'_> {
    /// Why no meeting can be started there.
    /// `not_running`: what the Gasho server says of a daemon part that does not run there.
    fn problem(&self, offers: &Offers, not_running: Option<String>) -> Option<String> {
        let Some(server) = self.server else {
            return Some(
                "working server が見つかりません。Gasho に working server を接続してからやり直してください。".into(),
            );
        };
        let name = &server.machine.name;
        if !server.online {
            return Some(format!(
                "{name} はオフラインです。接続を待つか、設定で別の working server を選んでください。"
            ));
        }
        if !is_ready(server) {
            if let Some(why) = not_running {
                return Some(format!(
                    "{name}：{why}\n設定で別の working server を選ぶこともできます。"
                ));
            }
            return Some(format!(
                "{name} で会議を始める準備ができていません。このサーバーでプラグインを有効にするか、設定で別の working server を選んでください。"
            ));
        }
        offers.talking.is_empty().then(|| {
            format!(
                "{name} で使える Claude Code または Codex が見つかりません。ログインを確認するか、設定で別の working server を選んでください。"
            )
        })
    }
}

/// The answer of `start`: the meeting, of which the page needs its id.
#[derive(Deserialize)]
struct Started {
    id: String,
}

pub struct NewMeeting {
    instance: String,
    models: Watch<Asked, Models>,
    repositories: Watch<String, Repositories>,
    not_running: Watch<String, ()>,
    draft: RefCell<Draft>,
}

impl NewMeeting {
    pub fn new(instance: &str, context: &Context) -> Self {
        Self {
            instance: instance.into(),
            models: models::READ.with(|r| r.watch(instance, context, None)),
            repositories: repositories::READ.with(|r| r.watch(instance, context, None)),
            not_running: NOT_RUNNING.with(|r| r.watch(instance, context, None)),
            draft: RefCell::new(Draft::new()),
        }
    }

    /// Looks at the models and the repositories of the working server it is to be held on.
    pub fn look(&self, context: &Context, server: Option<&WorkingServer>) {
        self.models.update(context, server.and_then(models::to_ask));
        let read = self.models.latest().value;
        let offers = server.map(|s| models::offers(s, read.as_deref())).unwrap_or_default();
        let online = |ready: bool| {
            let it = server.filter(|s| s.online && is_ready(s) == ready);
            it.map(|s| s.machine.id.clone())
        };
        self.repositories.update(context, online(true));
        self.not_running.update(context, online(false));
        let read = self.repositories.latest().value;
        let repositories = read.as_ref().map_or(&[][..], |r| &r.repositories);
        let mut draft = self.draft.borrow_mut();
        if draft.offers != offers {
            draft.offer(offers);
        }
        if draft.repositories != repositories {
            draft.offer_repositories(repositories);
        }
    }

    pub fn header<'t>(&self, t: &'t Tree, place: &Place<'_>) -> HeaderRef<'t> {
        let head = t.header("新しい会議").icon("messages-square");
        let Some(server) = place.server.filter(|_| !place.is_reading) else {
            return head;
        };
        head.actions([
            t.text(format!("{} で動きます", server.machine.name)).small(),
            t.link_to("設定で変える", Target::gasho("settings")),
        ])
    }

    pub fn render<'t>(&self, t: &'t Tree, place: &Place<'_>) -> NodeRef<'t> {
        let draft = &*self.draft.borrow();
        let problem = place
            .problem(&draft.offers, self.not_running.latest().error)
            .filter(|_| !place.is_reading);
        let mut shown = Vec::new();
        if let Some(problem) = &problem {
            let settings = place.server.map(|_| t.link_to("設定を開く", Target::gasho("settings")));
            shown.push(t.callout(Tone::Neutral, problem, settings).key("problem"));
        }
        if let (Some(active), Some(server)) = (&place.active, place.server) {
            let text = format!(
                "{} では現在進行中の会議があります（同時に進められる会議は 1 つです）。",
                server.machine.name
            );
            let open = t.button("進行中の会議を開く", active.target());
            shown.push(t.callout(Tone::Warning, text, [open]).key("active"));
        }

        let can_start = !place.is_reading
            && problem.is_none()
            && place.active.is_none()
            && draft.has_topic()
            && draft.minutes.value().is_ok()
            && draft.turns.value().is_ok()
            && !draft.is_starting;
        let label = if draft.is_starting {
            "開始しています…"
        } else {
            "会議を始める"
        };
        let mut submit = Submit::new(label, "start");
        if !can_start {
            submit = submit.disabled();
        }
        let topic = t
            .field("topic", "議題")
            .multiline()
            .placeholder("議論したいテーマや迷っている判断を書いてください…")
            .hint(format!("{} / 4,000", grouped(trim(&draft.topic).chars().count())))
            .max_length(MAX_TOPIC_CHARS as u32)
            .on_edit("topic-edited")
            .on_change("topic")
            .key("topic");
        let numbers = t.row([
            draft.minutes.draw(t, DEFAULT_DURATION_MINUTES),
            draft.turns.draw(t, DEFAULT_MAX_TURNS),
        ]);
        let ais = [
            participants(t, draft, place.is_narrow),
            others(t, draft, place.is_narrow),
        ];
        let fields = [topic].into_iter().chain(repository(t, draft)).chain([numbers]);
        let form = t
            .form(fields.chain(ais), [submit])
            .key("form")
            .when(draft.is_starting, |f| f.busy().disabled());
        shown.push(form);
        t.column(shown).gap(Gap::Large)
    }

    pub async fn handle(&self, event: UiEvent, machine: Option<String>, screen: &Screen) -> Result<(), PluginError> {
        let role = |draft: &Draft| {
            let of = event.key.as_deref()?.split_once(' ')?.1;
            draft.roles().into_iter().find(|r| r.key() == of)
        };
        {
            let draft = &mut *self.draft.borrow_mut();
            match (&*event.action, event.value) {
                ("topic-edited", EventValue::Flag(written)) => {
                    draft.is_written = written;
                    draft.topic.clear();
                }
                ("topic", EventValue::Text(text)) => {
                    draft.is_written = !text.is_empty();
                    draft.topic = text;
                }
                ("minutes", EventValue::Text(text)) => draft.minutes.typed = text,
                ("turns", EventValue::Text(text)) => draft.turns.typed = text,
                ("repository", EventValue::Text(path)) => draft.pick_repository(path),
                (what @ ("model" | "effort"), EventValue::Text(value)) => {
                    if let Some(role) = role(draft) {
                        draft.pick(what, role, &value);
                    }
                }
                ("add", _) => {
                    let (n, offers) = (draft.participants.len(), &draft.offers.talking);
                    if n < MAX_PARTICIPANTS && !offers.is_empty() {
                        draft.add(offers[n % offers.len()].with(""));
                    }
                }
                ("take-out", _) if draft.participants.len() > MIN_PARTICIPANTS => {
                    if let Some(Role::Participant(n)) = role(draft) {
                        draft.participants.retain(|(of, _)| *of != n);
                    }
                }
                ("start", EventValue::Form(fields)) if !draft.is_starting => {
                    draft.take(&fields);
                    draft.is_starting = true;
                }
                _ => return Ok(()),
            }
        }
        gasho_plugin::invalidate(&self.instance);
        if event.action != "start" {
            return Ok(());
        }
        let params = self.draft.borrow().params();
        let started = async {
            let machine = machine.ok_or_else(|| PluginError::user("working server が見つかりません。"))?;
            let params = params.map_err(PluginError::user)?;
            start(machine, &params.to_string()).await
        };
        let started = started.await;
        self.draft.borrow_mut().is_starting = false;
        gasho_plugin::invalidate(&self.instance);
        let MeetingRef { machine, id } = started?;
        LISTS.with(|l| l.reload(&machine));
        screen.open_page(PAGE, &[("machine".into(), machine), ("meeting".into(), id)]);
        Ok(())
    }
}

async fn start(machine: String, params: &str) -> Result<MeetingRef, PluginError> {
    let options = CallOptions {
        summary: Some("Conversession の会議を始める".into()),
        timeout: None,
    };
    let answer = daemons::call_with(&machine, "start", params, options).await?;
    let started: Started = from_json(&answer).map_err(|e| PluginError::internal(format!("start on {machine}: {e}")))?;
    Ok(MeetingRef {
        machine,
        id: started.id,
    })
}

/// The select of the repository they are to talk about, when there is any.
fn repository<'t>(t: &'t Tree, draft: &Draft) -> Option<NodeRef<'t>> {
    if draft.repositories.is_empty() {
        return None;
    }
    let all = draft.repositories.iter();
    let all = all.map(|r| SelectOption::new(&*r.path, &*r.name).hint(&*r.path));
    let options = [SelectOption::new("", "選ばない")].into_iter().chain(all);
    let picked = draft.repository.as_deref().unwrap_or_default();
    let goes_to = format!(
        "コードの抜粋は、AI の会社（{}）に送られます。",
        draft.companies().join("・")
    );
    let hint = match picked {
        "" => format!("選ぶと、AI がそのコードを読んで話します。{goes_to}"),
        _ => format!(
            "始めの 1〜4 分で、AI がコードを読みます（制限時間には入りません）。{goes_to}\
             .env や鍵のファイルは読みませんが、ほかのファイルに書いたパスワードなどは送られることがあります。"
        ),
    };
    let select = t.select("repository", "リポジトリ（任意）", picked, options);
    Some(select.hint(hint).on_change("repository").key("repository"))
}

fn participants<'t>(t: &'t Tree, draft: &Draft, is_narrow: bool) -> NodeRef<'t> {
    let configs: Vec<ModelConfig> = draft.participants.iter().map(|(_, c)| c.clone()).collect();
    let names = display_names(&configs);
    let is_least = configs.len() <= MIN_PARTICIPANTS;
    let rows = (0..)
        .zip(&draft.participants)
        .zip(&names)
        .map(|((at, (n, config)), name)| {
            let (sign, color) = LOOKS[at % LOOKS.len()];
            let role = Role::Participant(*n);
            let remove = t
                .button("", "take-out")
                .icon("x")
                .ghost()
                .tooltip(format!("{name} を外す"))
                .key(format!("remove {}", role.key()))
                .when(is_least, NodeRef::disabled);
            let badge = t.badge(format!("{sign} {name}")).color(color);
            let picks = picks(t, draft, role, &format!("参加 AI {}（{name}）", at + 1), config);
            let card = match is_narrow {
                true => t.card([t.row([badge, remove]).spread(), t.row(picks)]),
                false => t.card([t.row([badge].into_iter().chain(picks).chain([remove]))]),
            };
            card.key(role.key())
        });
    let is_most = configs.len() >= MAX_PARTICIPANTS || draft.offers.talking.is_empty();
    let add = t
        .button("AI を追加", "add")
        .icon("plus")
        .key("add")
        .when(is_most, NodeRef::disabled);
    let title = format!("参加 AI（{} / {MAX_PARTICIPANTS} 体）", configs.len());
    t.section(title, rows).trailing([add]).key("participants")
}

/// The two that run the meeting.
fn others<'t>(t: &'t Tree, draft: &Draft, is_narrow: bool) -> NodeRef<'t> {
    let mut shown = Vec::new();
    let both = [
        ("ルーター", Role::Router, &draft.router),
        ("議事録担当", Role::MinutesWriter, &draft.minutes_writer),
    ];
    for (label, role, config) in both {
        if let Some(config) = config {
            let name = t.text(label);
            let picks = picks(t, draft, role, label, config);
            let row = match is_narrow {
                true => t.column([name, t.row(picks)]).gap(Gap::Small),
                false => t.row([name].into_iter().chain(picks)),
            };
            shown.push(row.key(role.key()));
        }
    }
    if draft
        .minutes_writer
        .as_ref()
        .is_some_and(|w| w.agent == Agent::Antigravity)
    {
        let note = "Antigravity を議事録担当に選んだ場合、Google の規約上の扱いははっきりしていません。また、議事録作成のために会議のログが Google に送られます。呼び出しは 1 会議につき 1 回だけで、失敗しても自動では再試行・他モデルへの切り替えを行いません。";
        let none: [NodeRef<'t>; 0] = [];
        shown.push(t.callout(Tone::Warning, note, none).key("antigravity"));
    }
    t.section("進行役（ルーター・議事録担当）", [t.card(shown)])
        .key("others")
}

/// The selects of a model and its effort.
fn picks<'t>(t: &'t Tree, draft: &Draft, role: Role, label: &str, config: &ModelConfig) -> [NodeRef<'t>; 2] {
    let offers = draft.offered(role);
    let named = |o: &Offer| SelectOption::new(o.key(), &*o.label).group(models::name_of(o.agent));
    let missing = draft
        .offers
        .missing
        .iter()
        .filter(|(agent, _)| *agent != Agent::Antigravity || role == Role::MinutesWriter)
        .map(|(agent, why)| {
            let name = models::name_of(*agent);
            SelectOption::new(format!("no {name}"), name).hint(*why).disabled()
        });
    let key = models::key_of(config);
    let of_model = offers.iter().find(|o| o.key() == key);
    let efforts = of_model.map_or(&[][..], |o| &o.efforts);
    let model = t
        .select(
            format!("model {}", role.key()),
            format!("{label}のモデル"),
            key,
            offers.iter().map(named).chain(missing),
        )
        .on_change("model")
        .key(format!("model {}", role.key()));
    let options: Vec<_> = match efforts {
        [] => vec![SelectOption::new("", "—")],
        _ => efforts.iter().map(|e| SelectOption::new(e, e)).collect(),
    };
    let effort = t
        .select(
            format!("effort {}", role.key()),
            format!("{label}のエフォート"),
            &*config.effort,
            options,
        )
        .on_change("effort")
        .key(format!("effort {}", role.key()))
        .when(efforts.is_empty(), NodeRef::disabled);
    [model, effort]
}

/// "1,234".
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
