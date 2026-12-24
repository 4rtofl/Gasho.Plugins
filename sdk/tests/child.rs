// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Commands the plugin talks with (process.spawn), on the fake host's scripted ones: no process starts here.
#![cfg(feature = "daemon")]

use std::time::Duration;

use gasho_plugin::ExecError;
use gasho_plugin::daemon::process::{Child, RunOptions, SpawnOptions, StreamError, collect, spawn};
use gasho_plugin::tasks::Stop;
use gasho_plugin::testing::{FakeHost, block_on};
use gasho_plugin::time::{self, TimedOut, sleep, with_timeout};
use serde_json::{Value, json};

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn start() -> Child {
    spawn("agent", ["acp"], SpawnOptions::default()).unwrap()
}

/// A command that answers each line of JSON-RPC, says something on the way, and ends with its stdin.
fn server(host: &FakeHost) {
    host.on_spawn(|_, child| {
        Ok(Box::pin(async move {
            while let Some(line) = child.read_line().await {
                let asked: Value = serde_json::from_str(&line).unwrap();
                child.eprint("working\n").await;
                child.println("not JSON").await;
                child
                    .println(json!({"id": asked["id"], "result": asked["method"]}).to_string())
                    .await;
            }
            0
        }))
    });
}

async fn request(child: &mut Child, id: u32, method: &str) -> Option<Value> {
    child
        .write(format!("{}\n", json!({"id": id, "method": method})))
        .await
        .ok()?;
    while let Some(line) = child.next_line().await.ok()? {
        match serde_json::from_str::<Value>(&line) {
            Ok(answer) if answer["id"] == id => return Some(answer["result"].clone()),
            _ => {}
        }
    }
    None
}

#[test]
fn it_is_written_to_and_read_line_by_line() {
    let host = FakeHost::new();
    server(&host);
    let options = SpawnOptions {
        cwd: Some("/w".into()),
        env: vec![("NO_COLOR".into(), "1".into())],
    };
    let (first, second, status, stderr) = block_on(async {
        let mut child = spawn("agent", ["acp"], options.clone()).unwrap();
        let first = request(&mut child, 1, "initialize").await;
        let second = request(&mut child, 2, "prompt").await;
        child.close_stdin();
        assert_eq!(child.next_line().await, Ok(None));
        let status = child.wait().await;
        (first, second, status, child.stderr())
    });
    assert_eq!((first, second), (Some(json!("initialize")), Some(json!("prompt"))));
    assert!(status.success());
    assert_eq!(stderr, "working\nworking\n");

    let calls = host.spawns();
    assert_eq!(calls[0].command, "agent");
    assert_eq!(calls[0].args, ["acp"]);
    assert_eq!(calls[0].options, options);
    let child = &host.children()[0];
    assert_eq!(
        child.stdin(),
        "{\"id\":1,\"method\":\"initialize\"}\n{\"id\":2,\"method\":\"prompt\"}\n"
    );
    assert!(child.is_stdin_closed());
    assert!(!child.is_killed(), "it ended by itself");
}

#[test]
fn lines_come_whole_however_they_are_written() {
    let host = FakeHost::new();
    host.on_spawn(|_, child| {
        Ok(Box::pin(async move {
            child.print("a").await;
            sleep(secs(1)).await;
            // Half of a character, then the rest.
            child.print(&"あ".as_bytes()[..1]).await;
            sleep(secs(1)).await;
            child.print(&"あ".as_bytes()[1..]).await;
            child.print("\r\n\nlast, with no end").await;
            3
        }))
    });
    let (lines, status) = host.run_until(async {
        let mut child = start();
        let mut lines = Vec::new();
        while let Some(line) = child.next_line().await.unwrap() {
            lines.push(line);
        }
        (lines, child.wait().await)
    });
    assert_eq!(lines, ["aあ", "", "last, with no end"]);
    assert_eq!((status.code, status.signal), (Some(3), None));
}

#[test]
fn a_wait_that_is_given_up_loses_no_output() {
    let host = FakeHost::new();
    host.on_spawn(|_, child| {
        Ok(Box::pin(async move {
            child.print("one ").await;
            sleep(secs(10)).await;
            child.println("line").await;
            child.killed().await;
            0
        }))
    });
    host.run_until(async {
        let mut child = start();
        assert_eq!(with_timeout(secs(4), child.next_line()).await, Err(TimedOut));
        assert_eq!(with_timeout(secs(4), child.next_line()).await, Err(TimedOut));
        assert_eq!(child.next_line().await, Ok(Some("one line".into())));
    });
}

