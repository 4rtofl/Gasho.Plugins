// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! One board plugin in Boa: a context of its own, with the plugin's files as modules and driver.js beside them.
//!
//! Every call here is one turn, which gives back what it asks the host for ([`Request`]) and never waits: Boa's garbage
//! collector lives in the thread-locals of the task that made the context, so nothing of it may be held elsewhere, or
//! across an `.await` (mod.rs). A turn may take [`TURN`]; the plugin's functions and loops look at the clock
//! (`__tick`, source.rs), and one that takes longer, or more memory than [`MEMORY`], is stopped with an error that
//! JavaScript cannot catch. The engine is then [`Broken`], and is dropped.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use boa_engine::builtins::promise::PromiseState;
use boa_engine::context::HostHooks;
use boa_engine::context::time::{Clock, JsInstant};
use boa_engine::error::RuntimeLimitError;
use boa_engine::module::{Module, ModuleLoader, ModuleRequest, Referrer};
use boa_engine::object::builtins::JsPromise;
use boa_engine::object::{JsObject, ObjectInitializer};
use boa_engine::realm::Realm;
use boa_engine::{
    Context, Finalize, JsArgs, JsError, JsNativeError, JsResult, JsString, JsValue, NativeFunction, Source, Trace,
};
use gasho_plugin::text::from_json;
use serde::Deserialize;

use super::memory;
use super::source::{self, TICK};
use super::text::compare;
use crate::daemon::code::PluginCode;
use crate::daemon::dates;
use crate::daemon::read::json_error;

/// How long one turn may take: `state` for all the cards of a repository, `headings`, or `fetch` until it waits. The
/// host stops the whole part after 5 seconds.
pub const TURN: Duration = Duration::from_secs(3);
/// How much memory a turn may take, in bytes: the host stops the whole part at 512 MB.
const MEMORY: usize = 128 * 1024 * 1024;
/// The clock is looked at once in this many ticks.
const TICKS: u32 = 64;
/// How deep calls may go: each takes of the component's stack when it goes through a function of the engine's own
/// (`map`, `sort`).
const DEPTH: usize = 400;
/// The longest JSON a `fetch` may give, and keep.
pub const FETCH_MAX_BYTES: usize = 256 * 1024;

/// What the plugin waits for; [`Engine::settle`] answers it.
#[derive(Debug)]
pub struct Request {
    pub id: u32,
    /// "read", "exec" or "sleep".
    pub kind: String,
    /// JSON.
    pub given: String,
}

/// Why a `fetch` failed, as driver.js tells it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Failed {
    pub message: String,
    /// The error came from gh ("gh"), or from this command.
    pub from: Option<String>,
    pub code: serde_json::Value,
    pub killed: bool,
    pub stderr: Option<String>,
    /// The message is for the person as it is.
    pub for_person: bool,
}

/// What a call of `fetch` gave: JSON, or none for undefined.
pub type Fetched = Result<Option<String>, Box<Failed>>;

/// The engine was stopped, and why.
#[derive(Clone, Debug)]
pub struct Broken(pub String);

/// Why a plugin cannot be used.
#[derive(Clone, Debug)]
pub struct Problem {
    pub error: String,
    pub file: Option<String>,
    pub line: Option<usize>,
}

impl Problem {
    pub fn new(error: impl Into<String>) -> Self {
        Self {
            error: error.into(),
            file: None,
            line: None,
        }
    }
}

/// What the plugin exports beside `state`.
#[derive(Clone, Copy, Debug)]
pub struct Exports {
    pub fetch: bool,
}

/// How far the plugin has loaded.
pub enum Loading {
    /// It waits at the top of a file (`await`).
    Waits,
    Done(Result<Exports, Problem>),
}

/// Keeps what a `fetch` sets in its store: the error when it cannot.
pub type Keep = Rc<dyn Fn(Option<&str>) -> Result<(), String>>;

