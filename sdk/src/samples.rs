// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Checks a daemon part in Rust against samples: what the same part in TypeScript answered, recorded by test/samples.ts
//! (docs/development.md, "daemon の部分を Rust に移す"). Each sample is a row of calls with all they were given; the part is called the same
//! way on the fake host, the commands it runs are answered as the sample says, and what it gives is compared: its answer
//! or error, the commands it ran, and what it changed in its data-dir.
//!
//! ```no_run
//! use gasho_plugin::daemon::DaemonPlugin;
//! use gasho_plugin::samples::Samples;
//! # struct Git;
//! # impl DaemonPlugin for Git { type View = gasho_plugin::view::NoViews; }
//!
//! // In a #[test]: fails with every difference.
//! Samples::read(concat!(env!("CARGO_MANIFEST_DIR"), "/test/samples")).check::<Git>();
//! ```
//!
//! - Each sample runs on a thread of its own, so what the part keeps in a `part_static!` starts empty, but not what a
//!   plain `static` holds. A `thread_local!` passes here and is still wrong: in a component, each call has its own
//! - JSON is compared by value: the order of the keys says nothing, 1 is 1.0, and a key that is not there is not null
//! - The order of a call's commands says nothing, as some run at the same time. One command run twice gets the answers in
//!   the order recorded
//! - A command is the same with the same options: `timeoutMs`, `maxBuffer` and `maxAgeSeconds` of a sample are
//!   `timeout_ms`, `max_output` and `max_age_seconds` here. ctx.exec is process.run, and ctx.github is github
//! - The error of a failed command has the message gasho-daemon gives a component: that of github is the one the
//!   TypeScript got, that of process.run another (and with no output when it took too long)

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};

use crate::daemon::sessions::{Message, MessagesCall};
use crate::daemon::{Call, DaemonPlugin, github, process};
use crate::error::{ExecError, PluginError};
use crate::testing::{FakeHost, GithubCall, RunCall, current};
use crate::text::from_json;
use crate::view::{GithubRepo, Session, SessionRepo};

/// The data-dir in a sample's texts.
const DATA_DIR: &str = "<data-dir>";
/// What github.write says in a method that reads (gasho-daemon's).
const READ_ONLY: &str =
    "GitHub を変える操作（ctx.github.write）は、gasho-plugin.json の kind が write のメソッドの中でだけできます。";
/// The differences told of one sample.
const TOLD: usize = 20;

/// The samples of a folder, checked together.
pub struct Samples {
    dir: PathBuf,
    samples: Vec<Sample>,
    allow: Option<Allow>,
}

/// Answers a command that the samples have not ([`Samples::allow`]).
pub type Allow = fn(&RunCall) -> Option<Result<process::Output, ExecError>>;

/// One sample, a file of test/samples/.
pub struct Sample {
    file: String,
    sample: Recorded,
}

impl Samples {
    /// Every .json of `dir`. Panics when there is none, or when one is no sample.
    pub fn read(dir: impl AsRef<Path>) -> Self {
        let dir = dir.as_ref();
        let entries = fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        let mut files: Vec<PathBuf> = entries
            .map(|e| e.unwrap_or_else(|e| panic!("{}: {e}", dir.display())).path())
            .filter(|f| f.extension().is_some_and(|x| x == "json"))
            .collect();
        files.sort();
        assert!(!files.is_empty(), "{} holds no sample", dir.display());
        Self {
            dir: dir.to_owned(),
            samples: files.into_iter().map(Sample::read).collect(),
            allow: None,
        }
    }

    /// Answers with `allow` the commands no sample has, which are then no difference: git in place of a file that the
    /// TypeScript read outside its data-dir, say. It is asked only for those not in the sample.
    pub fn allow(mut self, allow: Allow) -> Self {
        self.allow = Some(allow);
        self
    }

    /// How the part `P` differs from the samples, a line each.
    pub fn differences<P: DaemonPlugin>(&self) -> Vec<String> {
        self.samples.iter().flat_map(|s| s.run::<P>(self.allow)).collect()
    }

