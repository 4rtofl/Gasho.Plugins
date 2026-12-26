// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Runs the board plugins. Their engines (js.rs) belong to one task: in a component, each call of an export has
//! thread-locals of its own, and Boa keeps its garbage collector there. So [`serve`], in the part's `run`, holds the
//! engines, and the other tasks hand it a turn to do ([`ask`]). What a plugin waits for (gh, a command, a timer) is
//! waited for in a task of its own, which hands the answer back.
//!
//! An engine is made when a plugin is first needed and kept, with what the plugin holds in its files' variables; the ones
//! used least are dropped, and made again when needed. One that was stopped is dropped too, and what it did is not done
//! again for a while: a board asks for the same cards every few seconds.

mod js;
mod memory;
pub mod source;
pub mod text;

use std::cell::RefCell;
use std::collections::BTreeMap;
#[cfg(target_family = "wasm")]
use std::collections::VecDeque;
use std::future::poll_fn;
use std::rc::Rc;
use std::task::{Poll, Waker};
use std::time::Duration;

use gasho_plugin::ExecError;
use gasho_plugin::daemon::process::RunOptions;
use gasho_plugin::daemon::{github, process};
use gasho_plugin::time::{now, sleep, with_timeout};
use serde::Deserialize;
use serde_json::{Value, json};

use js::{Broken, Engine, Loading, Request};
pub use js::{Exports, FETCH_MAX_BYTES, Failed, Fetched, Keep, Problem};

use crate::daemon::code::PluginCode;

/// The engines kept.
const KEEP: usize = 16;
/// What was stopped is not done again for this long (ms).
const REST_MS: u64 = 60_000;
/// How long the top of a plugin's files may wait.
const LOAD: Duration = Duration::from_secs(10);
/// How long a `fetch` may take.
const FETCH: Duration = Duration::from_secs(60);

// ---- one task for the engines ----

#[cfg(target_family = "wasm")]
type Turn = Box<dyn FnOnce(&mut Engines)>;

#[cfg(target_family = "wasm")]
#[derive(Default)]
struct Turns {
    waiting: VecDeque<Turn>,
    waker: Option<Waker>,
}

#[cfg(target_family = "wasm")]
gasho_plugin::part_static! {
    static TURNS: RefCell<Turns> = RefCell::default();
}

/// What another task gives later.
struct Reply<T>(Rc<RefCell<(Option<T>, Option<Waker>)>>);

impl<T> Clone for Reply<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Reply<T> {
    fn new() -> Self {
        Self(Rc::new(RefCell::new((None, None))))
    }

    /// Whether the one who asked still waits.
    fn is_waited_for(&self) -> bool {
        Rc::strong_count(&self.0) > 1
    }

