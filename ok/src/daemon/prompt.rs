// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What Claude Code is asked, and what is read out of its answer or its failure.

use gasho_plugin::daemon::sessions::Message;
use gasho_plugin::text::from_json;
use gasho_plugin::{ExecError, PluginError, js};
use serde_json::{Map, Value, json};

use crate::history::{Example, one_line};

/// The messages given to the model, the newest ones.
const MAX_TURNS: usize = 8;
/// Each message is cut to this, except the last reply, which is what the person answers.
const TURN_CHARS: usize = 1500;
const LAST_REPLY_CHARS: usize = 8000;
/// How much of each example's reply and of what was sent after it goes in, and of a suggestion not chosen.
const EXAMPLE_CHARS: usize = 300;
const NOT_CHOSEN_CHARS: usize = 120;
/// How much of a reply the history keeps (the end), to find it again in the conversation, and of what was sent after it.
const KEPT_REPLY_CHARS: usize = 600;
const KEPT_SENT_CHARS: usize = 2000;

/// The first `n` characters (UTF-16) of a text, with "…" when there are more. Half of an emoji at the cut is U+FFFD, as
/// it was in what Claude Code got of JavaScript's `slice`: the replies kept are compared by it.
fn cut(text: &str, n: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    match units.get(..n) {
        Some(head) if units.len() > n => format!("{}…", String::from_utf16_lossy(head)),
        _ => text.into(),
    }
}

/// The last `n` characters, as [`cut`].
fn cut_head(text: &str, n: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    match units.len().checked_sub(n) {
        Some(from @ 1..) => format!("…{}", String::from_utf16_lossy(&units[from..])),
        _ => text.into(),
    }
}

/// How many prompts are asked for, and the length a longer one is cut to.
#[derive(Clone, Copy)]
pub struct Limits {
    pub count: usize,
    pub chars: usize,
}

impl Limits {
    /// Those of the settings count and maxChars, their defaults when they are not numbers.
    pub fn of(settings: &Map<String, Value>) -> Self {
        // The Gasho server checks the range, not the step: 2.5 can come, and is 3.
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "from 1 to 1000")]
        let whole = |key: &str, default: usize, max: f64| match settings.get(key).and_then(Value::as_f64) {
            Some(n) => (n + 0.5).floor().clamp(1.0, max) as usize,
            None => default,
        };
        Self {
            count: whole("count", 3, 9.0),
            chars: whole("maxChars", 200, 1000.0),
        }
    }
}

pub fn is_reply(m: &Message) -> bool {
    m.role == "assistant"
}

/// The end of a reply, as the history keeps it.
pub fn reply_of(text: &str) -> String {
    cut_head(text, KEPT_REPLY_CHARS)
}

/// What the person sent after the reply whose end is `reply` ([`reply_of`]): the message after the newest such reply
/// before the last one, which is the reply predicted for. None when the conversation's end does not have it, and when
/// the last reply ends the same: the time of a reply can change while the person has not answered it, and an earlier
/// reply of the same text is not the one.
pub fn sent_after(said: &[Message], reply: &str) -> Option<String> {
    let is_it = |m: &Message| is_reply(m) && reply_of(&m.text) == reply;
    if said.last().is_some_and(is_it) {
        return None;
    }
    // Messages of one role in a row are one, so the one after a reply is the person's.
    let after = said.windows(2).rev().find(|two| is_it(&two[0]))?;
    Some(cut(&after[1].text, KEPT_SENT_CHARS))
}

/// An example as the prompt shows it. `here`: of the folder of the session predicted for.
fn example_block((e, here): &(&Example, bool)) -> String {
    let folder = if *here { "this" } else { "other" };
    let reply = cut_head(&e.kept.reply, EXAMPLE_CHARS);
    let sent = cut(&e.sent, EXAMPLE_CHARS);
    let numbered = (1_u32..).zip(&e.kept.prompts);
    let not_chosen: Vec<String> = numbered
        .filter(|(n, _)| Some(f64::from(*n)) != e.picked)
        .map(|(_, p)| cut(p, NOT_CHOSEN_CHARS))
        .collect();
    let not_chosen = match not_chosen.as_slice() {
        [] => String::new(),
        all => format!("<not_chosen>{}</not_chosen>\n", json!(all)),
    };
    format!(
        "<example folder=\"{folder}\">\n<agent>\n{reply}\n</agent>\n<human>\n{sent}\n</human>\n{not_chosen}</example>\n"
    )
}

