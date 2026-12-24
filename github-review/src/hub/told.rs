// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Which views there are, so that each is told what changed (`changed` of the hub part, which has no view itself).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

pub trait Told {
    /// "sessions", "machines", "settings", …
    fn changed(&self, what: &str);
}

gasho_plugin::part_static! {
    static VIEWS: RefCell<Vec<Weak<dyn Told>>> = RefCell::default();
}

/// `view` is told from now on, until it is dropped.
pub fn add<V: Told + 'static>(view: &Rc<V>) {
    let view: Weak<V> = Rc::downgrade(view);
    VIEWS.with(|v| v.borrow_mut().push(view));
}

pub fn tell(what: &str) {
    let all: Vec<Rc<dyn Told>> = VIEWS.with(|v| {
        let mut v = v.borrow_mut();
        v.retain(|view| view.strong_count() > 0);
        v.iter().filter_map(Weak::upgrade).collect()
    });
    for view in all {
        view.changed(what);
    }
}
