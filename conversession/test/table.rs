// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What only reads or makes a text gives what it gave in TypeScript: the arguments of the CLIs, what they say, why they
//! failed and what is told of a meeting (test/fixtures/table.json, recorded from the TypeScript; the prompts, since
//! 1.1.2, from here).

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
        "parseOpeningOccasionJson" => {
            let (occasion, starts) = cli::parse_opening_occasion(text(0), count(1));
            let starts = starts.map(|starts| {
                let starts = starts.iter().map(|s| json!({ "start": s.text, "search": s.search }));
                starts.collect::<Vec<_>>()
            });
            json!({ "occasion": occasion, "starts": starts })
        }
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
        "buildRouterPrompt" => {
            let may = |n: usize| args.get(n) == Some(&json!(true));
            json!(prompts::router(m(), &those(1), int(2), may(3), may(4)))
        }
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
                ..prompts::TurnOptions::default()
            };
            json!(prompts::discussion_turn(m(), participant(1), int(2), &options))
        }
        "buildOpeningOccasionPrompt" => {
            let m = Meeting {
                topic: text(0).into(),
                ..Meeting::default()
            };
            json!(prompts::opening_occasion(&m, count(1)))
        }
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
        "parseOpeningOccasionJson",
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
        "buildOpeningOccasionPrompt",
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

#[test]
fn an_earlier_name_in_the_utterance_wins_over_a_longer_one_later() {
    let meeting: Meeting = serde_json::from_value(json!({
        "id": "00000000-0000-4000-8000-000000000001",
        "topic": "t",
        "participants": [
            { "id": "p1", "name": "Opus" },
            { "id": "p2", "name": "Opus 2" },
            { "id": "p3", "name": "GPT-5.4" },
        ],
        "entries": [
            { "seq": 1, "at": 1, "kind": "human", "text": "Opus はどう思う？ GPT-5.4 の案と比べて教えて" }
        ]
    }))
    .unwrap();
    assert_eq!(
        engine::mentioned(&meeting, &meeting.participants).map(|p| p.id.as_str()),
        Some("p1")
    );
    let only_others: Vec<Participant> = meeting.participants[1..].to_vec();
    assert_eq!(
        engine::mentioned(&meeting, &only_others).map(|p| p.id.as_str()),
        Some("p3")
    );

    let mut second = meeting.clone();
    second.entries[0] = serde_json::from_value(json!({
        "seq": 1, "at": 1, "kind": "human", "text": "Opus 2 はどう思う？ GPT-5.4 と Opus もあとで"
    }))
    .unwrap();
    assert_eq!(
        engine::mentioned(&second, &second.participants).map(|p| p.id.as_str()),
        Some("p2")
    );
}

#[test]
fn json_with_code_fences_inside_or_braces_in_prose_is_read() {
    let raw_with_fence =
        r#"{"speech": "例として ```rust\nfn main() {}\n``` があります", "monologue": null, "research": null}"#;
    assert_eq!(
        cli::parse_turn(raw_with_fence).and_then(|t| t.speech),
        Some("例として ```rust\nfn main() {}\n``` があります".into())
    );

    let fenced_with_inner =
        "```json\n{\"speech\": \"コマンド ```cargo test``` を流す\", \"monologue\": null, \"research\": null}\n```";
    assert_eq!(
        cli::parse_turn(fenced_with_inner).and_then(|t| t.speech),
        Some("コマンド ```cargo test``` を流す".into())
    );

    let prose_with_braces = r#"前提 {A, B} を置くと： {"speech": "賛成です", "monologue": null, "research": null}"#;
    assert_eq!(
        cli::parse_turn(prose_with_braces).and_then(|t| t.speech),
        Some("賛成です".into())
    );
}

#[test]
fn numbers_in_versions_decimals_or_ids_are_not_taken_for_401_or_429() {
    for transient in [
        "claude-code/2.1.401: stream closed",
        "codex 0.429.0 connection reset",
        "timed out after 1.429 s",
        "2026-12-25T16:42:04.401+09:00 socket hang up",
        "request req-429-abc failed",
    ] {
        assert_eq!(cli::classify(transient), FailureKind::Error, "{transient}");
    }
    assert_eq!(cli::classify("HTTP/2 401"), FailureKind::Auth);
    assert_eq!(cli::classify("status: 429"), FailureKind::Quota);
    assert_eq!(cli::classify("(429)"), FailureKind::Quota);
}

