// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! When something was, as Gasho says it everywhere: "たった今", "3 分前", "昨日", "3 日前".

use gasho_plugin::js;

const DAY_MS: i64 = 86_400_000;

/// `at` as seen at `now` (both in milliseconds since 1970) by a person whose clock is `utc_offset` minutes ahead of UTC.
pub fn relative(at: i64, now: i64, utc_offset: i32) -> String {
    let seconds = (at - now) as f64 / 1000.0;
    let ago = seconds.abs();
    if ago < 45.0 {
        return "たった今".into();
    }
    // As JavaScript rounds: a half goes up.
    let rounded = |unit: f64| (seconds / unit + 0.5).floor() as i64;
    if ago < 3600.0 {
        return with_unit(rounded(60.0), "分");
    }
    if ago < 86_400.0 {
        return with_unit(rounded(3600.0), "時間");
    }
    // In days, the dates of the calendar: "昨日" is yesterday's date, whatever the hour.
    let date = |ms: i64| (ms + i64::from(utc_offset) * 60_000).div_euclid(DAY_MS);
    match date(at) - date(now) {
        -2 => "一昨日".into(),
        -1 => "昨日".into(),
        0 => "今日".into(),
        1 => "明日".into(),
        2 => "明後日".into(),
        days => with_unit(days, "日"),
    }
}

fn with_unit(n: i64, unit: &str) -> String {
    let side = if n > 0 { "後" } else { "前" };
    format!("{} {unit}{side}", grouped(n.unsigned_abs()))
}

/// 1234 as "1,234".
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "totosuki が 3 日前に開いた", "totosuki が 昨日開いた": who opened a pull request, and when (ISO 8601).
pub fn opened(author: Option<&str>, created_at: Option<&str>, now: i64, utc_offset: i32) -> String {
    let when = created_at.and_then(js::time).map(|at| relative(at, now, utc_offset));
    // "3 日前" and "5 分後", but also "昨日" and "たった今", which take no に.
    let opened = match when {
        Some(when) if when.ends_with(['前', '後']) => format!("{when}に開いた"),
        Some(when) => format!("{when}開いた"),
        None => "開いた".into(),
    };
    match author {
        Some(author) => format!("{author} が {opened}"),
        None => opened,
    }
}
