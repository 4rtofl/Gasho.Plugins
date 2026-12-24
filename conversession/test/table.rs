// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What only reads or makes a text gives what it gave in TypeScript: the arguments of the CLIs, what they say, why they
//! failed, the prompts and what is told of a meeting (test/fixtures/table.json, recorded from the TypeScript).

use std::fs;

use gasho_plugin::ExecError;
use gasho_plugin_conversession::cli::{self, Failure, FailureKind, Outcome};
use gasho_plugin_conversession::types::{
    Agent, Meeting, ModelConfig, Participant, PendingResearch, Snapshot, Summary, display_names,
};
use gasho_plugin_conversession::{agy, codex_models, engine, prompts};
use serde_json::{Map, Value, json};

fn kind(k: FailureKind) -> &'static str {
    match k {
        FailureKind::CommandViolation => "command_violation",
        FailureKind::Auth => "auth",
        FailureKind::Quota => "quota",
        FailureKind::Timeout => "timeout",
        FailureKind::Error => "error",
    }
}

fn failure(f: Failure) -> Value {
    json!({ "ok": false, "kind": kind(f.kind), "reason": f.reason })
}

fn outcome(o: Outcome) -> Value {
    o.map_or_else(failure, |text| json!({ "ok": true, "text": text }))
}

/// `pairs` but for those that are null: what TypeScript leaves out.
fn without_null(pairs: Value, may_be_missing: &[&str]) -> Value {
    let Value::Object(pairs) = pairs else { return pairs };
    let left = pairs
        .into_iter()
        .filter(|(k, v)| !(v.is_null() && may_be_missing.contains(&k.as_str())));
    Value::Object(left.collect::<Map<_, _>>())
}

/// How gasho-daemon tells of a command that ended so.
fn exec_error(command: &str, end: &Value) -> ExecError {
    let text = |key: &str| end[key].as_str().unwrap_or_default().to_owned();
    let mut e = match (&end["notFound"], &end["killed"], end["exitCode"].as_i64()) {
        (Value::Bool(true), ..) => ExecError::not_found(command),
        (_, Value::Bool(true), _) => ExecError::killed(command),
        (.., Some(code)) => ExecError::exited(i32::try_from(code).unwrap(), "", ""),
        _ => ExecError {
            message: format!("{command} が失敗しました（シグナル 9）。"),
            ..ExecError::killed(command)
        },
    };
    (e.stdout, e.stderr) = (text("stdout"), text("stderr"));
    e
}

fn agent(name: &Value) -> Agent {
    serde_json::from_value(name.clone()).unwrap()
}

fn answer(function: &str, args: &[Value], meeting: Option<&Meeting>) -> Value {
    let text = |n: usize| args[n].as_str().unwrap();
    let int = |n: usize| args[n].as_i64().unwrap();
    let count = |n: usize| usize::try_from(int(n)).unwrap();
    let m = || meeting.unwrap();
    let participant = |n: usize| m().participant(text(n)).unwrap();
    let those = |n: usize| -> Vec<Participant> {
        let ids: Vec<&str> = args[n].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        m().participants
            .iter()
            .filter(|p| ids.contains(&p.id.as_str()))
            .cloned()
            .collect()
    };
    let config = |of: fn(&str, &str, bool) -> Vec<String>| {
        json!(of(
            args[0]["model"].as_str().unwrap(),
            args[0]["effort"].as_str().unwrap(),
            args[1] == true
        ))
    };
    match function {
        "claudeArgs" => config(cli::claude_args),
        "codexArgs" => config(cli::codex_args),
        "classifyErrorMessage" => json!(kind(cli::classify(text(0)))),
        "shortReason" => json!(cli::short_reason(text(0), text(1))),
        "parseClaudeOutput" => outcome(cli::parse_claude(text(0))),
        "parseCodexOutput" => outcome(cli::parse_codex(text(0), args[1] == true)),
        "failedRun" => {
            let e = exec_error(text(0), &args[3]);
            failure(cli::failed_run(
                agent(&args[0]),
                args[1] == true,
                u32::try_from(int(2)).unwrap(),
                &e,
            ))
        }
        "parseTurnJson" => json!(cli::parse_turn(text(0)).map(|t| {
            let turn = json!({
                "speech": t.speech, "monologue": t.monologue, "research": t.research, "sources": t.sources,
            });
            without_null(turn, &["sources"])
        })),
        "parseRouterJson" => {
            json!(cli::parse_router(text(0)).map(|(next, prompt)| json!({ "next": next, "prompt": prompt })))
        }
        "parseOpeningRewriteJson" => json!(
            cli::parse_opening_rewrite(text(0), count(1))
                .map(|(rewrite, prompts)| json!({ "rewrite": rewrite, "prompts": prompts }))
        ),
        "parseResearchJson" => {
            let r = cli::parse_research(text(0));
            json!({ "found": r.found, "summary": r.summary, "sources": r.sources })
        }
        "assignDisplayNames" => {
            let configs = args[0].as_array().unwrap().iter().map(|c| ModelConfig {
                model: c["model"].as_str().unwrap().into(),
                model_label: c["modelLabel"].as_str().unwrap().into(),
                ..ModelConfig::default()
            });
            json!(display_names(&configs.collect::<Vec<_>>()))
        }
        "phaseOf" => json!(m().phase(int(1))),
        "remainingMs" => json!(m().remaining_ms(int(1))),
        "summaryOf" => json!(Summary::from(m())),
        "snapshotOf" => json!(Snapshot::new(m(), int(1), int(2))),
        "buildRouterPrompt" => json!(prompts::router(m(), &those(1), int(2))),
        "buildMinutesPrompt" => json!(prompts::minutes(m())),
        "buildOpeningTurnPrompt" => json!(prompts::opening_turn(m(), participant(1), text(2))),
        "buildDiscussionTurnPrompt" => {
            let given = &args[3];
            let research: Option<PendingResearch> = serde_json::from_value(given["pendingResearch"].clone()).unwrap();
            let options = prompts::TurnOptions {
                router_prompt: given["routerPrompt"].as_str(),
                pending_research: research.as_ref(),
                is_closing: given["isClosing"] == true,
                can_research: given["canResearch"] == true,
            };
            json!(prompts::discussion_turn(m(), participant(1), int(2), &options))
        }
        "buildOpeningRewritePrompt" => json!(prompts::opening_rewrite(text(0), count(1))),
        "buildResearchPrompt" => json!(prompts::research(text(0), text(1), text(2))),
        "detectMentionedParticipant" => json!(engine::mentioned(m(), &those(1)).map(|p| &p.id)),
        "parseAgyModelsOutput" => json!(agy::parse_models(text(0))),
        "parseAppServerModels" => {
            let (models, next) = codex_models::parse_page(&args[0]);
            without_null(json!({ "models": models, "nextCursor": next }), &["nextCursor"])
        }
        _ => panic!("{function} is not known here"),
    }
}

