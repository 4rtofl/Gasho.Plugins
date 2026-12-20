// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The method meaning of the daemon part (daemon.wasm) on the SDK's fake host: as the daemon.js of plugin API 1 does
// (test/explain.test.ts), it runs Claude Code once with the model of the settings, and gives it the word in as much of
// the text around it as the setting contextChars says.

use gasho_plugin::daemon::process::Output;
use gasho_plugin::daemon::{Call, DaemonPlugin};
use gasho_plugin::testing::{FakeHost, RunCall, block_on};
use gasho_plugin::{ExecError, PluginError};
use gasho_plugin_word_meaning::WordMeaning;
use gasho_plugin_word_meaning::explain::{
    CONTEXT_DEFAULT, CONTEXT_MAX, MAX_WORD, MEANING_CHARS, args_of, around_of, context_chars_of,
};
use serde_json::{Value, json};

fn answer(result: &str) -> String {
    json!({ "type": "result", "subtype": "success", "is_error": false, "result": result }).to_string()
}

fn failed(result: &str) -> String {
    json!({ "type": "result", "subtype": "success", "is_error": true, "result": result }).to_string()
}

fn ok(stdout: String) -> Result<Output, ExecError> {
    Ok(Output {
        stdout,
        stderr: String::new(),
    })
}

fn prompt_in(args: &[String]) -> &str {
    &args[args.iter().position(|a| a == "-p").unwrap() + 1]
}

fn passage_in(args: &[String]) -> String {
    let p = prompt_in(args);
    let start = p.find("<passage>\n").unwrap() + "<passage>\n".len();
    let end = p.find("\n</passage>").unwrap();
    p[start..end].to_owned()
}

fn after<'a>(args: &'a [String], flag: &str) -> &'a str {
    &args[args.iter().position(|a| a == flag).unwrap() + 1]
}

fn meaning(params: Value) -> Result<Value, PluginError> {
    block_on(WordMeaning::call("meaning".into(), params.to_string(), Call::default()))
        .map(|out| serde_json::from_str(&out).unwrap())
}

#[test]
fn meaning_runs_claude_once_with_the_model_and_the_text_around_the_word_that_the_settings_say() {
    let host = FakeHost::new();
    host.settings(json!({ "model": "sonnet", "contextChars": 14 }))
        .on_run(|_| ok(answer("  同じ処理を何度しても\n結果が変わらないこと。 ")));
    let params =
        json!({ "word": "冪等", "before": "これは前の文です。この処理は", "after": "なので、二度呼んでも同じです。" });

    assert_eq!(
        meaning(params.clone()).unwrap(),
        json!({ "meaning": "同じ処理を何度しても 結果が変わらないこと。" })
    );
    let runs = host.runs();
    assert_eq!(runs.len(), 1, "Claude Code runs once");
    let RunCall { command, args, options } = &runs[0];
    assert_eq!(command, "claude");
    assert_eq!(
        options.cwd.as_deref(),
        Some(host.data_dir().as_str()),
        "in the plugin's own folder"
    );
    assert_eq!(after(args, "--model"), "sonnet");
    // 14 characters with the word, and "…" where the text was cut.
    assert_eq!(passage_in(args), "…。この処理は<selected>冪等</selected>なので、二度…");
    assert!(prompt_in(args).contains("what \"冪等\" means"));

    // The settings are read at each call: they change while the daemon part runs.
    host.settings(json!({ "contextChars": 1000 }));
    meaning(params).unwrap();
    let runs = host.runs();
    assert_eq!(
        passage_in(&runs[1].args),
        "これは前の文です。この処理は<selected>冪等</selected>なので、二度呼んでも同じです。"
    );
    assert_eq!(after(&runs[1].args, "--model"), "haiku");
}

#[test]
fn gives_the_word_half_of_the_rest_before_it_and_half_after_and_the_other_side_what_one_side_lacks() {
    let a = "a".repeat(1000);
    let b = "b".repeat(1000);
    assert_eq!(around_of(&a, "word", &b, 14), ("aaaaa".into(), "bbbbb".into()));
    assert_eq!(around_of("aa", "word", &b, 14), ("aa".into(), "bbbbbbbb".into()));
    assert_eq!(around_of(&a, "word", "bb", 14), ("aaaaaaaa".into(), "bb".into()));
    assert_eq!(around_of("aa", "word", "bb", 14), ("aa".into(), "bb".into()));
    // Fewer characters than the word: the word alone.
    assert_eq!(around_of(&a, "word", &b, 0), (String::new(), String::new()));
}

