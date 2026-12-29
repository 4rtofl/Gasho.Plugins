// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The setting "templates", as it is read and saved.

use gasho_plugin_github_review::hub::templates::{Template, problem, read};
use serde_json::{Value, json};

fn of(name: &str, body: &str) -> Template {
    Template {
        name: name.into(),
        body: body.into(),
    }
}

#[test]
fn a_setting_with_what_is_not_a_template_says_so() {
    let text = |s: &str| read(Some(&Value::String(s.into())));
    let mixed = text(r#"[{"name":" A ","body":"x"},{"name":"","body":"y"},{"name":"B"},"z"]"#);
    assert_eq!(mixed.templates, [of("A", "x")]);
    assert!(mixed.problem.unwrap().contains("3 個は、使えないので出していません"));
    for raw in ["not json", r#"{"name":"A","body":"x"}"#] {
        let r = text(raw);
        assert!(r.templates.is_empty());
        assert!(r.problem.unwrap().contains("テンプレートを使えません"));
    }
    for none in [None, Some(&json!("")), Some(&Value::Null)] {
        assert_eq!(read(none), Default::default());
    }
}

#[test]
fn templates_without_a_name_or_a_text_of_the_same_name_or_too_long_cannot_be_saved() {
    let why = |list: &[Template]| problem(list).unwrap();
    assert_eq!(why(&[of(" ", "x")]), "名前の無いテンプレートがあります。");
    assert_eq!(why(&[of("A", "\n")]), "本文の無いテンプレートがあります。");
    assert_eq!(
        why(&[of("A", "x"), of(" A", "y")]),
        "同じ名前のテンプレートがあります。"
    );
    let long = "あ".repeat(4000);
    let many = [of("A", &long), of("B", &long), of("C", &long)];
    assert_eq!(why(&many), "テンプレートが長すぎます（JSON で 10,000 文字まで）。");
    assert_eq!(problem(&many[..2]), None);
    assert_eq!(problem(&[]), None);
}
