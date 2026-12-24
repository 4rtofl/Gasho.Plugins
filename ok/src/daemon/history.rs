// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What the person sent after the replies OK predicted for, kept in the data-dir on the working server, so that the next
//! predictions take them as examples (predict.rs). It is not sent anywhere else.
//!
//! Nothing here waits (`.await`) between reading the file and writing it, so that two calls do not write over each
//! other's changes.

use std::io::{self, ErrorKind};
use std::path::PathBuf;

use gasho_plugin::daemon::host;
use gasho_plugin::files::{read_json, write_whole};
use gasho_plugin::js;
use serde::{Serialize, Serializer};
use serde_json::Value;

/// The examples kept: the newest ones.
pub const MAX: usize = 1000;
/// The sessions whose suggestions are kept until the person answers: those of the newest replies.
const PENDING_MAX: usize = 100;

/// The suggestions for the latest reply of a session, kept until the conversation has what the person sent after it.
#[derive(Clone, Serialize)]
pub struct Pending {
    /// The folder of the session (its cwd).
    pub cwd: String,
    /// When the reply ended (the time of the session's last activity).
    #[serde(serialize_with = "number")]
    pub at: f64,
    /// The end of the reply (prompt.rs, reply_of).
    pub reply: String,
    /// The suggestions shown for it, the likeliest first.
    pub prompts: Vec<String>,
}

/// A reply OK predicted for, and what the person sent after it.
#[derive(Clone, Serialize)]
pub struct Example {
    #[serde(flatten)]
    pub kept: Pending,
    /// What the person sent next: a suggestion, pressed or typed, or anything else they typed.
    pub sent: String,
    /// The number (from 1) of the suggestion sent, none when what was sent is none of them.
    #[serde(serialize_with = "number_or_null")]
    pub picked: Option<f64>,
}

/// What history.json holds.
#[derive(Default, Serialize)]
pub struct History {
    /// The oldest first.
    pub examples: Vec<Example>,
    /// By session id.
    #[serde(serialize_with = "as_object")]
    pending: Vec<(String, Pending)>,
}

/// A number as JavaScript writes it: a whole one without ".0".
#[expect(clippy::cast_possible_truncation, reason = "a whole number below 2^53")]
fn number<S: Serializer>(n: &f64, s: S) -> Result<S::Ok, S::Error> {
    if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
        s.serialize_i64(*n as i64)
    } else {
        s.serialize_f64(*n)
    }
}

#[expect(clippy::ref_option, reason = "serde's serialize_with")]
fn number_or_null<S: Serializer>(n: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
    match n {
        Some(n) => number(n, s),
        None => s.serialize_none(),
    }
}

fn as_object<S: Serializer>(pending: &[(String, Pending)], s: S) -> Result<S::Ok, S::Error> {
    s.collect_map(pending.iter().map(|(id, p)| (id, p)))
}

fn pending_of(v: &Value) -> Option<Pending> {
    let text = |key: &str| v[key].as_str().map(String::from);
    let prompts = v["prompts"].as_array()?.iter();
    Some(Pending {
        cwd: text("cwd")?,
        at: v["at"].as_f64()?,
        reply: text("reply")?,
        prompts: prompts.map(|p| p.as_str().map(String::from)).collect::<Option<_>>()?,
    })
}

fn example_of(v: &Value) -> Option<Example> {
    Some(Example {
        kept: pending_of(v)?,
        sent: v["sent"].as_str()?.into(),
        picked: match v.get("picked")? {
            Value::Null => None,
            n => Some(n.as_f64().filter(|n| n.fract() == 0.0)?),
        },
    })
}

fn file() -> PathBuf {
    PathBuf::from(host::data_dir()).join("history.json")
}

/// The history: empty when there is none, without what is not of its shape. One that is not JSON is set aside
/// (`files::read_json`), so that the next writing does not lose it; one that cannot be read is an error, and stays.
pub fn read() -> io::Result<History> {
    let v = read_json(file())?.unwrap_or_default();
    let examples = v["examples"].as_array().into_iter().flatten();
    let pending = v["pending"].as_object().into_iter().flatten();
    Ok(History {
        examples: examples.filter_map(example_of).collect(),
        pending: pending
            .filter_map(|(id, p)| Some((id.clone(), pending_of(p)?)))
            .collect(),
    })
}

impl History {
    /// Writes it, with the newest MAX examples and PENDING_MAX sessions.
    fn write(&mut self) -> io::Result<()> {
        let old = self.examples.len().saturating_sub(MAX);
        self.examples.drain(..old);
        self.pending.sort_by(|(_, a), (_, b)| b.at.total_cmp(&a.at));
        self.pending.truncate(PENDING_MAX);
        write_whole(file(), serde_json::to_vec(self)?)
    }

    /// Up to `n` examples, the newest first: those of `cwd`, then, for as many as are missing, those of other folders;
    /// each with whether it is of `cwd`.
    pub fn examples_for(&self, cwd: &str, n: usize) -> Vec<(&Example, bool)> {
        let of = |here: bool| {
            let newest = self.examples.iter().rev();
            newest
                .filter(move |e| (e.kept.cwd == cwd) == here)
                .map(move |e| (e, here))
        };
        of(true).chain(of(false)).take(n).collect()
    }
}

/// The number (from 1) of the suggestion the person sent, as a button sends it; none when they sent something else.
fn picked_of(prompts: &[String], sent: &str) -> Option<f64> {
    let sent = one_line(sent);
    (1_u32..).zip(prompts).find(|(_, p)| **p == sent).map(|(n, _)| n.into())
}

/// `text.replace(/\s+/g, " ").trim()`.
pub fn one_line(text: &str) -> String {
    let words = text.split(js::is_space).filter(|w| !w.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

/// When the session's suggestions kept are for a reply before `at`, records what the person sent after it, if
/// `sent_after` finds it in the conversation by the end of the reply, and forgets them. Gives the history.
pub fn record_sent(session: &str, at: f64, sent_after: impl Fn(&str) -> Option<String>) -> io::Result<History> {
    let mut h = read()?;
    if let Some(i) = h.pending.iter().position(|(id, p)| id == session && p.at < at) {
        let (_, kept) = h.pending.remove(i);
        if let Some(sent) = sent_after(&kept.reply) {
            let picked = picked_of(&kept.prompts, &sent);
            h.examples.push(Example { kept, sent, picked });
        }
        h.write()?;
    }
    Ok(h)
}

/// Keeps the suggestions given for the session's latest reply, unless those of a later reply are kept.
pub fn keep_pending(session: &str, p: Pending) -> io::Result<()> {
    let mut h = read()?;
    if h.pending.iter().any(|(id, had)| id == session && had.at > p.at) {
        return Ok(());
    }
    h.pending.retain(|(id, _)| id != session);
    h.pending.push((session.into(), p));
    h.write()
}

/// Removes the whole history: the examples and the suggestions waiting for an answer.
pub fn clear() -> io::Result<()> {
    match std::fs::remove_file(file()) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
