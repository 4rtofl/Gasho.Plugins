// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the AIs are asked: in the opening round, in the discussion, for the next speaker, for a search and for the
//! minutes.

use gasho_plugin::text::js_head;

use crate::types::{
    Entry, MAX_RESEARCH_PER_MEETING, Meeting, Participant, PendingResearch, Phase, Presence, Said, Status,
};

/// Beyond this many characters of log, older middle AI turns are omitted so long meetings do not time out.
const MAX_LOG_CHARS: usize = 120_000;
const OMISSION_HEADROOM_CHARS: usize = 512;

/// The first questions, from the top by the number of participants.
pub const DEFAULT_OPENING_PROMPTS: [&str; 5] = [
    "やるとしたら、いちばん強い理由は何か",
    "やめるとしたら、いちばん強い理由は何か",
    "この議題が当然だと思っている前提で、怪しいものは何か",
    "まだ誰も挙げなさそうな別案は何か",
    "実際にやると、最初につまずくのはどこか",
];

const SPEAKING_RULES: &str = "話し方のルール：
- 1〜2 文の自然な口語で話す。相槌・疑問・一言のツッコミ・独り言だけでもよい
- 箇条書き・見出し・プレゼン調は使わない
- 「ちょっと発言いいですか？」「少し整理しますね」などと前置きしたときだけ、3〜5 文まで話せる
- 安易に賛同したり褒め合ったりせず、違和感・反論・別案・前提への疑問を先に出す";

/// Its name, and what is to be done in it.
fn phase_info(phase: Phase) -> (&'static str, &'static str) {
    match phase {
        Phase::Early => ("序盤", "論点と案を広げる"),
        Phase::Mid => ("中盤", "対立点を掘り下げる"),
        Phase::Late => ("終盤", "合意できる点と残る論点を絞る"),
    }
}

/// "09:05".
fn format_remaining(ms: i64) -> String {
    let secs = ms.max(0).saturating_add(999) / 1000;
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

fn format_entry(m: &Meeting, e: &Entry) -> Option<String> {
    match &e.what {
        Said::Human { text } => Some(format!("[人間（あなた）] {text}")),
        Said::System { text, .. } => Some(format!("[進行] {text}")),
        Said::Ai {
            participant_id,
            speech,
            monologue,
            sources,
            ..
        } => {
            let mut lines = Vec::new();
            let name = m.participant(participant_id).map_or(participant_id, |p| &p.name);
            if let Some(speech) = speech.as_deref().filter(|s| !s.is_empty()) {
                let sources = sources.as_deref().unwrap_or_default();
                let from = match sources {
                    [] => String::new(),
                    _ => format!(" (出典: {})", sources.join(", ")),
                };
                lines.push(format!("[{name}] {speech}{from}"));
            }
            if let Some(monologue) = monologue.as_deref().filter(|s| !s.is_empty()) {
                lines.push(format!("[{name} の独り言] {monologue}"));
            }
            (!lines.is_empty()).then(|| lines.join("\n"))
        }
    }
}

/// All that was said so far, thought aloud too. When a very long meeting exceeds [`MAX_LOG_CHARS`], the opening stances,
/// every human message and the most recent discussion turns stay, and older middle AI turns are omitted.
fn format_log(m: &Meeting) -> String {
    if m.entries.is_empty() {
        return "（まだ発言はありません）".into();
    }
    let rendered: Vec<(&Entry, String, usize)> = m
        .entries
        .iter()
        .filter_map(|e| {
            let text = format_entry(m, e)?;
            let chars = text.chars().count();
            Some((e, text, chars))
        })
        .collect();
    let total_chars: usize = rendered.iter().map(|(_, _, c)| *c).sum::<usize>() + rendered.len().saturating_sub(1);
    if total_chars <= MAX_LOG_CHARS {
        return rendered.into_iter().map(|(_, t, _)| t).collect::<Vec<_>>().join("\n");
    }

    let budget = MAX_LOG_CHARS.saturating_sub(OMISSION_HEADROOM_CHARS);
    let mut kept = vec![false; rendered.len()];
    let mut used = 0;
    for (i, (e, _, chars)) in rendered.iter().enumerate() {
        let is_anchor = matches!(
            &e.what,
            Said::Human { .. }
                | Said::Ai {
                    stage: Status::Opening,
                    ..
                }
        );
        if is_anchor && used + chars < budget {
            kept[i] = true;
            used += chars + 1;
        }
    }
    for i in (0..rendered.len()).rev() {
        if kept[i] {
            continue;
        }
        let chars = rendered[i].2;
        if used + chars >= budget {
            break;
        }
        kept[i] = true;
        used += chars + 1;
    }

    let mut lines: Vec<String> = Vec::new();
    let mut omitted = 0_usize;
    for (keep, (_, text, _)) in kept.into_iter().zip(rendered) {
        if keep {
            if omitted > 0 {
                lines.push(format!("（中略：この間の {omitted} 件の発言を省略しました）"));
                omitted = 0;
            }
            lines.push(text);
        } else {
            omitted += 1;
        }
    }
    if omitted > 0 {
        lines.push(format!("（中略：この間の {omitted} 件の発言を省略しました）"));
    }
    lines.join("\n")
}

/// Asks the router whether the topic needs first questions of its own: the usual ones are for a topic of yes or no.
pub fn opening_rewrite(topic: &str, count: usize) -> String {
    let defaults: Vec<String> = DEFAULT_OPENING_PROMPTS
        .iter()
        .take(count)
        .enumerate()
        .map(|(i, q)| format!("{}. {q}", i + 1))
        .collect();
    let defaults = defaults.join("\n");
    format!(
        r#"あなたは複数 AI の会議のルーターです。
次の議題に対して、最初の一巡で各 AI に配る問い（互いの意見を見せずに答えるための別々の観点）を確認してください。

<議題>
{topic}
</議題>

既定の問い（賛否を問う議題向け）：
{defaults}

判断基準：
- 議題が「〜すべきか」「やるかやめるか」など賛否・可否を問う形なら、既定の問いをそのまま使う（rewrite: false）
- 議題が賛否の形でない場合（「新機能の名前を考える」「構成案を出す」など）は、議題に合わせて互いに切り口が被らない問いをちょうど {count} 個作る（rewrite: true）

次の JSON のみを返してください（余計な文章は書かない）：
{{"rewrite": false, "prompts": []}}
または {{"rewrite": true, "prompts": ["問い1", "問い2", ...（ちょうど {count} 個）]}}"#
    )
}

/// The opening round: nobody sees what the others say.
pub fn opening_turn(m: &Meeting, participant: &Participant, question: &str) -> String {
    let (name, topic) = (&participant.name, &m.topic);
    format!(
        r#"あなたは会議の参加者「{name}」です。
今は「最初の一巡」です。ほかの参加 AI の意見はまだ見ていません。あなたの第一声を出してください。

<議題>
{topic}
</議題>

あなたへの最初の問い（この第一声だけに使う観点）：{question}

{SPEAKING_RULES}
- この場ではファイルの読み取りやコマンド実行はできません
- 公開 Web で調べる必要がある事実確認があれば、「ちょっと調べてみます」と発言しつつ research に検索したいことを書けます（社内の事情など人間にしか分からないことは人間に質問する）

次の JSON オブジェクトのみを返してください（Markdown の説明や前置きは不要）：
{{"speech": "発言（または null）", "monologue": "独り言（または null）", "research": "検索したいこと（不要なら null）"}}
※ speech と monologue の少なくとも一方は必ず空でない文字列にしてください。"#
    )
}

/// What a turn of the discussion is given beside the meeting.
#[derive(Default)]
pub struct TurnOptions<'a> {
    pub router_prompt: Option<&'a str>,
    pub pending_research: Option<&'a PendingResearch>,
    /// The last round.
    pub is_closing: bool,
    pub can_research: bool,
}

