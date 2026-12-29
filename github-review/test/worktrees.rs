// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Making and removing review worktrees with the real git, against what the daemon part in TypeScript (up to 1.42.4)
//! answered, ran and left (worktrees/<name>.json): the steps of a scene are done again in a folder of the test, and each
//! call must give the same, the ids of the commits and what the person agrees to included.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::thread;

use gasho_plugin::daemon::github::Output;
use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::testing::{FakeHost, GithubCall};
use gasho_plugin::{ExecError, PluginError};
use gasho_plugin_github_review::daemon::GithubReview;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::real_git::{Temp, git_in};

#[derive(Deserialize)]
struct Scene {
    scene: String,
    steps: Vec<Step>,
}

/// Paths are from the folder of the test.
#[derive(Deserialize)]
#[serde(untagged)]
enum Step {
    /// The folder it runs in, then its arguments.
    Git {
        git: Vec<String>,
    },
    Write {
        write: (String, String),
    },
    Folder {
        folder: String,
    },
    Remove {
        remove: String,
    },
    Call(Box<Asked>),
}

#[derive(Deserialize)]
struct Asked {
    call: String,
    params: Value,
    folders: Vec<String>,
    /// Runs this git once the daemon part's git with the argument `after` ended.
    meanwhile: Option<Meanwhile>,
    gh: Vec<Gh>,
    /// The git of the daemon part: "read" or "write", its timeout, its arguments.
    runs: Vec<String>,
    answer: Option<Value>,
    /// For the person.
    error: Option<String>,
    left: Vec<String>,
}

#[derive(Clone, Deserialize)]
struct Meanwhile {
    after: String,
    git: Vec<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Gh {
    args: Vec<String>,
    repo: Option<String>,
    max_age_seconds: Option<u32>,
    timeout_ms: Option<u32>,
    stdout: Option<String>,
    error: Option<GhError>,
}

#[derive(Clone, Deserialize)]
struct GhError {
    code: i32,
    stderr: String,
}

impl Gh {
    fn is(&self, call: &GithubCall) -> bool {
        !call.write
            && (&self.args, &self.repo) == (&call.args, &call.repo)
            && (self.max_age_seconds, self.timeout_ms) == (call.max_age_seconds, call.timeout_ms)
    }

    fn answer(self) -> Result<Output, ExecError> {
        match self.error {
            Some(e) => Err(ExecError::exited(e.code, "", e.stderr)),
            None => Ok(Output {
                stdout: self.stdout.unwrap_or_default(),
                stderr: String::new(),
            }),
        }
    }
}

fn args(all: &[String]) -> (&str, Vec<&str>) {
    let (dir, args) = all.split_first().expect("the folder git runs in");
    (dir, args.iter().map(String::as_str).collect())
}

struct Stage {
    temp: Temp,
    host: FakeHost,
    ran: Rc<RefCell<Vec<String>>>,
    meanwhile: Rc<RefCell<Option<Meanwhile>>>,
    started: bool,
    /// The call before was one of a method there is no more.
    skipped: bool,
}

impl Stage {
    fn new(scene: &str) -> Self {
        let (temp, host) = (Temp::new(scene), FakeHost::new());
        let (ran, meanwhile) = (Rc::<RefCell<Vec<String>>>::default(), Rc::<RefCell<_>>::default());
        let stage = Self {
            temp,
            host,
            ran: ran.clone(),
            meanwhile: meanwhile.clone(),
            started: false,
            skipped: false,
        };
        let root = stage.temp.root().to_owned();
        stage.temp.serve(&stage.host, move |all, env, timeout| {
            let is_read = env.contains(&("GIT_OPTIONAL_LOCKS".into(), "0".into()));
            assert!(env.contains(&("LC_ALL".into(), "C".into())));
            // The one that is read a line at a time ran with -z before.
            let (timeout, z) = timeout.map_or((15_000, " -z"), |t| (t, ""));
            let kind = if is_read { "read" } else { "write" };
            ran.borrow_mut().push(format!("{kind} {timeout} {}{z}", all.join(" ")));
            let then: Option<Meanwhile> = meanwhile.borrow().clone();
            if let Some(m) = then.filter(|m| all.contains(&m.after)) {
                let (dir, args) = args(&m.git);
                git_in(&root, dir, &args);
            }
        });
        stage
    }

    fn outward(&self, text: &str) -> String {
        text.replace(self.temp.root().to_str().unwrap(), "<root>")
    }

    /// What there is of the clones.
    fn left(&self, folders: &[String]) -> Vec<String> {
        let mut left = Vec::new();
        for dir in folders {
            let list = |args: &[&str]| self.temp.git(dir, args);
            left.push(list(&["worktree", "list", "--porcelain"]));
            left.push(list(&["for-each-ref", "--format=%(refname) %(objectname)"]));
            let config = list(&["config", "--local", "--list"]);
            left.extend(config.lines().filter(|l| l.starts_with("branch.")).map(Into::into));
            let beside = Path::new(dir).parent().unwrap().to_str().unwrap();
            let names = fs::read_dir(self.temp.path(beside)).unwrap();
            let mut names: Vec<_> = names.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            left.extend(names.iter().map(|n| format!("folder {beside}/{n}")));
        }
        let lines = left.iter().flat_map(|l| l.lines()).filter(|l| !l.is_empty());
        lines.map(|l| self.outward(l)).collect()
    }

