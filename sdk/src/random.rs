// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! What differs each time.

use crate::testing::current;

/// A new UUID (version 4), as crypto.randomUUID of JavaScript gives. On the fake host they are those of a row,
/// 00000000-0000-4000-8000-000000000001 first, as test/samples.ts gives them to the daemon parts in TypeScript.
pub fn random_uuid() -> String {
    match current() {
        Some(f) => f.next_uuid(),
        #[cfg(feature = "daemon")]
        None => uuid_of(crate::bindings::daemon::wasi::random::random::get_random_bytes(16)),
        #[cfg(feature = "hub")]
        None => uuid_of(crate::bindings::hub::wasi::random::random::get_random_bytes(16)),
        #[cfg(feature = "app")]
        None => uuid_of(crate::bindings::app::wasi::random::random::get_random_bytes(16)),
        #[cfg(not(any(feature = "daemon", feature = "hub", feature = "app")))]
        None => panic!("gasho-plugin: random_uuid needs a world: one of the features daemon, hub and app"),
    }
}

/// A UUID of version 4 of 16 random bytes, 0 for those not there.
#[cfg_attr(not(any(feature = "daemon", feature = "hub", feature = "app")), allow(dead_code))]
fn uuid_of(random: Vec<u8>) -> String {
    let mut b = random.into_iter().chain(std::iter::repeat(0));
    let mut n = u128::from_be_bytes(std::array::from_fn(|_| b.next().unwrap_or(0)));
    n = n & !(0xf << 76) | 4 << 76;
    n = n & !(0b11 << 62) | 0b10 << 62;
    let hex = format!("{n:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeHost;

    #[test]
    fn a_uuid_is_of_version_4_and_the_fake_host_counts() {
        assert_eq!(uuid_of(vec![0xff; 16]), "ffffffff-ffff-4fff-bfff-ffffffffffff");
        assert_eq!(uuid_of((1..=16).collect()), "01020304-0506-4708-890a-0b0c0d0e0f10");
        let _host = FakeHost::new();
        assert_eq!(random_uuid(), "00000000-0000-4000-8000-000000000001");
        assert_eq!(random_uuid(), "00000000-0000-4000-8000-000000000002");
        let _another = FakeHost::new();
        assert_eq!(random_uuid(), "00000000-0000-4000-8000-000000000001");
    }
}