    /// Panics with every difference, when there is one.
    pub fn check<P: DaemonPlugin>(&self) {
        let told = self.differences::<P>();
        assert!(
            told.is_empty(),
            "the Rust is not as the samples of {}:\n{}\n",
            self.dir.display(),
            told.join("\n")
        );
    }
}

impl Sample {
    /// Panics when `file` is no sample.
    pub fn read(file: impl AsRef<Path>) -> Self {
        let file = file.as_ref();
        let text = fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        Self {
            file: file.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            sample: serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", file.display())),
        }
    }

    /// How the part `P` differs from the sample, a line each.
    pub fn differences<P: DaemonPlugin>(&self) -> Vec<String> {
        self.run::<P>(None)
    }

    fn run<P: DaemonPlugin>(&self, allow: Option<Allow>) -> Vec<String> {
        let ran = std::thread::scope(|s| s.spawn(|| self.sample.replay::<P>(allow)).join());
        let mut told = ran.unwrap_or_else(|e| vec![format!("the check panicked: {}", panic_text(&*e))]);
        let more = told.len().saturating_sub(TOLD);
        if more > 0 {
            told.truncate(TOLD);
            told.push(format!("and {more} more"));
        }
        told.into_iter().map(|t| format!("{}, {t}", self.file)).collect()
    }
}