/// What the functions of `host` in driver.js work with. It holds nothing of the garbage collector.
#[derive(Default)]
struct Host {
    ticks: Cell<u32>,
    /// When the turn ends, and the memory it may reach.
    until: Cell<Option<(Instant, usize)>>,
    broken: RefCell<Option<Broken>>,
    next: Cell<u32>,
    asked: RefCell<Vec<Request>>,
    done: RefCell<Vec<(u32, Fetched)>>,
}

/// Its key in the context's data.
struct Held(Rc<Host>);

fn host(context: &Context) -> JsResult<Rc<Host>> {
    let held = context.get_data::<Held>().map(|h| h.0.clone());
    held.ok_or_else(|| JsNativeError::error().with_message("no host").into())
}

fn string(args: &[JsValue], n: usize, context: &mut Context) -> JsResult<String> {
    Ok(args.get_or_undefined(n).to_string(context)?.to_std_string_lossy())
}

/// The JSON at `n`; none for undefined.
fn json(args: &[JsValue], n: usize, context: &mut Context) -> JsResult<Option<String>> {
    match args.get_or_undefined(n).is_undefined() {
        true => Ok(None),
        false => string(args, n, context).map(Some),
    }
}

fn text(s: &str) -> JsValue {
    JsString::from(s).into()
}

fn tick(_: &JsValue, _: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let Some(held) = context.get_data::<Held>() else {
        return Ok(JsValue::undefined());
    };
    let host = &held.0;
    let Some((until, memory)) = host.until.get() else {
        return Ok(JsValue::undefined());
    };
    let ticks = host.ticks.get().wrapping_add(1);
    host.ticks.set(ticks);
    let why = if memory::used() > memory {
        format!(
            "メモリーを {} MB より多く使ったので、止めました。",
            MEMORY / 1024 / 1024
        )
    } else if ticks.is_multiple_of(TICKS) && Instant::now() >= until {
        format!("{} 秒たっても終わりませんでした。", TURN.as_secs())
    } else {
        return Ok(JsValue::undefined());
    };
    host.broken.borrow_mut().get_or_insert(Broken(why));
    // Not one that `catch` catches.
    Err(JsError::from(RuntimeLimitError::LoopIteration))
}

fn ask(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let (kind, given) = (string(args, 0, context)?, string(args, 1, context)?);
    let host = host(context)?;
    let id = host.next.get() + 1;
    host.next.set(id);
    host.asked.borrow_mut().push(Request { id, kind, given });
    Ok(id.into())
}

fn done(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let call = args.get_or_undefined(0).to_u32(context)?;
    let json = json(args, 2, context)?;
    let gave = if args.get_or_undefined(1).to_boolean() {
        Ok(json)
    } else {
        Err(serde_json::from_str(&json.unwrap_or_default()).unwrap_or_default())
    };
    host(context)?.done.borrow_mut().push((call, gave));
    Ok(JsValue::undefined())
}

fn fits(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    Ok((string(args, 0, context)?.len() <= FETCH_MAX_BYTES).into())
}

fn log(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let line = format!("board plugin: {}", string(args, 0, context)?);
    gasho_plugin::daemon::host::log(gasho_plugin::daemon::host::LogLevel::Info, &line);
    Ok(JsValue::undefined())
}

/// JSON.parse, but for its reviver: Boa's own runs the text as a script, whose names and texts stay in the context for as
/// long as it is there. Its words for a text that is no JSON are those of Node.js.
fn parse(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let json = string(args, 0, context)?;
    let read = from_json(&json).map_err(|e| JsNativeError::syntax().with_message(json_error(&json, &e)))?;
    JsValue::from_json(&read, context)
}

/// What puts a value of a store in its file; it goes when the store does.
struct Keeps(Keep);

impl Finalize for Keeps {}

// SAFETY: a Keep holds nothing of the garbage collector.
unsafe impl Trace for Keeps {
    boa_engine::gc::empty_trace!();
}