/// A turn of the discussion, or of the last round.
pub fn discussion_turn(m: &Meeting, participant: &Participant, now: i64, opts: &TurnOptions<'_>) -> String {
    let members: Vec<String> = m
        .participants
        .iter()
        .map(|p| {
            let you = if p.id == participant.id { "（あなた）" } else { "" };
            let state = if p.status == Presence::Departed {
                "［退席］"
            } else if p.researching.is_some() {
                "［検索中］"
            } else {
                ""
            };
            format!("{}{you}{state}", p.name)
        })
        .collect();
    let stage = if opts.is_closing {
        "現在の段階：ラスト1周（まとめの発言）。制限時間または発言上限に達しました。あなたの立場から最後にまとめを 1 回発言してください。".to_owned()
    } else {
        let (label, guidance) = phase_info(m.phase(now));
        let left = format_remaining(m.remaining_ms(now));
        let turns = m.max_turns.saturating_sub(m.ai_turn_count).max(0);
        format!("現在のフェーズ：{label}（目指すこと：{guidance}）／ 残り時間：{left} ／ 残り発言枠：{turns}")
    };
    let mut out = format!(
        "あなたは会議の参加者「{name}」です。
参加者：{members}

<議題>
{topic}
</議題>

{stage}

<これまでの会話ログ（発言と独り言）>
{log}
</これまでの会話ログ>

{SPEAKING_RULES}",
        name = participant.name,
        members = members.join("、"),
        topic = m.topic,
        log = format_log(m),
    );

    if let Some(r) = opts.pending_research {
        let result = match &r.failure {
            Some(failure) => {
                format!("結果：検索できませんでした（{failure}）。情報があるかどうかは、まだ分かっていません。")
            }
            None if r.found => format!("分かったこと：{}", r.summary),
            None => "結果：該当する確かな情報は見つかりませんでした。".into(),
        };
        let sources = match r.sources.as_slice() {
            [] => "なし".into(),
            sources => sources.join(" , "),
        };
        let told = match r.failure {
            Some(_) => {
                "指示：検索できなかったことを 1〜2 文で伝えてください。情報が無いと分かったかのようには話さないでください。"
            }
            None => {
                "指示：上記の検索結果を踏まえ、分かったこと（見つからなかった場合はその旨）を 1〜2 文で共有してください。出典 URL がある場合は JSON の sources 配列に最大 3 つまで入れてください。"
            }
        };
        out += &format!(
            "

<あなたが先ほど行った Web 検索の結果>
検索内容：{}
{result}
出典 URL：{sources}
</あなたが先ほど行った Web 検索の結果>
{told}",
            r.query
        );
    }
    if let Some(hint) = opts.router_prompt.filter(|p| !p.is_empty()) {
        out += &format!("\n\n今回のヒント（ほかの参加者には見えていない）：{hint}");
    }
    if opts.can_research && !opts.is_closing {
        let left = MAX_RESEARCH_PER_MEETING.saturating_sub(m.research_count).max(0);
        out += &format!(
            "\n- 公開 Web で調べられる客観的な事実を確認したい場合のみ、「ちょっと調べてみます」と発言して research に検索クエリを書いてください（残り検索枠：{left} 回）。社内事情など人間にしか分からないことは人間に質問してください"
        );
    } else {
        out += "\n- 現在は新しく Web 検索はできません。research は必ず null にしてください";
    }
    let shape = if opts.pending_research.is_some() {
        r#"{"speech": "発言（または null）", "monologue": "独り言（または null）", "research": null, "sources": ["https://..."]}"#
    } else {
        r#"{"speech": "発言（または null）", "monologue": "独り言（または null）", "research": "検索したいこと（不要なら null）"}"#
    };
    out += &format!(
        "

次の JSON オブジェクトのみを返してください（余計な文章は書かない）：
{shape}
※ speech と monologue の少なくとも一方は必ず空でない文字列にしてください。"
    );
    out
}