#[test]
fn stderr_and_stdout_are_read_while_it_is_written_to() {
    // More than a pipe holds, each way: a side that did not read would stop both.
    const MUCH: usize = 300 * 1024;
    let host = FakeHost::new();
    host.on_spawn(|_, child| {
        Ok(Box::pin(async move {
            child.eprint(vec![b'e'; MUCH]).await;
            child.print(vec![b'o'; MUCH]).await;
            let read = child.read_to_end().await.len();
            child.println(format!("\n{read}")).await;
            0
        }))
    });
    let (lines, stderr) = block_on(async {
        let mut child = start().max_stderr(16 * 1024);
        child.write(vec![b'i'; MUCH]).await.unwrap();
        child.close_stdin();
        let mut lines = Vec::new();
        while let Some(line) = child.next_line().await.unwrap() {
            lines.push(line);
        }
        (lines, child.stderr())
    });
    assert_eq!(lines[0].len(), MUCH);
    assert_eq!(lines[1], MUCH.to_string());
    assert_eq!(
        stderr.len(),
        16 * 1024,
        "the first of it is kept, the rest is read and left"
    );
}

#[test]
fn a_line_that_is_too_long_stops_it() {
    let host = FakeHost::new();
    host.on_spawn(|_, child| {
        Ok(Box::pin(async move {
            child.println("ok").await;
            child.print("x".repeat(200)).await;
            child.killed().await;
            0
        }))
    });
    let (first, second, again) = block_on(async {
        let mut child = start().max_line(100);
        (
            child.next_line().await,
            child.next_line().await,
            child.next_line().await,
        )
    });
    assert_eq!(first, Ok(Some("ok".into())));
    let e = second.unwrap_err();
    assert!(e.killed);
    assert_eq!(again.unwrap_err(), e);
    assert!(host.children()[0].is_killed());
}

#[test]
fn too_much_output_stops_it() {
    let host = FakeHost::new();
    host.on_spawn(|_, child| {
        Ok(Box::pin(async move {
            loop {
                child.println("0123456789").await;
            }
        }))
    });
    let (lines, e) = block_on(async {
        let mut child = start().max_stdout(35);
        let mut lines = 0;
        loop {
            match child.next_line().await {
                Ok(Some(_)) => lines += 1,
                Ok(None) => panic!("it ended"),
                Err(e) => return (lines, e),
            }
        }
    });
    assert_eq!(lines, 3);
    assert!(e.killed);
    assert!(host.children()[0].is_killed());
}

#[test]
fn a_wait_is_stopped_from_outside_and_dropping_it_ends_the_command() {
    let host = FakeHost::new();
    host.on_spawn(|_, child| {
        Ok(Box::pin(async move {
            child.read_to_end().await;
            0
        }))
    });
    let stop = Stop::new();
    let inner = stop.clone();
    let talk = host.start(async move {
        let mut child = start();
        inner.unless_stopped(request(&mut child, 1, "prompt")).await
    });
    let child = host.children()[0].clone();
    assert!(!talk.is_done());
    assert!(child.is_running());
    stop.stop();
    host.run_tasks();
    assert_eq!(talk.take(), Some(None));
    assert!(child.is_dropped());
    assert!(!child.is_running());
}

#[test]
fn kill_ends_it_or_ends_it_5_s_later_when_it_does_not_listen() {
    let host = FakeHost::new();
    host.now(0);
    host.on_spawn(|call, child| {
        let listens = call.args[0] == "listens";
        if !listens {
            child.trap_term();
        }
        Ok(Box::pin(async move {
            if !listens {
                child.killed().await;
                child.println("still here").await;
            }
            std::future::pending::<i32>().await
        }))
    });
    let (status, other, line) = host.run_until(async {
        let mut child = spawn("agent", ["listens"], SpawnOptions::default()).unwrap();
        child.kill();
        let status = child.wait().await;
        assert_eq!(time::now(), 0);
        let mut child = spawn("agent", ["does not"], SpawnOptions::default()).unwrap();
        child.kill();
        (status, child.wait().await, child.next_line().await)
    });
    assert_eq!((status.code, status.signal), (None, Some(15)));
    assert_eq!((other.code, other.signal), (None, Some(9)));
    assert_eq!(line, Ok(Some("still here".into())));
    assert_eq!(time::now(), 5_000);
}