fn keeps(keep: Keep) -> NativeFunction {
    let puts = |_: &JsValue, args: &[JsValue], keep: &Keeps, context: &mut Context| {
        let json = json(args, 0, context)?;
        Ok((keep.0)(json.as_deref()).map_or_else(|why| text(&why), |()| JsValue::undefined()))
    };
    NativeFunction::from_copy_closure_with_captures(puts, Keeps(keep))
}

fn compared(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let (a, b) = (string(args, 0, context)?, string(args, 1, context)?);
    let (numeric, alike) = (
        args.get_or_undefined(2).to_boolean(),
        args.get_or_undefined(3).to_boolean(),
    );
    Ok((compare(&a, &b, numeric, alike) as i32).into())
}

/// The time of day of the working server, and no code made from text: a loop in it would not be stopped.
struct Hooks;

impl HostHooks for Hooks {
    fn local_timezone_offset_seconds(&self, seconds: i64) -> i32 {
        dates::offset_at(seconds)
    }

    fn ensure_can_compile_strings(
        &self,
        _: Realm,
        _: &[JsString],
        _: &JsString,
        _: bool,
        _: &mut Context,
    ) -> JsResult<()> {
        Err(JsNativeError::eval()
            .with_message("eval と new Function は、カンバン用のプラグインでは使えません。")
            .into())
    }
}

struct TimeOfDay(Instant);

impl Clock for TimeOfDay {
    fn now(&self) -> JsInstant {
        let d = self.0.elapsed();
        JsInstant::new(d.as_secs(), d.subsec_nanos())
    }

    fn system_time_millis(&self) -> i64 {
        i64::try_from(gasho_plugin::time::now()).unwrap_or(i64::MAX)
    }
}

/// The plugin's files, by the name `runnable` gives them.
#[derive(Default)]
struct Files(RefCell<HashMap<String, Module>>);

impl ModuleLoader for Files {
    async fn load_imported_module(
        self: Rc<Self>,
        _: Referrer,
        request: ModuleRequest,
        _: &RefCell<&mut Context>,
    ) -> JsResult<Module> {
        let name = request.specifier().to_std_string_lossy();
        let found = self.0.borrow().get(&name).cloned();
        found.ok_or_else(|| {
            JsNativeError::typ()
                .with_message(format!("{name} がありません。"))
                .into()
        })
    }
}

pub struct Engine {
    context: Context,
    host: Rc<Host>,
    driver: JsObject,
    entry: Module,
    place: Module,
    running: JsPromise,
    files: Vec<String>,
}

const PLACE: &str = include_str!("../../../plugins/place.ts");

fn broken(e: &JsError) -> Broken {
    Broken(match e.as_engine() {
        Some(_) if e.to_string().contains("recursive") => "関数の呼び出しが深くなりすぎました。".into(),
        _ => e.to_string(),
    })
}