/// Asks the router who speaks next, with a question for that one if need be.
pub fn router(m: &Meeting, eligible: &[Participant], now: i64) -> String {
    let (label, guidance) = phase_info(m.phase(now));
    let candidates: Vec<String> = eligible
        .iter()
        .map(|p| {
            format!(
                r#"- id: "{}", 名前: "{}", これまでの発言数: {}"#,
                p.id, p.name, p.turn_count
            )
        })
        .collect();
    format!(
        r#"あなたは複数 AI の会議のルーター（司会進行役）です。議論には加わらず、次に発言する AI を 1 体選びます。

<議題>
{topic}
</議題>

現在のフェーズ：{label}（{guidance}）／ 残り時間：{left} ／ 発言数：{turns}/{max}

今回選べる候補 AI（この中から必ず 1 つ選ぶ）：
{candidates}

<これまでの会話ログ>
{log}
</これまでの会話ログ>

選び方：
- 文脈・発言回数の偏り・残り時間を見て、議論を最も前進させる AI の id を選ぶ
- 必要なら、次の AI にだけこっそり渡す一言の問い（prompt）を添える（例：「まだ誰も疑っていない前提を突いて」「反対側の視点から反論して」）
- 直近で賛成・同意が続いているときは、必ず違和感や別視点・反論を促す一言の問い（prompt）を添える

次の JSON オブジェクトのみを返してください（余計な文章は書かない）：
{{"next": "候補の id", "prompt": "一言の問い（不要なら null）"}}"#,
        topic = m.topic,
        left = format_remaining(m.remaining_ms(now)),
        turns = m.ai_turn_count,
        max = m.max_turns,
        candidates = candidates.join("\n"),
        log = format_log(m),
    )
}

/// The search an AI asked for.
pub fn research(topic: &str, name: &str, query: &str) -> String {
    let topic = js_head(topic, 500);
    format!(
        r#"あなたは会議の参加者「{name}」として、公開 Web を調べています。
会議の議題：{topic}
調べたいこと：{query}

公開 Web を検索し、分かった事実を簡潔にまとめてください。ファイルやコマンドは使わないでください。
見つからなかった場合は found を false にしてください。
次の JSON オブジェクトのみを返してください：
{{"found": true, "summary": "分かったことの要約（2〜3文以内）", "sources": ["https://...", "https://...（最大3件）"]}}"#
    )
}

pub fn minutes(m: &Meeting) -> String {
    let participants: Vec<String> = m
        .participants
        .iter()
        .map(|p| {
            let effort = match p.config.effort.as_str() {
                "" => "default",
                effort => effort,
            };
            let left = if p.is_active() { "" } else { "・途中退席" };
            format!("{}（{} / {effort}{left}）", p.name, p.config.model_label)
        })
        .collect();
    format!(
        "あなたは会議の議事録担当です。次の会議のログを読み、分かりやすい日本語の Markdown で議事録を作成してください。

<議題>
{topic}
</議題>

参加 AI：{participants}

<会議ログ>
{log}
</会議ログ>

必ず次の 4 つの見出し構成で出力してください（Markdown 本文のみを返し、前置きやコードブロックでの囲みは不要）：

## 合意点
## 対立点・懸念点
## 未解決の論点
## ネクストアクション",
        topic = m.topic,
        participants = participants.join("、"),
        log = format_log(m),
    )
}