    fn follow(&self, asked: &Value) {
        let dir = self.host.data_dir();
        fs::create_dir_all(&dir).unwrap();
        let mut entry = asked.clone();
        entry["at"] = gasho_plugin::time::now().into();
        fs::write(
            Path::new(&dir).join("cleanups.json"),
            json!({ "cleanups": [entry] }).to_string(),
        )
        .unwrap();
    }

    fn call(&mut self, mut asked: Asked, at: &str) {
        match asked.call.as_str() {
            // No method of its own any more: starting a session says them (sending.rs).
            "projectFiles" => {
                self.skipped = true;
                return;
            }
            // What asking for a merge or a send-back keeps now.
            "cleanup" => return self.follow(&asked.params),
            // The address of the pull request on the screen: the one GitHub gives.
            "create" => {
                let answers = asked
                    .gh
                    .iter()
                    .filter_map(|g| serde_json::from_str(g.stdout.as_ref()?).ok());
                let mut urls = answers.map(|a: Value| a["data"]["repository"]["pullRequest"]["url"].clone());
                asked.params["url"] = urls.find(Value::is_string).unwrap_or_else(|| "".into());
            }
            _ => {}
        }
        let folders: Vec<String> = asked.folders.iter().map(|f| self.temp.path(f)).collect();
        self.host
            .folders(&folders.iter().map(String::as_str).collect::<Vec<_>>());
        if !self.started {
            self.started = true;
            self.host.run_until(GithubReview::run()).unwrap();
        }
        self.ran.borrow_mut().clear();
        *self.meanwhile.borrow_mut() = asked.meanwhile.clone();
        let left_to_ask = Rc::new(RefCell::new(asked.gh));
        let (answers, place) = (left_to_ask.clone(), at.to_owned());
        self.host.on_github(move |call| {
            let mut answers = answers.borrow_mut();
            let known = answers.iter().position(|a| a.is(call));
            let known = known.unwrap_or_else(|| panic!("{place}: gh was not asked this: {call:?}"));
            answers.remove(known).answer()
        });

        let method = GithubReview::call(asked.call, asked.params.to_string(), Call::default());
        let answer = self.host.run_until(method);
        let answer = answer.map(|a| serde_json::from_str::<Value>(&self.outward(&a)).unwrap());
        let ran = self.ran.borrow().iter().map(|r| self.outward(r)).collect::<Vec<_>>();
        match answer {
            Ok(answer) => assert_eq!(Some(answer), asked.answer, "{at}: its answer, after {ran:#?}"),
            Err(PluginError::User(why)) => assert_eq!(Some(self.outward(&why)), asked.error, "{at}: its error"),
            Err(e) => assert_eq!((asked.answer, asked.error), (None, None), "{at}: it failed with {e:?}"),
        }
        // The TypeScript asked twice whether a commit is here.
        let once = |mut runs: Vec<String>| {
            // A call left out here had read the clone.
            if self.skipped {
                runs.retain(|r| !r.ends_with("worktree list --porcelain"));
            }
            runs.into_iter().collect::<BTreeSet<_>>()
        };
        assert_eq!(once(ran), once(asked.runs), "{at}: what git ran");
        self.skipped = false;
        assert_eq!(left_to_ask.borrow().len(), 0, "{at}: gh was not asked all");
        assert_eq!(self.left(&asked.folders), asked.left, "{at}: what is left");
    }

    fn step(&mut self, step: Step, at: &str) {
        let real = |text: &str| text.replace("<root>", self.temp.root().to_str().unwrap());
        match step {
            Step::Git { git } => {
                let git: Vec<String> = git.iter().map(|a| real(a)).collect();
                let (dir, args) = args(&git);
                self.temp.git(dir, &args);
            }
            Step::Write { write: (file, text) } => {
                let file = self.temp.path(&file);
                fs::create_dir_all(Path::new(&file).parent().unwrap()).unwrap();
                fs::write(file, text).unwrap();
            }
            Step::Folder { folder } => fs::create_dir_all(self.temp.path(&folder)).unwrap(),
            Step::Remove { remove } => {
                let path = self.temp.path(&remove);
                let removed = if Path::new(&path).is_dir() {
                    fs::remove_dir_all(&path)
                } else {
                    fs::remove_file(&path)
                };
                removed.unwrap();
            }
            Step::Call(asked) => self.call(*asked, at),
        }
    }
}

#[test]
fn it_makes_and_removes_worktrees_as_the_typescript_did() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/test/worktrees");
    let files: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    assert!(!files.is_empty());
    // Each on a thread of its own, which has what the part keeps to itself.
    let scenes = files.into_iter().map(|file| {
        thread::spawn(move || {
            let Scene { scene, steps } = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
            let mut stage = Stage::new(&scene);
            for (i, step) in steps.into_iter().enumerate() {
                stage.step(step, &format!("{scene}, step {}", i + 1));
            }
        })
    });
    let failed = scenes
        .collect::<Vec<_>>()
        .into_iter()
        .filter_map(|t| t.join().err())
        .count();
    assert_eq!(failed, 0, "scenes that are not as recorded");
}