impl Engine {
    /// Runs the files of `plugin`, whose imports name each other in no loop, up to where they wait.
    pub fn load(plugin: &PluginCode) -> Result<Self, Problem> {
        let internal = |e: JsError| Problem::new(format!("読み込めません：{e}"));
        let files = Rc::new(Files::default());
        let mut context = Context::builder()
            .module_loader(files.clone())
            .host_hooks(Rc::new(Hooks))
            .clock(Rc::new(TimeOfDay(Instant::now())))
            .build()
            .map_err(internal)?;
        context.runtime_limits_mut().set_recursion_limit(DEPTH);
        let host = Rc::new(Host::default());
        context.insert_data(Held(host.clone()));
        let driver = driver(&mut context).map_err(internal)?;

        let place = source::strip("place.ts", PLACE).map_err(|e| Problem::new(e.message))?;
        let place = Module::parse(Source::from_bytes(&place), None, &mut context).map_err(internal)?;
        let mut entry = None;
        for (n, (file, module)) in plugin.modules.iter().enumerate() {
            let names = |path: &str| plugin.modules.iter().position(|(f, _)| f == path);
            let code = module.runnable(|path| names(path).map_or_else(String::new, |n| format!("m{n}")));
            let module = Module::parse(Source::from_bytes(&code).with_path(Path::new(file)), None, &mut context)
                .map_err(|e| Problem {
                    file: Some(file.clone()),
                    ..internal(e)
                })?;
            files.0.borrow_mut().insert(format!("m{n}"), module.clone());
            if n == 0 {
                entry = Some(module);
            }
        }
        let entry = entry.ok_or_else(|| Problem::new("index.ts がありません。"))?;
        let running = place.load_link_evaluate(&mut context);
        let mut engine = Self {
            files: plugin.modules.iter().map(|(f, _)| f.clone()).collect(),
            context,
            host,
            driver,
            entry,
            place,
            running,
        };
        let entry = engine.entry.clone();
        let ran = engine.turn(|context, _| {
            context.run_jobs()?;
            Ok(entry.load_link_evaluate(context))
        });
        engine.running = ran.map_err(|b| Problem::new(format!("読み込めません：{}", b.0)))?;
        Ok(engine)
    }

    /// One turn of the plugin, with the jobs it leaves.
    fn turn<T>(&mut self, run: impl FnOnce(&mut Context, &JsObject) -> JsResult<T>) -> Result<T, Broken> {
        let host = self.host.clone();
        host.until.set(Some((Instant::now() + TURN, memory::used() + MEMORY)));
        let ran = run(&mut self.context, &self.driver).and_then(|gave| self.context.run_jobs().map(|()| gave));
        host.until.set(None);
        let stopped = host.broken.borrow_mut().take();
        match (stopped, ran) {
            (Some(why), _) => Err(why),
            // driver.js catches what the plugin throws: this is the engine's.
            (None, Err(e)) => Err(broken(&e)),
            (None, Ok(gave)) => Ok(gave),
        }
    }

    fn call(&mut self, name: &str, args: &[JsValue]) -> Result<Option<String>, Broken> {
        let gave = self.turn(|context, driver| call(context, driver, name, args))?;
        Ok(gave.as_string().map(|s| s.to_std_string_lossy()))
    }

    /// How far the loading is, now that the last turn is over.
    pub fn loading(&mut self) -> Result<Loading, Broken> {
        match self.running.state() {
            PromiseState::Pending => return Ok(Loading::Waits),
            PromiseState::Rejected(e) => {
                let told = self.call("told", &[e])?.unwrap_or_default();
                return Ok(Loading::Done(Err(self.problem(&told))));
            }
            PromiseState::Fulfilled(_) => {}
        }
        let modules = [
            self.entry.namespace(&mut self.context).into(),
            self.place.namespace(&mut self.context).into(),
        ];
        if let Some(odd) = self.call("use", &modules)? {
            return Ok(Loading::Done(Err(Problem::new(odd))));
        }
        let fetch = self.turn(|context, driver| call(context, driver, "fetches", &[]))?;
        Ok(Loading::Done(Ok(Exports {
            fetch: fetch.to_boolean(),
        })))
    }

    /// Why loading failed, from what driver.js `told`: its message, and the first of the plugin's files in its stack.
    fn problem(&self, told: &str) -> Problem {
        #[derive(Default, Deserialize)]
        struct Told {
            message: String,
            stack: String,
        }
        let told: Told = serde_json::from_str(told).unwrap_or_default();
        let at = self.files.iter().filter_map(|file| {
            let (at, rest) = told.stack.match_indices(file.as_str()).find_map(|(at, _)| {
                let rest = told.stack[at + file.len()..].strip_prefix(':')?;
                Some((at, rest))
            })?;
            let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
            Some((at, file, rest[..digits].parse().ok()?))
        });
        let first = at.min_by_key(|(at, ..)| *at);
        Problem {
            error: format!("読み込めません：{}", told.message),
            file: first.map(|(_, file, _)| file.clone()),
            line: first.map(|(.., line)| line),
        }
    }