#[test]
fn writing_to_one_that_ended_says_so() {
    let host = FakeHost::new();
    host.on_spawn(|_, child| {
        Ok(Box::pin(async move {
            child.eprint("ログインしていません").await;
            1
        }))
    });
    block_on(async {
        let mut child = start();
        assert_eq!(child.next_line().await, Ok(None));
        assert_eq!(child.write("hi\n").await, Err(StreamError::Closed));
        assert_eq!(child.wait().await.code, Some(1));
        assert_eq!(child.stderr(), "ログインしていません");
    });
}

#[test]
fn one_that_cannot_start_is_an_error() {
    let host = FakeHost::new();
    let Err(e) = spawn("agy", ["acp"], SpawnOptions::default()) else {
        panic!("started");
    };
    assert!(e.not_found);
    host.on_spawn(|call, _| Err(ExecError::not_found(&call.command)));
    assert!(spawn("agy", ["acp"], SpawnOptions::default()).is_err_and(|e| e.not_found));
    assert_eq!(host.spawns().len(), 2);
    assert!(host.children().is_empty());
}

// collect: a command run to its end, as process::run has it, that gives what it wrote when it is stopped too.

fn with_stdin(text: &str) -> RunOptions {
    RunOptions {
        stdin: Some(text.into()),
        timeout_ms: Some(60_000),
        ..Default::default()
    }
}

#[test]
fn collect_gives_stdin_and_keeps_both_streams() {
    let host = FakeHost::new();
    host.on_spawn(|call, child| {
        let code = call.args.len() as i32;
        Ok(Box::pin(async move {
            let said = child.read_to_end().await;
            child.eprint("warn").await;
            child.print([b"said ", said.as_slice()].concat()).await;
            code
        }))
    });
    let none: [&str; 0] = [];
    let out = block_on(collect("claude", none, with_stdin("hello"), &Stop::new())).unwrap();
    assert_eq!((out.stdout.as_str(), out.stderr.as_str()), ("said hello", "warn"));

    // What a command that failed wrote is there too.
    let e = block_on(collect("claude", ["-p", "x"], with_stdin("a"), &Stop::new())).unwrap_err();
    assert_eq!(e.exit_code, Some(2));
    assert!(!e.killed);
    assert_eq!((e.stdout.as_str(), e.stderr.as_str()), ("said a", "warn"));
}

#[test]
fn collect_keeps_what_was_written_before_the_time_ran_out() {
    let host = FakeHost::new();
    host.now(0);
    host.on_spawn(|_, child| {
        Ok(Box::pin(async move {
            child.trap_term();
            child.print("half").await;
            child.killed().await;
            child.print(" and the end").await;
            143
        }))
    });
    let e = host
        .run_until(collect("claude", ["-p"], with_stdin("a"), &Stop::new()))
        .unwrap_err();
    assert!(e.killed);
    assert_eq!(e.stdout, "half and the end");
    assert_eq!(time::now(), 60_000);
    assert!(host.children()[0].is_killed());
}

#[test]
fn collect_is_stopped_from_outside() {
    let host = FakeHost::new();
    host.on_spawn(|_, child| {
        Ok(Box::pin(async move {
            child.print("half").await;
            sleep(secs(3600)).await;
            0
        }))
    });
    let stop = Stop::new();
    let inner = stop.clone();
    let run = host.start(async move { collect("claude", ["-p"], with_stdin("a"), &inner).await });
    host.advance(secs(10));
    assert!(!run.is_done());
    stop.stop();
    host.run_tasks();
    let e = run.take().unwrap().unwrap_err();
    assert!(e.killed);
    assert_eq!(e.stdout, "half");

    // Stopped before: nothing starts.
    let e = block_on(collect("claude", ["-p"], with_stdin("a"), &stop)).unwrap_err();
    assert!(e.killed);
    assert_eq!(host.spawns().len(), 1);
}

#[test]
fn collect_stops_what_writes_more_than_it_may() {
    let host = FakeHost::new();
    host.on_spawn(|call, child| {
        let to_stderr = call.args[0] == "stderr";
        Ok(Box::pin(async move {
            loop {
                if to_stderr {
                    child.eprint("0123456789").await;
                } else {
                    child.print("0123456789").await;
                }
            }
        }))
    });
    for stream in ["stdout", "stderr"] {
        let options = RunOptions {
            max_output: Some(25),
            ..with_stdin("")
        };
        let e = block_on(collect("claude", [stream], options, &Stop::new())).unwrap_err();
        assert!(e.killed);
        let kept = if stream == "stdout" { e.stdout } else { e.stderr };
        assert_eq!(kept, "0123456789012345678901234");
    }
}