    fn give(&self, value: T) {
        let waker = {
            let mut held = self.0.borrow_mut();
            held.0 = Some(value);
            held.1.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    async fn get(&self) -> T {
        poll_fn(|cx| {
            let mut held = self.0.borrow_mut();
            match held.0.take() {
                Some(value) => Poll::Ready(value),
                None => {
                    held.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
    }
}

/// Does the turns the other tasks hand over, for as long as the part runs.
#[cfg(target_family = "wasm")]
pub async fn serve() {
    let mut engines = Engines::default();
    loop {
        let turn = poll_fn(|cx| {
            TURNS.with(|turns| {
                let mut turns = turns.borrow_mut();
                match turns.waiting.pop_front() {
                    Some(turn) => Poll::Ready(turn),
                    None => {
                        turns.waker = Some(cx.waker().clone());
                        Poll::Pending
                    }
                }
            })
        })
        .await;
        turn(&mut engines);
        // The host stops the part when its code runs for 5 seconds without going back to the host: each turn has its own.
        // An import that answers at once (a sleep of 0) does not go back.
        yield_now().await;
    }
}

/// Goes back to the host once, and on from there.
#[cfg(target_family = "wasm")]
async fn yield_now() {
    let mut went = false;
    poll_fn(|cx| {
        if std::mem::replace(&mut went, true) {
            return Poll::Ready(());
        }
        cx.waker().wake_by_ref();
        Poll::Pending
    })
    .await;
}

/// Does `turn` with the engines, in their task.
#[cfg(target_family = "wasm")]
async fn ask<T: 'static>(turn: impl FnOnce(&mut Engines) -> T + 'static) -> T {
    let reply = Reply::new();
    let gives = reply.clone();
    let waker = TURNS.with(|turns| {
        let mut turns = turns.borrow_mut();
        turns
            .waiting
            .push_back(Box::new(move |engines| gives.give(turn(engines))));
        turns.waker.take()
    });
    if let Some(waker) = waker {
        waker.wake();
    }
    reply.get().await
}

/// A test runs on one thread, and nothing serves there: the turn is done at once.
#[cfg(not(target_family = "wasm"))]
async fn ask<T: 'static>(turn: impl FnOnce(&mut Engines) -> T + 'static) -> T {
    thread_local! {
        // Never dropped: the thread may drop Boa's garbage collector first.
        static ENGINES: std::mem::ManuallyDrop<RefCell<Engines>> = std::mem::ManuallyDrop::default();
    }
    ENGINES.with(|engines| turn(&mut engines.borrow_mut()))
}

// ---- the engines ----

type Loaded = Result<Exports, Problem>;

/// A plugin with its files' code.
type Key = (String, String);

struct Held {
    engine: Engine,
    /// Another one of the same plugin does not get the answers of this one.
    id: u64,
    used: u64,
    loaded: Option<Loaded>,
    loading: Vec<Reply<Loaded>>,
    calls: BTreeMap<u32, Reply<Fetched>>,
    /// One of its calls took too long.
    late: bool,
}

#[derive(Default)]
struct Engines {
    held: BTreeMap<Key, Held>,
    next: u64,
    /// What was stopped, until when it rests, and why.
    resting: BTreeMap<(Key, &'static str), (u64, String)>,
}

fn key(plugin: &PluginCode) -> Key {
    (plugin.name.clone(), plugin.hash.clone())
}

impl Engines {
    fn next(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// The number of a call, as JavaScript takes it.
    fn call(&mut self) -> u32 {
        u32::try_from(self.next() % u64::from(u32::MAX)).unwrap_or(0)
    }

    fn rests(&mut self, key: &Key, what: &'static str) -> Option<String> {
        let at = (key.clone(), what);
        let (until, why) = self.resting.get(&at)?;
        if *until > now() {
            return Some(why.clone());
        }
        self.resting.remove(&at);
        None
    }

    /// Drops the engine `key`, stopped while it did `what`: all that waits for it hears why.
    fn stopped(&mut self, key: &Key, what: &'static str, why: &Broken) {
        self.resting.retain(|_, (until, _)| *until > now());
        self.resting
            .insert((key.clone(), what), (now() + REST_MS, why.0.clone()));
        let Some(held) = self.held.remove(key) else { return };
        for reply in held.loading {
            reply.give(Err(Problem::new(format!("読み込めません：{}", why.0))));
        }
        for reply in held.calls.into_values() {
            reply.give(Err(failed(why.0.clone())));
        }
    }

    /// Hands out what the engine `key` gave in its last turn, and does what it asks for.
    fn after(&mut self, key: &Key) {
        let Some(held) = self.held.get_mut(key) else { return };
        for (call, gave) in held.engine.ended() {
            if let Some(reply) = held.calls.remove(&call) {
                reply.give(gave);
            }
        }
        if held.late && held.calls.is_empty() {
            self.held.remove(key);
            return;
        }
        for request in held.engine.asked() {
            answer(key.clone(), held.id, request);
        }
        if held.loaded.is_none() {
            match held.engine.loading() {
                Ok(Loading::Waits) => {}
                Ok(Loading::Done(loaded)) => {
                    held.loaded = Some(loaded.clone());
                    for reply in std::mem::take(&mut held.loading) {
                        reply.give(loaded.clone());
                    }
                }
                Err(why) => self.stopped(key, "load", &why),
            }
        }
    }

    /// A `fetch` of the engine `key` took too long: nothing waits for it any more. The engine goes, with the timers and
    /// the loops it may have left, once its other calls ended.
    fn late(&mut self, key: &Key) {
        if let Some(held) = self.held.get_mut(key) {
            held.late = true;
            held.calls.retain(|_, reply| reply.is_waited_for());
            self.after(key);
        }
    }

    /// Drops the engines used least, but for those that work.
    fn trim(&mut self) {
        while self.held.len() > KEEP {
            let idle = self
                .held
                .iter()
                .filter(|(_, h)| h.calls.is_empty() && h.loading.is_empty());
            let Some(oldest) = idle.min_by_key(|(_, h)| h.used).map(|(k, _)| k.clone()) else {
                return;
            };
            self.held.remove(&oldest);
        }
    }

    /// Loads the plugin, unless it is.
    fn load(&mut self, plugin: &PluginCode, reply: Reply<Loaded>) {
        let key = key(plugin);
        if let Some(why) = self.rests(&key, "load") {
            return reply.give(Err(Problem::new(format!("読み込めません：{why}"))));
        }
        let used = self.next();
        if let Some(held) = self.held.get_mut(&key) {
            held.used = used;
            match &held.loaded {
                Some(loaded) => reply.give(loaded.clone()),
                None => held.loading.push(reply),
            }
            return;
        }
        match Engine::load(plugin) {
            Ok(engine) => {
                let held = Held {
                    engine,
                    id: used,
                    used,
                    loaded: None,
                    loading: vec![reply],
                    calls: BTreeMap::new(),
                    late: false,
                };
                self.held.insert(key.clone(), held);
                self.after(&key);
                self.trim();
            }
            Err(problem) => reply.give(Err(problem)),
        }
    }

    /// One turn of a loaded plugin; when it is stopped, why.
    fn turn<T>(
        &mut self,
        key: &Key,
        what: &'static str,
        run: impl FnOnce(&mut Held) -> Result<T, Broken>,
    ) -> Result<T, String> {
        if let Some(why) = self.rests(key, what) {
            return Err(why);
        }
        let Some(held) = self.held.get_mut(key) else {
            return Err("読み込み直しています。".into());
        };
        let gave = run(held);
        match &gave {
            Ok(_) => self.after(key),
            Err(why) => self.stopped(key, what, why),
        }
        gave.map_err(|why| why.0)
    }
}

// ---- what the plugins wait for ----

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Asked {
    command: String,
    args: Vec<String>,
    cwd: Option<String>,
    env: Option<BTreeMap<String, String>>,
    timeout_ms: Option<f64>,
    max_buffer: Option<f64>,
    max_age_seconds: Option<f64>,
    repo: Option<String>,
}

/// A number of JavaScript as an option of the host.
fn whole(n: Option<f64>) -> Option<u32> {
    // Saturates: a number below 0 is 0.
    n.filter(|n| !n.is_nan()).map(|n| n as u32)
}

/// The error of gh or a command as ctx.github and ctx.exec of plugin API 1 threw it.
fn thrown(e: &ExecError) -> Value {
    let code = match (e.not_found, e.exit_code) {
        (true, _) => json!("ENOENT"),
        (false, code) => json!(code),
    };
    json!({ "forPerson": e.for_person, "message": e.message, "code": code, "killed": e.killed, "stdout": e.stdout, "stderr": e.stderr })
}

async fn host(request: &Request) -> Result<Option<Value>, Value> {
    if request.kind == "sleep" {
        let ms = request.given.parse().unwrap_or(1.0);
        sleep(Duration::from_secs_f64(ms / 1000.0)).await;
        return Ok(None);
    }
    let odd = |e: String| json!({ "told": true, "message": e });
    let asked: Asked = serde_json::from_str(&request.given).map_err(|e| odd(format!("指定が正しくありません：{e}")))?;
    let (timeout_ms, max_output) = (whole(asked.timeout_ms), whole(asked.max_buffer));
    if request.kind == "read" {
        let options = github::ReadOptions {
            max_age_seconds: whole(asked.max_age_seconds),
            repo: asked.repo,
            timeout_ms,
            max_output,
        };
        return match github::read(asked.args, options).await {
            Ok(o) => Ok(Some(json!({ "stdout": o.stdout, "stderr": o.stderr }))),
            Err(e) => Err(thrown(&e)),
        };
    }
    let options = RunOptions {
        cwd: asked.cwd.clone(),
        env: asked.env.unwrap_or_default().into_iter().collect(),
        timeout_ms,
        max_output,
        ..RunOptions::default()
    };
    match process::run(&asked.command, asked.args.clone(), options).await {
        Ok(o) => Ok(Some(json!({ "stdout": o.stdout, "stderr": o.stderr }))),
        // The host runs commands in a few folders only, and with a few variables; its message says which it is.
        Err(e) if e.for_person && !e.not_found && asked.cwd.is_some() => Err(odd(format!(
            "{}（exec の cwd は {}。指定できるのは、Gasho でセッションを起動できるフォルダーとその中、セッションの作業フォルダー、カンバンのフォルダーです）",
            e.message,
            asked.cwd.unwrap_or_default()
        ))),
        Err(e) => Err(thrown(&e.of_command(&asked.command, &asked.args))),
    }
}

/// Waits for what a plugin asked for, beside everything else, and hands it the answer.
fn answer(key: Key, id: u64, request: Request) {
    gasho_plugin::spawn(async move {
        let answer = host(&request).await;
        ask(move |engines| {
            if engines.held.get(&key).is_none_or(|h| h.id != id) {
                return;
            }
            // A turn after an answer is `fetch`'s, or the loading's.
            let what = match engines.held.get(&key) {
                Some(h) if h.loaded.is_none() => "load",
                _ => "fetch",
            };
            let settled = engines.turn(&key, what, |held| match &answer {
                Ok(json) => held
                    .engine
                    .settle(request.id, Ok(json.as_ref().map(Value::to_string).as_deref())),
                Err(json) => held.engine.settle(request.id, Err(&json.to_string())),
            });
            // Whoever waits for it heard why.
            drop(settled);
        })
        .await;
    });
}

// ---- what the kanban calls ----

/// Runs the plugin's files: what it exports, or why it cannot be used. One that ran before is not run again.
pub async fn load(plugin: &Rc<PluginCode>) -> Loaded {
    let reply = Reply::new();
    let (code, gives) = (plugin.clone(), reply.clone());
    ask(move |engines| engines.load(&code, gives)).await;
    match with_timeout(LOAD, reply.get()).await {
        Ok(loaded) => loaded,
        Err(_) => {
            let key = key(plugin);
            let why = format!("{} 秒たっても終わりませんでした。", LOAD.as_secs());
            let problem = Problem::new(format!("読み込めません：{why}"));
            ask(move |engines| engines.stopped(&key, "load", &Broken(why))).await;
            Err(problem)
        }
    }
}

/// A `fetch` that failed by itself.
pub fn failed(message: impl Into<String>) -> Box<Failed> {
    Box::new(Failed {
        message: message.into(),
        ..Failed::default()
    })
}

/// What the plugin's `fetch` gives for `repo` (JSON), as JSON up to [`FETCH_MAX_BYTES`]. `kept` is what its store has;
/// `keep` puts another in it. `fresh`: without what gasho-daemon kept of gh.
pub async fn fetch(plugin: &Rc<PluginCode>, repo: String, fresh: bool, kept: Option<String>, keep: Keep) -> Fetched {
    load(plugin).await.map_err(|p| failed(p.error))?;
    let reply = Reply::new();
    let key = key(plugin);
    let (at, gives) = (key.clone(), reply.clone());
    ask(move |engines| {
        let call = engines.call();
        let waits = gives.clone();
        let ran = engines.turn(&at, "fetch", |held| {
            held.calls.insert(call, waits);
            held.engine.fetch(call, &repo, fresh, kept.as_deref(), keep)
        });
        if let Err(why) = ran {
            gives.give(Err(failed(why)));
        }
    })
    .await;
    match with_timeout(FETCH, reply.get()).await {
        Ok(gave) => gave,
        Err(_) => {
            // Nothing waits for it any more (Reply::is_waited_for).
            drop(reply);
            ask(move |engines| engines.late(&key)).await;
            Err(failed(format!("{} 秒たっても終わりませんでした。", FETCH.as_secs())))
        }
    }
}

/// Where a plugin puts the cards of one repository.
pub struct Placed {
    /// A list of { id, column, … } or { id, error }; or why there is none.
    pub cards: Result<Value, String>,
    /// { headings, error }; none without `headings`.
    pub headings: Option<Value>,
}

/// Runs `state` for each of `cards` (JSON), and `headings` for `repo` (JSON), with what `fetch` gave (JSON).
pub async fn place(plugin: &Rc<PluginCode>, repo: String, fetched: Option<String>, cards: String) -> Placed {
    let read = |json: &str| gasho_plugin::text::from_json::<Value>(json).map_err(|e| e.to_string());
    if let Err(problem) = load(plugin).await {
        return Placed {
            cards: Err(problem.error),
            headings: None,
        };
    }
    let key = key(plugin);
    let at = key.clone();
    let gave = ask(move |engines| {
        let id = engines.call();
        engines.turn(&at, "state", |held| {
            held.engine.open(id, &repo, fetched.as_deref())?;
            Ok((held.id, id, held.engine.cards(id, &cards)?))
        })
    });
    let (engine, id, placed) = match gave.await {
        Ok(gave) => gave,
        // Its engine went with it.
        Err(why) => {
            return Placed {
                cards: Err(format!("state が失敗しました：{why}")),
                headings: None,
            };
        }
    };
    // In a turn of its own: each may take a few seconds. The engine may have gone meanwhile, with what it was given.
    let shown = ask(move |engines| match engines.held.get(&key) {
        Some(held) if held.id == engine => engines.turn(&key, "headings", |held| held.engine.headings(id)),
        _ => Ok(None),
    });
    let headings = match shown.await {
        Ok(shown) => shown.and_then(|json| read(&json).ok()),
        Err(why) => Some(json!({ "headings": [], "error": format!("headings が失敗しました：{why}") })),
    };
    Placed {
        cards: read(&placed),
        headings,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::Path;

    use gasho_plugin::daemon::process::Output;
    use gasho_plugin::testing::FakeHost;

    use super::*;

    /// A board plugin whose index.ts is `code`.
    fn plugin(host: &FakeHost, code: &str) -> Rc<PluginCode> {
        let dir = format!("{}/plugins", host.data_dir());
        std::fs::create_dir_all(format!("{dir}/a")).unwrap();
        let code = format!("{code}\nexport const state = () => ({{ column: \"mine\" }});");
        std::fs::write(format!("{dir}/a/index.ts"), code).unwrap();
        Rc::new(crate::daemon::code::read(Path::new(&dir), "a").unwrap_or_else(|p| panic!("{}", p.error)))
    }

    fn fetched(host: &FakeHost, plugin: &Rc<PluginCode>) -> Fetched {
        let keep: Keep = Rc::new(|_| Ok(()));
        host.run_until(fetch(plugin, "{}".into(), false, None, keep))
    }

    fn engines(host: &FakeHost) -> usize {
        host.run_until(ask(|engines| engines.held.len()))
    }

    #[test]
    fn what_a_plugin_reads_with_json_parse_does_not_stay() {
        let host = FakeHost::new();
        let n = Rc::new(Cell::new(0));
        let ran = n.clone();
        // 300 KB, another text each time, as `ps` gives.
        host.on_run(move |_| {
            ran.set(ran.get() + 1);
            let lines = (0..3000).map(|line| format!("{} {line} {}\\n", ran.get(), "x".repeat(88)));
            Ok(Output {
                stdout: format!("[\"{}\"]", lines.collect::<String>()),
                stderr: String::new(),
            })
        });
        let plugin = plugin(
            &host,
            r#"export const fetch = async (_: any, { exec }: any) => JSON.parse((await exec("ps", [])).stdout)[0].length;"#,
        );
        let run = |times: usize| {
            for _ in 0..times {
                let length: usize = fetched(&host, &plugin).unwrap().unwrap().parse().unwrap();
                assert!(length > 280_000, "{length}");
            }
            memory::used()
        };
        let before = run(20);
        let after = run(180);
        assert!(after < before + 16 * 1024 * 1024, "{before} bytes, and then {after}");
        assert_eq!(n.get(), 200);
    }

    #[test]
    fn json_parse_reads_as_node_does() {
        let host = FakeHost::new();
        let code = r#"
            const told = (text: any, ...more: any[]) => {
                try { return JSON.stringify(JSON.parse(text, ...more)); } catch (e: any) { return `${e instanceof SyntaxError} ${e.message}`; }
            };
            export const fetch = async () => {
                const proto = JSON.parse('{"__proto__": {"x": 1}}');
                return [
                    told('{"b": 1, "2": 0, "a": [1.5, -0, 1e3, null, true, "\u3042\ud83d\ude00"], "1": {}, "b": 3}'),
                    Object.is(JSON.parse("-0"), -0), JSON.parse("12345678901234567890"),
                    [Object.keys(proto), proto.x, Object.getPrototypeOf(proto) === Object.prototype],
                    told('["a\ud83db"]'), told('{"a": 1, "b": [2]}', (k: string, v: any) => (typeof v === "number" ? v + 1 : v)),
                    told(5), told(null), told("{odd}"), told("[1,"), told(undefined), told(" [ 1 ] "), told("[1] 2"),
                    [JSON.parse.name, JSON.parse.length, JSON.parse("[]") instanceof Array],
                ];
            };"#;
        let plugin = plugin(&host, code);
        let gave: Value = serde_json::from_str(&fetched(&host, &plugin).unwrap().unwrap()).unwrap();
        assert_eq!(
            gave,
            json!([
                "{\"1\":{},\"2\":0,\"b\":3,\"a\":[1.5,0,1000,null,true,\"あ😀\"]}",
                true,
                12_345_678_901_234_567_000_u64,
                [["__proto__"], null, true],
                // Node.js keeps the half of the emoji.
                "[\"a\u{fffd}b\"]",
                "{\"a\":2,\"b\":[3]}",
                "5",
                "null",
                "true key must be a string at line 1 column 2",
                "true Unexpected end of JSON input",
                "true Unexpected token 'u', \"undefined\" is not valid JSON",
                "[1]",
                "true trailing characters at line 1 column 5",
                ["parse", 2, true]
            ])
        );
    }

    #[test]
    fn the_engine_of_a_fetch_that_does_not_end_is_dropped() {
        let host = FakeHost::new();
        let plugin = plugin(&host, "export const fetch = () => new Promise(() => {});");
        let error = fetched(&host, &plugin).unwrap_err();
        assert!(error.message.contains("終わりませんでした"), "{}", error.message);
        assert_eq!(engines(&host), 0);
    }

    #[test]
    fn a_fetch_goes_on_putting_values_in_its_store_after_it_gave_one() {
        let host = FakeHost::new();
        let plugin = plugin(
            &host,
            r#"export const fetch = async (_: any, { store }: any) => {
                setTimeout(async () => { await store.set({ n: 1 }); await store.set({ n: store.get().n + 1 }); }, 1000);
                return "at once";
            };"#,
        );
        let kept: Rc<RefCell<Vec<Option<String>>>> = Rc::default();
        let keeps = kept.clone();
        let keep: Keep = Rc::new(move |value| {
            keeps.borrow_mut().push(value.map(Into::into));
            Ok(())
        });
        let gave = host.run_until(fetch(&plugin, "{}".into(), false, None, keep));
        assert_eq!(gave.unwrap().as_deref(), Some("\"at once\""));
        assert!(kept.borrow().is_empty());
        host.advance(Duration::from_secs(2));
        assert_eq!(*kept.borrow(), [Some("{\"n\":1}".into()), Some("{\"n\":2}".into())]);
    }
}