    /// Calls `fetch` as the call `id`: what it gives is in [`Engine::ended`], maybe after a few turns.
    pub fn fetch(&mut self, id: u32, repo: &str, fresh: bool, kept: Option<&str>, keep: Keep) -> Result<(), Broken> {
        let kept = kept.map_or_else(JsValue::undefined, text);
        let keep = keeps(keep).to_js_function(self.context.realm());
        self.call("fetch", &[id.into(), text(repo), fresh.into(), kept, keep.into()])
            .map(drop)
    }

    /// Answers what the plugin asked for as `id`, with JSON.
    pub fn settle(&mut self, id: u32, answer: Result<Option<&str>, &str>) -> Result<(), Broken> {
        let (ok, json) = match answer {
            Ok(json) => (true, json),
            Err(json) => (false, Some(json)),
        };
        let json = json.map_or_else(JsValue::undefined, text);
        self.call("settle", &[id.into(), ok.into(), json]).map(drop)
    }

    /// Has what `fetch` gave for one repository for its cards and then its headings, as `id`.
    pub fn open(&mut self, id: u32, repo: &str, fetched: Option<&str>) -> Result<(), Broken> {
        let fetched = fetched.map_or_else(JsValue::undefined, text);
        self.call("open", &[id.into(), text(repo), fetched]).map(drop)
    }

    /// Where `state` puts each of `cards`: JSON, a list of { id, column, … } or { id, error }.
    pub fn cards(&mut self, id: u32, cards: &str) -> Result<String, Broken> {
        Ok(self.call("cards", &[id.into(), text(cards)])?.unwrap_or_default())
    }

    /// What `headings` gives: JSON, { headings, error }; none without it. The last of `id`.
    pub fn headings(&mut self, id: u32) -> Result<Option<String>, Broken> {
        self.call("headings", &[id.into()])
    }

    /// What the plugin asked the host for since the last time.
    pub fn asked(&self) -> Vec<Request> {
        self.host.asked.take()
    }

    /// The calls of `fetch` that ended since the last time.
    pub fn ended(&self) -> Vec<(u32, Fetched)> {
        self.host.done.take()
    }
}

fn call(context: &mut Context, driver: &JsObject, name: &str, args: &[JsValue]) -> JsResult<JsValue> {
    let f = driver.get(JsString::from(name), context)?;
    let f = f
        .as_callable()
        .ok_or_else(|| JsNativeError::typ().with_message(name.to_owned()))?;
    f.call(&JsValue::undefined(), args, context)
}

type HostFn = fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>;

/// The functions of driver.js, once it put its globals in place.
fn driver(context: &mut Context) -> JsResult<JsObject> {
    context.register_global_builtin_callable(JsString::from(TICK), 0, NativeFunction::from_fn_ptr(tick))?;
    let all: [(&str, HostFn); 6] = [
        ("ask", ask),
        ("done", done),
        ("fits", fits),
        ("log", log),
        ("parse", parse),
        ("compare", compared),
    ];
    let mut host = ObjectInitializer::new(context);
    for (name, f) in all {
        host.function(NativeFunction::from_fn_ptr(f), JsString::from(name), 0);
    }
    let host = host.build();
    let locale = context.eval(Source::from_bytes(include_str!("locale.js")))?;
    let make = context.eval(Source::from_bytes(include_str!("driver.js")))?;
    let make = make
        .as_callable()
        .ok_or_else(|| JsNativeError::typ().with_message("driver.js"))?;
    let driver = make.call(&JsValue::undefined(), &[host.into(), locale], context)?;
    driver
        .as_object()
        .ok_or_else(|| JsNativeError::typ().with_message("driver.js").into())
}