// ---- the file (Sample of test/samples.ts) ----

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Recorded {
    plugin: String,
    #[serde(rename = "scene")]
    _scene: String,
    #[serde(rename = "about")]
    _about: Option<String>,
    given: Given,
    calls: Vec<RecordedCall>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Given {
    now: u64,
    machine: Machine,
    session: Option<RecordedSession>,
    settings: Value,
    folders: Vec<String>,
    files: BTreeMap<String, Text>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Machine {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordedSession {
    id: String,
    cwd: String,
    name: Option<String>,
    managed: bool,
    github: Option<Repo>,
    branch: Option<String>,
    repos: Vec<InnerRepo>,
}

/// Its url is https://github.com/<owner>/<name>, which a component makes itself.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Repo {
    owner: String,
    name: String,
    #[serde(rename = "url")]
    _url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InnerRepo {
    path: String,
    github: Option<Repo>,
    branch: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordedCall {
    #[serde(default)]
    start: bool,
    #[serde(default)]
    method: String,
    kind: Option<String>,
    #[serde(default)]
    params: Value,
    now: Option<u64>,
    /// Some(None): null, a call about no session.
    #[serde(default, deserialize_with = "there")]
    session: Option<Option<RecordedSession>>,
    settings: Option<Value>,
    folders: Option<Vec<String>>,
    /// What sessions.messages gives of the call's session.
    messages: Option<Vec<RecordedMessage>>,
    commands: Vec<RecordedCommand>,
    result: Option<Outcome>,
    files: BTreeMap<String, Option<Text>>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordedMessage {
    id: Option<String>,
    role: String,
    text: String,
}

fn there<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RecordedCommand {
    command: String,
    args: Vec<String>,
    via: String,
    cwd: Option<Value>,
    env: Option<Value>,
    max_age_seconds: Option<Value>,
    repo: Option<Value>,
    timeout_ms: Option<Value>,
    max_buffer: Option<Value>,
    answer: Answer,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Answer {
    exit_code: Option<i32>,
    #[serde(default)]
    not_found: bool,
    #[serde(default)]
    timed_out: bool,
    #[serde(default)]
    too_large: bool,
    #[serde(default)]
    stdout: Text,
    #[serde(default)]
    stderr: Text,
    #[serde(default)]
    took_ms: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Answer(Value),
    /// For the person.
    Error(String),
    /// Any other error: always true.
    Failed(#[expect(dead_code)] bool),
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum Text {
    Plain(String),
    Lines { lines: Vec<String> },
    Json { json: Value },
}

impl Default for Text {
    fn default() -> Self {
        Self::Plain(String::new())
    }
}

impl Text {
    fn text(&self) -> String {
        match self {
            Self::Plain(t) => t.clone(),
            Self::Lines { lines } => lines.join("\n"),
            Self::Json { json } => json.to_string(),
        }
    }
}

// ---- the calls ----

/// A command, with its options by their names in the sample.
#[derive(Clone, PartialEq)]
struct Command {
    command: String,
    args: Vec<String>,
    options: Map<String, Value>,
}

impl Command {
    fn new<const N: usize>(command: &str, args: &[String], options: [(&str, Option<Value>); N]) -> Self {
        let options = options.into_iter().filter_map(|(k, v)| Some((k.to_owned(), v?)));
        Self {
            command: command.to_owned(),
            args: args.to_vec(),
            options: options.collect(),
        }
    }

    fn recorded(c: &RecordedCommand) -> Self {
        let options = [
            ("via", Some(c.via.clone().into())),
            ("cwd", c.cwd.clone()),
            ("env", c.env.clone()),
            ("maxAgeSeconds", c.max_age_seconds.clone()),
            ("repo", c.repo.clone()),
            ("timeoutMs", c.timeout_ms.clone()),
            ("maxBuffer", c.max_buffer.clone()),
        ];
        Self::new(&c.command, &c.args, options)
    }

    fn run(c: &RunCall) -> Self {
        let o = &c.options;
        // ctx.exec gives every command NO_COLOR=1 by itself, so the sample does not name it.
        let env = o
            .env
            .iter()
            .filter(|(k, v)| (k.as_str(), v.as_str()) != ("NO_COLOR", "1"));
        let env: Map<String, Value> = env.map(|(k, v)| (k.clone(), v.clone().into())).collect();
        let options = [
            ("via", Some("exec".into())),
            ("cwd", o.cwd.clone().map(Into::into)),
            ("env", (!env.is_empty()).then_some(Value::Object(env))),
            ("timeoutMs", o.timeout_ms.map(Into::into)),
            ("maxBuffer", o.max_output.map(Into::into)),
            // ctx.exec has none.
            ("stdin", o.stdin.as_ref().map(|s| String::from_utf8_lossy(s).into())),
        ];
        Self::new(&c.command, &c.args, options)
    }

    fn github(c: &GithubCall) -> Self {
        let via = if c.write { "github.write" } else { "github.read" };
        let options = [
            ("via", Some(via.into())),
            ("maxAgeSeconds", c.max_age_seconds.map(Into::into)),
            ("repo", c.repo.clone().map(Into::into)),
            ("timeoutMs", c.timeout_ms.map(Into::into)),
            ("maxBuffer", c.max_output.map(Into::into)),
        ];
        Self::new("gh", &c.args, options)
    }

    /// `self` with `from` replaced by `to` in its texts.
    fn swap(&self, from: &str, to: &str) -> Self {
        Self {
            command: self.command.clone(),
            args: self.args.iter().map(|a| a.replace(from, to)).collect(),
            options: self
                .options
                .iter()
                .map(|(k, v)| (k.clone(), swap(v, from, to)))
                .collect(),
        }
    }

    fn same_line(&self, other: &Self) -> bool {
        self.command == other.command && self.args == other.args
    }

    fn name(&self) -> String {
        excerpt(
            &std::iter::once(&self.command)
                .chain(&self.args)
                .cloned()
                .collect::<Vec<_>>()
                .join(" "),
            0,
        )
    }
}

/// The commands of the call that runs now: those of the sample, and those the part ran.
#[derive(Default)]
struct Commands {
    data_dir: String,
    /// The call is of a method that reads: github.write fails.
    reads: bool,
    /// The session of the call, and its conversation.
    said: Option<(String, Vec<RecordedMessage>)>,
    recorded: Vec<(Command, Answer, bool)>,
    ran: Vec<Command>,
}

impl Commands {
    /// Keeps `command`, and gives the sample's answer to it: the next one not given yet, or else the last again.
    fn answer(&mut self, command: &Command) -> Option<Answer> {
        let command = command.swap(&self.data_dir, DATA_DIR);
        let same = |c: &&mut (Command, Answer, bool)| c.0.same_line(&command);
        let found = match self.recorded.iter_mut().filter(same).find(|c| !c.2) {
            Some(c) => Some(c),
            None => self.recorded.iter_mut().filter(same).last(),
        };
        let answer = found.map(|c| {
            c.2 = true;
            c.1.clone()
        });
        self.ran.push(command);
        answer
    }

    fn text(&self, t: &Text) -> String {
        t.text().replace(DATA_DIR, &self.data_dir)
    }

    /// The outputs of a command, or the error it failed with, whose message `message` gives.
    fn end(&self, a: &Answer, message: String) -> Result<(String, String), ExecError> {
        let (stdout, stderr) = (self.text(&a.stdout), self.text(&a.stderr));
        if a.exit_code.is_none() && !a.not_found && !a.timed_out && !a.too_large {
            return Ok((stdout, stderr));
        }
        Err(ExecError {
            message,
            exit_code: a.exit_code,
            not_found: a.not_found,
            killed: a.timed_out || a.too_large,
            stdout,
            stderr,
            for_person: false,
        })
    }
}

fn unknown(command: &Command) -> ExecError {
    ExecError {
        message: format!("the sample has no such command: {}", command.name()),
        ..ExecError::exited(1, "", "")
    }
}

fn took(a: &Answer) {
    if let (1.., Some(host)) = (a.took_ms, current()) {
        host.advance(Duration::from_millis(a.took_ms));
    }
}

/// process.run, as gasho-daemon's wasm_plugins/imports.rs ends it.
fn run(state: &RefCell<Commands>, call: &RunCall, allow: Option<Allow>) -> Result<process::Output, ExecError> {
    let command = Command::run(call);
    let answer = state.borrow_mut().answer(&command);
    let Some(mut a) = answer else {
        if let Some(out) = allow.and_then(|f| f(call)) {
            state.borrow_mut().ran.pop();
            return out;
        }
        return Err(unknown(&command));
    };
    took(&a);
    let name = &call.command;
    let message = if a.not_found {
        format!("{name} を動かせませんでした：No such file or directory (os error 2)")
    } else if a.timed_out {
        (a.stdout, a.stderr) = Default::default();
        let ms = call.options.timeout_ms.unwrap_or(30_000);
        format!("{name} が {ms} ms のうちに終わりませんでした。")
    } else if a.too_large {
        let max = call.options.max_output.unwrap_or(8 * 1024 * 1024);
        format!("{name} の出力が {max} バイトを超えました。")
    } else {
        format!("{name} が失敗しました（exit status: {}）。", a.exit_code.unwrap_or(0))
    };
    let (stdout, stderr) = state.borrow().end(&a, message)?;
    Ok(process::Output { stdout, stderr })
}

/// github.read and github.write, as gasho-daemon's github.rs ends them.
fn gh(state: &RefCell<Commands>, call: &GithubCall) -> Result<github::Output, ExecError> {
    if call.write && state.borrow().reads {
        return Err(ExecError {
            message: READ_ONLY.into(),
            exit_code: None,
            for_person: true,
            ..ExecError::exited(1, "", "")
        });
    }
    let command = Command::github(call);
    let answer = state.borrow_mut().answer(&command);
    let Some(a) = answer else {
        return Err(unknown(&command));
    };
    took(&a);
    let why = if a.too_large {
        "output too large".to_owned()
    } else if a.timed_out {
        "stopped (took too long or was aborted)".to_owned()
    } else {
        format!("exit code {}", a.exit_code.unwrap_or(0))
    };
    let message = if a.not_found {
        "gh: spawn gh ENOENT".to_owned()
    } else {
        let stderr = state.borrow().text(&a.stderr);
        format!("Command failed: gh {} ({why})\n{stderr}", call.args.join(" "))
    };
    let (stdout, stderr) = state.borrow().end(&a, message)?;
    Ok(github::Output { stdout, stderr })
}

/// sessions.messages, of the call's session alone.
fn messages(state: &RefCell<Commands>, call: &MessagesCall) -> Result<Vec<Message>, PluginError> {
    let state = state.borrow();
    let Some((_, said)) = state.said.as_ref().filter(|(id, _)| *id == call.id) else {
        let id = &call.id;
        return Err(PluginError::internal(format!(
            "the sample has no conversation of the session {id}"
        )));
    };
    let inward = |s: &str| s.replace(DATA_DIR, &state.data_dir);
    Ok(said
        .iter()
        .map(|m| Message {
            id: m.id.clone(),
            role: m.role.clone(),
            text: inward(&m.text),
            at: None,
        })
        .collect())
}

impl RecordedSession {
    fn session(&self, machine: &str, inward: &impl Fn(&str) -> String) -> Session {
        let github = |r: &Option<Repo>| {
            r.as_ref().map(|r| GithubRepo {
                owner: r.owner.clone(),
                name: r.name.clone(),
            })
        };
        let cwd = inward(&self.cwd);
        let repos = self.repos.iter().map(|r| SessionRepo {
            path: r.path.clone(),
            dir: format!("{cwd}/{}", r.path),
            github: github(&r.github),
            branch: r.branch.clone(),
        });
        Session {
            id: self.id.clone(),
            machine: machine.to_owned(),
            agent: "claude".into(),
            name: self.name.clone(),
            managed: self.managed,
            profile: None,
            status: "idle".into(),
            github: github(&self.github),
            branch: self.branch.clone(),
            repos: repos.collect(),
            cwd,
            ..Default::default()
        }
    }
}

impl Recorded {
    /// Calls `P` as the sample says, on this thread: how it differs, a line each.
    fn replay<P: DaemonPlugin>(&self, allow: Option<Allow>) -> Vec<String> {
        let host = FakeHost::new();
        let dir = host.data_dir();
        let inward = |s: &str| s.replace(DATA_DIR, &dir);
        host.plugin(&self.plugin, "0.0.0")
            .machine(&self.given.machine.id, &self.given.machine.name)
            .now(self.given.now);
        write_files(&dir, &self.given.files, &inward);

        let state = Rc::new(RefCell::new(Commands {
            data_dir: dir.clone(),
            ..Default::default()
        }));
        let (runs, ghs) = (state.clone(), state.clone());
        host.on_run(move |c| run(&runs, c, allow));
        host.on_github(move |c| gh(&ghs, c));
        let said = state.clone();
        host.on_messages(move |c| messages(&said, c));

        let mut told = Vec::new();
        for (i, c) in self.calls.iter().enumerate() {
            let name = if c.start { "start" } else { &c.method };
            let mut tell = |t: String| told.push(format!("call {} ({name}): {t}", i + 1));
            if let Some(now) = c.now {
                host.now(now);
            }
            host.settings(swap(
                c.settings.as_ref().unwrap_or(&self.given.settings),
                DATA_DIR,
                &dir,
            ));
            let folders = c.folders.as_ref().unwrap_or(&self.given.folders);
            let folders: Vec<String> = folders.iter().map(|f| inward(f)).collect();
            host.folders(&folders.iter().map(String::as_str).collect::<Vec<_>>());
            let session = c.session.as_ref().unwrap_or(&self.given.session).as_ref();
            {
                let mut s = state.borrow_mut();
                s.said = session.and_then(|s| Some((s.id.clone(), c.messages.clone()?)));
                s.reads = c.kind.as_deref() != Some("write");
                s.recorded = c
                    .commands
                    .iter()
                    .map(|c| (Command::recorded(c), c.answer.clone(), false))
                    .collect();
                s.ran.clear();
            }
            let call = Call {
                kind: c.kind.clone().unwrap_or_else(|| "read".into()),
                session: session.map(|s| s.session(&self.given.machine.id, &inward)),
                ..Default::default()
            };
            let before = held_files(&dir);
            let gave = catch_unwind(AssertUnwindSafe(|| {
                let gave = if c.start {
                    P::init().map(|()| None)
                } else {
                    let params = swap(&c.params, DATA_DIR, &dir).to_string();
                    // With the tasks the part started: the call may wait for one.
                    host.run_until(P::call(c.method.clone(), params, call)).map(Some)
                };
                host.run_tasks();
                gave
            }));
            let gave = match gave {
                Ok(gave) => gave,
                Err(e) => {
                    // What it keeps may be anything now.
                    tell(format!("the Rust panicked: {}", panic_text(&*e)));
                    break;
                }
            };
            let s = state.borrow();
            compare_commands(
                s.recorded.iter().map(|c| c.0.clone()).collect(),
                s.ran.clone(),
                &mut tell,
            );
            compare_outcome(c.result.as_ref(), gave, &dir, &mut tell);
            compare_files(&c.files, &before, &held_files(&dir), &mut tell);
        }
        // The answers go with the host, and the data-dir is of this sample alone.
        let _ = fs::remove_dir_all(&dir);
        told
    }
}

// ---- the files ----

/// What is in the data-dir at a path.
#[derive(PartialEq)]
enum Held {
    Folder,
    Json(Value),
    Text(String),
}

impl Held {
    /// A file: JSON by its value when it holds an object or an array. Half of a surrogate pair that JavaScript wrote is
    /// U+FFFD, which a part in Rust writes in its place.
    fn of(text: String) -> Self {
        match from_json(&text) {
            Ok(v @ (Value::Object(_) | Value::Array(_))) => Self::Json(v),
            _ => Self::Text(text),
        }
    }

    fn value(&self) -> Value {
        match self {
            Self::Folder => "folder".into(),
            Self::Json(v) => v.clone(),
            Self::Text(t) => t.clone().into(),
        }
    }
}

fn write_files(dir: &str, files: &BTreeMap<String, Text>, inward: &impl Fn(&str) -> String) {
    let write = || -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        for (name, text) in files {
            let file = Path::new(dir).join(name);
            if name.ends_with('/') {
                fs::create_dir_all(&file)?;
                continue;
            }
            fs::create_dir_all(file.parent().unwrap_or(&file))?;
            fs::write(&file, inward(&text.text()))?;
        }
        Ok(())
    };
    write().unwrap_or_else(|e| panic!("cannot write the files of the sample into {dir}: {e}"));
}

/// The folders (paths that end in "/") and files of the data-dir, by path.
fn held_files(dir: &str) -> BTreeMap<String, Held> {
    fn walk(dir: &str, at: &str, held: &mut BTreeMap<String, Held>) {
        let entries = fs::read_dir(Path::new(dir).join(at)).into_iter().flatten().flatten();
        for e in entries {
            let name = format!("{at}{}", e.file_name().to_string_lossy());
            if e.path().is_dir() {
                let folder = format!("{name}/");
                walk(dir, &folder, held);
                held.insert(folder, Held::Folder);
            } else {
                let bytes = fs::read(e.path()).unwrap_or_default();
                let text = String::from_utf8_lossy(&bytes).replace(dir, DATA_DIR);
                held.insert(name, Held::of(text));
            }
        }
    }
    let mut held = BTreeMap::new();
    walk(dir, "", &mut held);
    held
}

fn compare_files(
    sample: &BTreeMap<String, Option<Text>>,
    before: &BTreeMap<String, Held>,
    after: &BTreeMap<String, Held>,
    tell: &mut impl FnMut(String),
) {
    for (name, text) in sample {
        match (text, after.get(name)) {
            (None, None) => {}
            (None, Some(_)) => tell(format!("file {name}: the Rust did not remove it")),
            (Some(_), None) => tell(format!("file {name}: the Rust did not write it")),
            (Some(text), Some(rust)) => {
                let sample = if name.ends_with('/') {
                    Held::Folder
                } else {
                    Held::of(text.text())
                };
                compare(&format!("file {name}: "), "", &sample.value(), &rust.value(), tell);
            }
        }
    }
    for (name, rust) in after {
        if !sample.contains_key(name) && before.get(name) != Some(rust) {
            tell(format!("file {name}: the Rust wrote it, the TypeScript did not"));
        }
    }
    for name in before.keys() {
        if !sample.contains_key(name) && !after.contains_key(name) {
            tell(format!("file {name}: the Rust removed it, the TypeScript did not"));
        }
    }
}

// ---- what is compared ----

fn compare_outcome(
    sample: Option<&Outcome>,
    rust: Result<Option<String>, PluginError>,
    dir: &str,
    tell: &mut impl FnMut(String),
) {
    let rust = match rust {
        // A start: it gives nothing.
        Ok(None) => return,
        Ok(Some(text)) => match serde_json::from_str::<Value>(&text) {
            Ok(v) => Ok(swap(&v, dir, DATA_DIR)),
            Err(e) => {
                return tell(format!(
                    "the Rust answered what is not JSON ({e}): {}",
                    excerpt(&text, 0)
                ));
            }
        },
        Err(PluginError::User(m)) => Err((true, m.replace(dir, DATA_DIR))),
        Err(PluginError::Internal(m)) => Err((false, m)),
    };
    let has = match (sample, &rust) {
        (Some(Outcome::Answer(sample)), Ok(rust)) => return compare("", "answer", sample, rust, tell),
        (Some(Outcome::Error(sample)), Err((true, rust))) => {
            return compare(
                "error for the person",
                "",
                &sample.as_str().into(),
                &rust.as_str().into(),
                tell,
            );
        }
        (Some(Outcome::Failed(_)), Err((false, _))) => return,
        (Some(Outcome::Answer(v)), _) => format!("the answer {}", show(v)),
        (Some(Outcome::Error(m)), _) => format!("the error for the person {}", show(&m.as_str().into())),
        (Some(Outcome::Failed(_)), _) => "an error for the log".to_owned(),
        (None, _) => "nothing".to_owned(),
    };
    let gave = match &rust {
        Ok(v) => format!("the answer {}", show(v)),
        Err((true, m)) => format!("the error for the person {}", show(&m.as_str().into())),
        Err((false, m)) => format!("an error for the log {}", show(&m.as_str().into())),
    };
    tell(format!("the sample has {has}, the Rust {gave}"));
}

/// Pairs the commands alike, whatever their order: first the same ones, then those that differ in an option, then those
/// that differ in an argument. What is left was run by one of the two only.
fn compare_commands(mut sample: Vec<Command>, mut rust: Vec<Command>, tell: &mut impl FnMut(String)) {
    let alike: [fn(&Command, &Command) -> bool; 3] = [
        |a, b| {
            let (x, y) = (&Value::Object(a.options.clone()), &Value::Object(b.options.clone()));
            a.same_line(b) && equal(x, y)
        },
        Command::same_line,
        |a, b| a.command == b.command && a.args.len() == b.args.len() && a.args.first() == b.args.first(),
    ];
    for alike in alike {
        let mut left = Vec::new();
        for s in sample {
            let Some(i) = rust.iter().position(|r| alike(&s, r)) else {
                left.push(s);
                continue;
            };
            let r = rust.remove(i);
            let name = format!("{}: ", s.name());
            compare(&name, "args", &s.args.clone().into(), &r.args.clone().into(), tell);
            compare(&name, "", &Value::Object(s.options), &Value::Object(r.options), tell);
        }
        sample = left;
    }
    for s in sample {
        tell(format!("the Rust did not run {}", s.name()));
    }
    for r in rust {
        tell(format!(
            "the Rust ran {}, which the sample has not (or not as often)",
            r.name()
        ));
    }
}

fn equal(a: &Value, b: &Value) -> bool {
    let mut same = true;
    compare("", "", a, b, &mut |_| same = false);
    same
}

/// Tells each place where two values differ, as `<what><path>: …`.
fn compare(what: &str, path: &str, sample: &Value, rust: &Value, tell: &mut impl FnMut(String)) {
    // A dyn, so that the calls of itself are of one type.
    fn walk(what: &str, path: &str, sample: &Value, rust: &Value, tell: &mut dyn FnMut(String)) {
        let place = format!("{what}{path}");
        let place = place.trim_end_matches([':', ' ']);
        match (sample, rust) {
            (Value::Object(s), Value::Object(r)) => {
                let at = |k: &str| {
                    if path.is_empty() {
                        k.to_owned()
                    } else {
                        format!("{path}.{k}")
                    }
                };
                for (k, s) in s {
                    match r.get(k) {
                        Some(r) => walk(what, &at(k), s, r, tell),
                        None => tell(format!(
                            "{what}{}: the sample has {}, the Rust has none",
                            at(k),
                            show(s)
                        )),
                    }
                }
                for (k, r) in r.iter().filter(|(k, _)| !s.contains_key(*k)) {
                    tell(format!("{what}{}: not in the sample, the Rust has {}", at(k), show(r)));
                }
            }
            (Value::Array(s), Value::Array(r)) if s.len() == r.len() => {
                for (i, (s, r)) in s.iter().zip(r).enumerate() {
                    walk(what, &format!("{path}[{i}]"), s, r, tell);
                }
            }
            (Value::Array(s), Value::Array(r)) => {
                tell(format!(
                    "{place}: the sample has {} items, the Rust {}",
                    s.len(),
                    r.len()
                ));
            }
            // JavaScript has one kind of number.
            (Value::Number(s), Value::Number(r)) if s == r || s.as_f64() == r.as_f64() => {}
            (Value::String(s), Value::String(r)) if s != r => {
                let same = s.chars().zip(r.chars()).take_while(|(a, b)| a == b).count();
                let (s, r) = (show_from(s, same), show_from(r, same));
                tell(format!("{place}: the sample has {s}, the Rust {r}"));
            }
            _ if sample == rust => {}
            _ => tell(format!(
                "{place}: the sample has {}, the Rust {}",
                show(sample),
                show(rust)
            )),
        }
    }
    walk(what, path, sample, rust, tell);
}

/// A value as JSON, cut short.
fn show(v: &Value) -> String {
    excerpt(&v.to_string(), 0)
}

fn show_from(text: &str, differs: usize) -> String {
    Value::from(excerpt(text, differs)).to_string()
}

/// Up to 120 characters of a text, from a little before the character `near` when that is further on.
fn excerpt(text: &str, near: usize) -> String {
    const MAX: usize = 120;
    let len = text.chars().count();
    let from = if len <= MAX || near < MAX { 0 } else { near - 20 };
    let mut cut: String = text.chars().skip(from).take(MAX).collect();
    if from > 0 {
        cut.insert(0, '…');
    }
    if from + MAX < len {
        cut.push('…');
    }
    cut
}

/// A value with `from` replaced by `to` in every text of it, keys too.
fn swap(v: &Value, from: &str, to: &str) -> Value {
    match v {
        Value::String(s) => s.replace(from, to).into(),
        Value::Array(a) => a.iter().map(|v| swap(v, from, to)).collect(),
        Value::Object(o) => o
            .iter()
            .map(|(k, v)| (k.replace(from, to), swap(v, from, to)))
            .collect(),
        _ => v.clone(),
    }
}

fn panic_text(e: &(dyn std::any::Any + Send)) -> &str {
    let text = e.downcast_ref::<String>().map(String::as_str);
    text.or_else(|| e.downcast_ref::<&str>().copied())
        .unwrap_or("(no message)")
}
