// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Copies of the images pasted on GitHub (https://github.com/user-attachments/assets/<uuid>) that GitHub shows only to
//! people signed in, as `data:` URLs for a screen's Markdown, which loads images without GitHub's cookies: the method
//! `images` of github-review and github-implement. gasho-daemon reads them and keeps them for a while
//! ([`github::read_attachment`]; the permission "github.read").

use std::collections::HashSet;

use serde_json::{Map, Value};

use super::github;
use super::host::{self, LogLevel};
use crate::error::PluginError;
use crate::tasks::map_concurrent;

const ADDRESS: &str = "https://github.com/user-attachments/assets/";
/// At most this much of copies in one answer, in characters: the Gasho server passes a message of 16 MB at most.
const ANSWER_CHARS: usize = 12 * 1024 * 1024;
const ASKED_MAX: usize = 50;
const AT_ONCE: usize = 4;

/// `{ url: "data:…" }` for the addresses `urls` (a list of texts) of images pasted on GitHub that GitHub shows only to
/// people signed in. Those that anyone can read, that could not be read, that are no images or too large, and those past
/// the answer's size are left out: the screen loads them from their addresses.
pub async fn copies(urls: &Value) -> Result<Value, PluginError> {
    let Value::Array(urls) = urls else {
        return Err(PluginError::user("画像の指定が正しくありません。"));
    };
    let mut seen = HashSet::new();
    let asked: Vec<(&str, String)> = urls
        .iter()
        .filter_map(|u| Some((u.as_str()?, address(u.as_str()?)?)))
        .filter(|(url, _)| seen.insert(*url))
        .take(ASKED_MAX)
        .collect();
    let read = map_concurrent(asked, AT_ONCE, |(url, address)| async move {
        match github::read_attachment(&address).await {
            Ok(image) => (url, image),
            Err(e) => {
                host::log(
                    LogLevel::Warn,
                    &format!("could not copy the image {url}: {}", e.message),
                );
                (url, None)
            }
        }
    })
    .await;
    let mut answer = Map::new();
    let mut chars = 0;
    for (url, image) in read {
        let Some(image) = image else { continue };
        let copy = format!("data:{};base64,{}", image.media_type, base64(&image.data));
        if chars + copy.len() <= ANSWER_CHARS {
            chars += copy.len();
            answer.insert(url.into(), copy.into());
        }
    }
    Ok(answer.into())
}

/// The address of an image pasted on GitHub as gasho-daemon takes it, from one in any case.
fn address(url: &str) -> Option<String> {
    let (start, id) = url.split_at_checked(ADDRESS.len())?;
    let mut parts = id.split('-');
    let right = [8, 4, 4, 4, 12].iter().all(|len| {
        let hex = |p: &str| p.len() == *len && p.bytes().all(|b| b.is_ascii_hexdigit());
        parts.next().is_some_and(hex)
    });
    (start.eq_ignore_ascii_case(ADDRESS) && right && parts.next().is_none()).then(|| format!("{ADDRESS}{id}"))
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let at = |i: usize| u32::from(three.get(i).copied().unwrap_or(0));
        let n = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            // One byte takes two digits, and two take three.
            let digit = DIGITS[(n >> (18 - 6 * i)) as usize & 63];
            out.push(if i <= three.len() { char::from(digit) } else { '=' });
        }
    }
    out
}