#[test]
fn codex_may_search_from_within_exec_and_do_nothing_else_there() {
    let within_exec = |kind: &str| {
        let lines = [
            json!({ "type": "item.started", "item": { "id": "item_1", "type": "tool_call", "tool": "exec" } }),
            json!({ "type": "item.completed", "item": { "id": "item_2", "type": kind } }),
            json!({ "type": "item.completed", "item": { "id": "item_1", "type": "tool_call", "tool": "exec" } }),
            json!({ "type": "item.completed", "item": { "id": "item_3", "type": "agent_message", "text": "ok" } }),
            json!({ "type": "turn.completed" }),
        ];
        lines.map(|l| l.to_string()).join("\n")
    };
    let left = |kind, web_search| match cli::parse_codex(&within_exec(kind), web_search) {
        Ok(text) => {
            assert_eq!(text, "ok");
            false
        }
        Err(f) => f.kind == FailureKind::CommandViolation,
    };
    assert!(!left("web_search", true));
    assert!(left("web_search", false));
    for kind in ["command_execution", "file_change", "mcp_tool_call"] {
        assert!(left(kind, true), "{kind}");
    }
}

#[test]
fn claude_structured_error_json_is_read() {
    let auth = r#"{"type":"error","error":{"type":"authentication_error","message":"Invalid API key"}}"#;
    assert_eq!(
        cli::parse_claude(auth),
        Err(Failure::new(FailureKind::Auth, "ログイン切れ"))
    );
    let overloaded = r#"{"type":"error","error":{"type":"overloaded_error","message":"529 Overloaded"}}"#;
    assert_eq!(cli::parse_claude(overloaded), Err(Failure::error("529 Overloaded")));
}

#[test]
fn a_very_long_log_keeps_opening_human_and_recent_entries_within_the_limit() {
    let mut entries = vec![
        json!({ "seq": 1, "at": 1, "kind": "ai", "participantId": "p1", "stage": "opening", "speech": "OPENING_STANCE_1", "monologue": null }),
        json!({ "seq": 2, "at": 2, "kind": "ai", "participantId": "p2", "stage": "opening", "speech": "OPENING_STANCE_2", "monologue": null }),
        json!({ "seq": 3, "at": 3, "kind": "human", "text": "HUMAN_CONSTRAINT_EARLY" }),
    ];
    for seq in 4..=260 {
        let filler = "議論の途中経過です。".repeat(80);
        entries.push(json!({
            "seq": seq,
            "at": seq,
            "kind": "ai",
            "participantId": if seq % 2 == 0 { "p1" } else { "p2" },
            "stage": "discussing",
            "speech": format!("TURN_MARKER_{seq} {filler}"),
            "monologue": null,
        }));
    }
    let meeting: Meeting = serde_json::from_value(json!({
        "id": "00000000-0000-4000-8000-000000000001",
        "topic": "長期の設計議論",
        "durationMinutes": 180,
        "maxTurns": 500,
        "participants": [
            { "id": "p1", "agent": "claude", "model": "opus", "modelLabel": "Opus", "effort": "medium", "name": "Opus" },
            { "id": "p2", "agent": "codex", "model": "gpt-5.4", "modelLabel": "GPT-5.4", "effort": "medium", "name": "GPT-5.4" },
        ],
        "entries": entries,
    }))
    .unwrap();
    let p1 = meeting.participant("p1").unwrap();
    let turn_prompt = prompts::discussion_turn(&meeting, p1, 60_000, &prompts::TurnOptions::default());
    let router_prompt = prompts::router(&meeting, &meeting.participants, 60_000, false, false);
    let minutes_prompt = prompts::minutes(&meeting);
    for prompt in [&turn_prompt, &router_prompt, &minutes_prompt] {
        assert!(prompt.chars().count() < 130_000, "len={}", prompt.chars().count());
        assert!(prompt.contains("OPENING_STANCE_1"));
        assert!(prompt.contains("OPENING_STANCE_2"));
        assert!(prompt.contains("HUMAN_CONSTRAINT_EARLY"));
        assert!(prompt.contains("TURN_MARKER_260 "));
        assert!(!prompt.contains("TURN_MARKER_10 "));
        assert!(prompt.contains("省略"));
    }
}

#[test]
fn a_meeting_nears_its_end_with_its_time_or_with_its_turns() {
    let phase = |turns: i64, elapsed_ms: i64| {
        let m: Meeting = serde_json::from_value(json!({
            "id": "00000000-0000-4000-8000-000000000001", "topic": "t", "participants": [], "entries": [],
            "durationMinutes": 10, "elapsedMs": elapsed_ms, "maxTurns": 20, "aiTurnCount": turns,
        }))
        .unwrap();
        json!(m.phase(0))
    };
    assert_eq!([phase(6, 0), phase(7, 0), phase(16, 0)], ["early", "mid", "late"]);
    assert_eq!([phase(1, 300_000), phase(1, 480_000)], ["mid", "late"]);
}
