// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The copies of the images of GitHub that a screen is given (images::copies), on the fake host.
#![cfg(feature = "daemon")]

use std::time::Duration;

use gasho_plugin::daemon::github::Attachment;
use gasho_plugin::daemon::images;
use gasho_plugin::testing::{FakeHost, block_on};
use gasho_plugin::{ExecError, PluginError};
use serde_json::json;

const PUBLIC: &str = "https://github.com/user-attachments/assets/00000000-0000-4000-8000-000000000001";
const PRIVATE: &str = "https://github.com/user-attachments/assets/00000000-0000-4000-8000-000000000002";

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn the_images_not_for_anyone_are_copied_for_a_screen() {
    let host = FakeHost::new();
    host.on_read_attachment(|url| match url {
        PUBLIC => Ok(None),
        PRIVATE => Ok(Some(Attachment {
            media_type: "image/png".into(),
            data: vec![1, 2, 3, 0xff],
            src: "gasho-asset:machine-1/abc".into(),
        })),
        _ => Err(ExecError::exited(1, "", "it is a video")),
    });
    let of = |n: usize| format!("https://github.com/user-attachments/assets/00000000-0000-4000-8000-{n:012}");
    // The same address in other letters is another text to the screen, and one to GitHub.
    let shouted = PRIVATE.replace("https://github.com/user", "HTTPS://GitHub.com/User");
    let not_images = [
        "https://example.com/a.png".into(),
        format!("{PRIVATE}?x"),
        PRIVATE[..PRIVATE.len() - 1].into(),
    ];
    let urls = json!([
        PRIVATE,
        PUBLIC,
        of(3),
        not_images,
        not_images[0],
        not_images[1],
        not_images[2],
        5,
        PRIVATE,
        shouted
    ]);
    let copy = "data:image/png;base64,AQID/w==";
    assert_eq!(
        block_on(images::copies(&urls)).unwrap(),
        json!({ PRIVATE: copy, shouted: copy })
    );
    assert_eq!(host.attachments_read(), [PRIVATE, PUBLIC, &of(3), PRIVATE]);
    let log = &host.logs()[0].1;
    assert!(log.starts_with(&format!("could not copy the image {}", of(3))), "{log}");

    assert_eq!(block_on(images::copies(&json!([]))).unwrap(), json!({}));
    for no_list in [json!(null), json!({}), json!(PRIVATE)] {
        assert_eq!(
            block_on(images::copies(&no_list)),
            Err(PluginError::user("画像の指定が正しくありません。"))
        );
    }
}

#[test]
fn the_copies_of_one_answer_have_a_limit() {
    let host = FakeHost::new();
    // 8 MB is 11.2 million characters: a second does not fit, and a small one after it does.
    host.on_read_attachment(|url| {
        let len = if url.ends_with('3') { 1 } else { 8 << 20 };
        Ok(Some(Attachment {
            media_type: "image/gif".into(),
            data: vec![0; len],
            src: "gasho-asset:machine-1/abc".into(),
        }))
    });
    host.answers_after(secs(1));
    let of = |n: usize| format!("https://github.com/user-attachments/assets/00000000-0000-4000-8000-{n:012}");
    let urls = json!((1..=3).map(of).collect::<Vec<_>>());
    let copies = host.run_until(async move { images::copies(&urls).await }).unwrap();
    let kept: Vec<&String> = copies.as_object().unwrap().keys().collect();
    assert_eq!(kept, [&of(1), &of(3)]);
    assert_eq!(copies[of(3)], "data:image/gif;base64,AA==");

    // 50 at most, 4 at a time: 13 s, by an answer a second.
    let host = FakeHost::new();
    host.on_read_attachment(|_| Ok(None)).answers_after(secs(1));
    let began = gasho_plugin::time::now();
    let urls = json!((0..60).map(of).collect::<Vec<_>>());
    host.run_until(async move { images::copies(&urls).await }).unwrap();
    assert_eq!(host.attachments_read().len(), 50);
    assert_eq!(gasho_plugin::time::now() - began, 13_000);
}