/// The rows whose function is one of `functions`, and how many these are.
fn check(functions: &[&str]) {
    let text = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/test/fixtures/table.json")).unwrap();
    let table: Value = serde_json::from_str(&text).unwrap();
    let meetings: Vec<Meeting> = serde_json::from_value(table["meetings"].clone()).unwrap();
    for name in functions {
        let rows = table["rows"].as_array().unwrap().iter().filter(|r| r["fn"] == *name);
        let mut told = 0;
        for row in rows {
            let args = row["args"].as_array().unwrap();
            let meeting = args.first().and_then(|a| a["meeting"].as_u64());
            let meeting = meeting.map(|n| &meetings[usize::try_from(n).unwrap()]);
            assert_eq!(answer(name, args, meeting), row["out"], "{name} of {}", row["args"]);
            told += 1;
        }
        assert!(told > 0, "no row of {name}");
    }
}

#[test]
fn the_clis_get_the_same_arguments() {
    check(&["claudeArgs", "codexArgs"]);
}

#[test]
fn what_the_clis_say_is_read_the_same_way() {
    check(&["parseClaudeOutput", "parseCodexOutput"]);
}

#[test]
fn a_run_that_failed_is_told_the_same_way() {
    check(&["classifyErrorMessage", "shortReason", "failedRun"]);
}

#[test]
fn a_cli_that_cannot_start_is_told_with_the_code_of_the_system() {
    let e = ExecError {
        message: "claude を動かせませんでした：Permission denied (os error 13)".into(),
        killed: false,
        ..ExecError::killed("claude")
    };
    let f = cli::failed_run(Agent::Claude, false, 60_000, &e);
    assert_eq!(f, Failure::error("発言の生成に失敗しました（EACCES）"));
}

#[test]
fn what_the_ais_answer_is_read_the_same_way() {
    check(&[
        "parseTurnJson",
        "parseRouterJson",
        "parseOpeningRewriteJson",
        "parseResearchJson",
    ]);
}

#[test]
fn the_ais_get_the_same_prompts() {
    check(&[
        "buildRouterPrompt",
        "buildMinutesPrompt",
        "buildOpeningTurnPrompt",
        "buildDiscussionTurnPrompt",
        "buildOpeningRewritePrompt",
        "buildResearchPrompt",
    ]);
}

#[test]
fn a_meeting_is_told_the_same_way() {
    check(&[
        "phaseOf",
        "remainingMs",
        "summaryOf",
        "snapshotOf",
        "assignDisplayNames",
    ]);
}

#[test]
fn a_name_that_was_called_is_found_the_same_way() {
    check(&["detectMentionedParticipant"]);
}

#[test]
fn the_models_are_read_the_same_way() {
    check(&["parseAgyModelsOutput", "parseAppServerModels"]);
}