#[test]
fn counts_characters_as_javascript_does_and_does_not_cut_an_emojis_surrogate_pair_in_two() {
    // "😀" is two of JavaScript's characters (UTF-16), as gasho-plugin.json's contextChars counts them.
    assert_eq!(around_of("x😀ab", "w", "cd😀y", 6), ("ab".into(), "cd".into()));
    assert_eq!(around_of("😀ab", "w", "", 4), ("ab".into(), String::new()));
}

#[test]
fn the_setting_context_chars_is_a_whole_number_in_its_range_its_default_when_not_a_number() {
    assert_eq!(context_chars_of(None), CONTEXT_DEFAULT);
    assert_eq!(context_chars_of(Some(&json!("600"))), CONTEXT_DEFAULT);
    assert_eq!(context_chars_of(Some(&json!(250.4))), 250);
    assert_eq!(context_chars_of(Some(&json!(-1))), 0);
    assert_eq!(context_chars_of(Some(&json!(1e9))), CONTEXT_MAX);
}

#[test]
fn runs_claude_code_without_tools_hooks_or_a_saved_session_with_a_system_prompt_of_its_own() {
    let args = args_of("p", "haiku");
    for a in [
        "--tools",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-session-persistence",
        "--system-prompt",
    ] {
        assert!(args.iter().any(|x| x == a), "{a}");
    }
    assert_eq!(after(&args, "--tools"), "");
    assert_eq!(after(&args, "--effort"), "low");
    assert_eq!(after(&args, "--output-format"), "json");
    assert!(after(&args, "--settings").contains("\"disableAllHooks\":true"));
}

#[test]
fn meaning_takes_only_a_word_and_the_text_around_it_up_to_the_most_the_setting_can_ask_for() {
    let _host = FakeHost::new();
    let wrong_word = PluginError::user("選んだ語が正しくありません。");
    let wrong_text = PluginError::user("語の前後の文が正しくありません。");
    assert_eq!(
        meaning(json!({ "word": "x".repeat(MAX_WORD + 1), "before": "", "after": "" })),
        Err(wrong_word.clone())
    );
    assert_eq!(
        meaning(json!({ "word": "一行目\n二行目", "before": "", "after": "" })),
        Err(wrong_word.clone())
    );
    assert_eq!(
        meaning(json!({ "word": " ", "before": "", "after": "" })),
        Err(wrong_word)
    );
    assert_eq!(meaning(json!({ "word": "語" })), Err(wrong_text.clone()));
    assert_eq!(
        meaning(json!({ "word": "語", "before": "", "after": "x".repeat(CONTEXT_MAX + 1) })),
        Err(wrong_text)
    );
}

#[test]
fn meaning_says_why_there_is_no_meaning_and_cuts_a_long_one() {
    let host = FakeHost::new();
    let params = json!({ "word": "語", "before": "", "after": "" });
    let with = |out: Result<Output, ExecError>| {
        host.on_run(move |_| out.clone());
        meaning(params.clone())
    };
    let user = |m: &str| Err(PluginError::user(m));
    assert_eq!(
        with(Err(ExecError::killed("claude"))),
        user("意味を、時間内に調べられませんでした。")
    );
    assert_eq!(
        with(Err(ExecError::not_found("claude"))),
        user("Claude Code が見つかりません（gasho-daemon の GASHO_CLAUDE_BIN）。")
    );
    assert_eq!(
        with(Err(ExecError::exited(1, "", "Invalid API key\nmore"))),
        user("意味を調べられませんでした（Invalid API key）。")
    );
    // As Claude Code fails when it is not logged in: exit 1, why in the JSON on stdout, nothing on stderr.
    assert_eq!(
        with(Err(ExecError::exited(
            1,
            failed("Not logged in · Please run /login"),
            ""
        ))),
        user("このマシンの Claude Code にログインしてから、もう一度調べてください（claude を開いて /login）。"),
    );
    assert_eq!(
        with(ok(failed("Credit balance is too low"))),
        user("意味を調べられませんでした（Credit balance is too low）。")
    );
    assert_eq!(with(ok(answer(" "))), user("Claude Code が意味を答えませんでした。"));
    assert_eq!(
        with(ok("not json".into())),
        user("Claude Code の答えを読めませんでした。")
    );
    assert_eq!(
        with(ok(answer(&"あ".repeat(MEANING_CHARS + 10)))),
        Ok(json!({ "meaning": format!("{}…", "あ".repeat(MEANING_CHARS)) }))
    );
}

#[test]
fn a_method_it_does_not_have_is_an_error() {
    let _host = FakeHost::new();
    let out = block_on(WordMeaning::call("other".into(), "{}".into(), Call::default()));
    assert!(matches!(out, Err(PluginError::Internal(_))));
}
