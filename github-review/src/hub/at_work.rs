// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The pull requests one of whose buttons is at work, whichever screen it was pressed on: their buttons are off on every
//! screen until it ends, and say meanwhile what is being done.

use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::hub::told;
use crate::hub::work::WORK;

gasho_plugin::part_static! {
    /// By address, what is being done now: empty while nothing is to be said of it (a question is asked, say).
    static HELD: RefCell<BTreeMap<String, String>> = RefCell::default();
}

/// What is done to a pull request, for as long as this is there.
pub struct Hold(String);

impl Hold {
    /// None when something is done to it already.
    pub fn take(url: &str) -> Option<Self> {
        let is_free = HELD.with(|h| {
            let mut h = h.borrow_mut();
            let is_free = !h.contains_key(url);
            if is_free {
                h.insert(url.to_owned(), String::new());
            }
            is_free
        });
        is_free.then(|| {
            told::tell(WORK);
            Self(url.to_owned())
        })
    }

    pub fn say(&self, text: impl Into<String>) {
        HELD.with(|h| h.borrow_mut().insert(self.0.clone(), text.into()));
        told::tell(WORK);
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        HELD.with(|h| h.borrow_mut().remove(&self.0));
        told::tell(WORK);
    }
}

/// What is being done to a pull request by its buttons; none when they can be pressed.
pub fn doing(url: &str) -> Option<String> {
    HELD.with(|h| h.borrow().get(url).cloned())
}