/// What Claude Code is asked, for a conversation that ends with a reply. Without examples, it is what OK asked before it
/// kept a history.
pub fn prompt_of(said: &[Message], limits: Limits, examples: &[(&Example, bool)]) -> String {
    let Limits { count, chars } = limits;
    let recent = &said[said.len().saturating_sub(MAX_TURNS)..];
    let log: String = recent
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let who = if is_reply(m) { "agent" } else { "human" };
            // The end of a long reply is where it asks or sums up.
            let text = if i + 1 == recent.len() {
                cut_head(&m.text, LAST_REPLY_CHARS)
            } else {
                cut(&m.text, TURN_CHARS)
            };
            format!("<{who}>\n{text}\n</{who}>\n")
        })
        .collect();
    let s = if count == 1 { "" } else { "s" };
    let shape = vec![r#""...""#; count].join(", ");
    let (about_examples, examples) = if examples.is_empty() {
        ("", String::new())
    } else {
        let blocks: String = examples.iter().map(example_block).collect();
        (ABOUT_EXAMPLES, format!("<examples>\n{blocks}</examples>\n\n"))
    };
    format!(
        "Below is the end of a conversation between a human and a coding agent. The agent has just replied.\n\
         Predict the {count} message{s} the human is most likely to type next, the likeliest first.\n\
         Write each as the human would type it: at most {chars} characters, in the language the human uses, and something the agent can act on.\n\
         When the agent asked a question or offered choices, answer it (\"はい、進めて\", \"2 で\"). Do not repeat what was already done.\n\
         {about_examples}\
         Answer with a JSON array of strings only, such as [{shape}], with nothing else.\n\
         \n\
         {examples}<conversation>\n{log}</conversation>"
    )
}

const ABOUT_EXAMPLES: &str = "Before the conversation, <examples> has earlier replies to this human and what the human typed next, the newest first; folder=\"this\" is the folder of this conversation.\n\
    Write the way the human writes, and prefer what they often ask for. <not_chosen> has suggestions the human was shown and did not choose: do not suggest the like.\n";

/// The prompts in what Claude Code answered (`--output-format json`: its `result`, which should be a JSON array).
pub fn prompts_of(stdout: &str, limits: Limits) -> Vec<String> {
    let answer: Value = from_json(stdout).unwrap_or_default();
    let result = answer["result"].as_str().unwrap_or_default();
    // The array, even inside a ```json fence or after a sentence.
    let array = result.find('[').zip(result.rfind(']'));
    let list = array.and_then(|(start, end)| from_json(result.get(start..=end)?).ok());
    let Some(Value::Array(list)) = list else {
        return Vec::new();
    };
    let mut prompts: Vec<String> = Vec::new();
    for p in list.iter().filter_map(Value::as_str) {
        let text = cut(&one_line(p), limits.chars);
        if !text.is_empty() && !prompts.contains(&text) {
            prompts.push(text);
        }
        if prompts.len() == limits.count {
            break;
        }
    }
    prompts
}

/// Claude Code's arguments: no tools, hooks, MCP servers, skills or saved session, so it only answers.
pub fn args_of<'a>(prompt: &'a str, model: &'a str) -> [&'a str; 13] {
    [
        "-p",
        prompt,
        "--model",
        model,
        "--output-format",
        "json",
        "--tools",
        "",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-session-persistence",
        "--settings",
        r#"{"disableAllHooks":true}"#,
    ]
}

/// The body of an error of the API in what Claude Code says, `API Error: 529 {"type":"error","error":{"message":
/// "Overloaded",…}}`: from the "{" after the number to the last "}". In some versions there are words before or after it:
/// `Failed to authenticate. API Error: 401 {…}`, `API Error: 401 {…} · Please run /login`.
fn api_error_body(result: &str) -> Option<&str> {
    let end = result.rfind('}')?;
    let mut said = result.match_indices("API Error: ");
    said.find_map(|(at, mark)| {
        let number = &result[at + mark.len()..];
        let body = number.trim_start_matches(|c: char| c.is_ascii_digit());
        if body.len() == number.len() || !body.starts_with(" {") {
            return None;
        }
        result.get(result.len() - body.len() + 1..=end)
    })
}

/// Why a Claude Code that failed says it did: the `result` of its JSON on stdout, empty when there is none. A stdout that
/// is not JSON is given as it is.
fn reason_of(stdout: &str) -> String {
    let Ok(answer) = from_json::<Value>(stdout) else {
        return stdout.into();
    };
    let result = answer["result"].as_str().unwrap_or_default();
    let body = api_error_body(result);
    let message = body.and_then(|body| {
        let error: Value = from_json(body).ok()?;
        let message = js::trim(error["error"]["message"].as_str()?).to_owned();
        (!message.is_empty()).then(|| result.replacen(body, &message, 1))
    });
    message.unwrap_or_else(|| result.into())
}

/// Why Claude Code gave no answer, for the person.
pub fn failure(e: &ExecError) -> PluginError {
    if e.killed {
        return PluginError::user("次の指示を、時間内に予測できませんでした。");
    }
    if e.not_found || e.exit_code == Some(127) {
        return PluginError::user("Claude Code が見つかりません（gasho-daemon の GASHO_CLAUDE_BIN）。");
    }
    // Not logged in or at a usage limit, Claude Code exits with 1 and has nothing on stderr.
    let why = match e.stderr.as_str() {
        "" => reason_of(&e.stdout),
        stderr => stderr.into(),
    };
    let line = js::trim(&why).split('\n').next().unwrap_or_default();
    let units: Vec<u16> = line.encode_utf16().take(200).collect();
    PluginError::user(match String::from_utf16_lossy(&units).as_str() {
        "" => "次の指示を予測できませんでした。".into(),
        why => format!("次の指示を予測できませんでした（{why}）。"),
    })
}
