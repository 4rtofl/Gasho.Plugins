// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Which views there are, so that each is told what changed (`changed` of the hub part, which has no view itself), and
//! which of them shows a notice of the work that goes on without a view.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use gasho_plugin::view::{Notice, Screen};

/// A view that shows the notices of what the pull requests' buttons do, and takes the presses of theirs.
#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub instance: String,
    /// The review page, not a panel beside it.
    pub is_page: bool,
}

pub trait Told {
    /// "sessions", "machines", "settings", …
    fn changed(&self, what: &str);

    fn board(&self) -> Option<Board> {
        None
    }
}

gasho_plugin::part_static! {
    static VIEWS: RefCell<Vec<Weak<dyn Told>>> = RefCell::default();
}

/// `view` is told from now on, until it is dropped.
pub fn add<V: Told + 'static>(view: &Rc<V>) {
    let view: Weak<V> = Rc::downgrade(view);
    VIEWS.with(|v| v.borrow_mut().push(view));
}

fn all() -> Vec<Rc<dyn Told>> {
    VIEWS.with(|v| {
        let mut v = v.borrow_mut();
        v.retain(|view| view.strong_count() > 0);
        v.iter().filter_map(Weak::upgrade).collect()
    })
}

pub fn tell(what: &str) {
    for view in all() {
        view.changed(what);
    }
}

/// The views that show notices now, the one opened first first.
fn boards() -> Vec<(Board, Screen)> {
    let screen = |b: Board| gasho_plugin::screen_of(&b.instance).map(|s| (b, s));
    all().iter().filter_map(|v| v.board()).filter_map(screen).collect()
}

/// Shows a notice in the view where the work was asked, or, once that is gone, in the one opened last.
pub fn notify(instance: &str, message: &str, notice: Notice) {
    let there = gasho_plugin::screen_of(instance);
    if let Some(screen) = there.or_else(|| boards().pop().map(|(_, s)| s)) {
        screen.notify(message, notice);
    }
}

/// Shows a notice on every review page: false when none is open.
pub fn notify_pages(message: &str, notice: &Notice) -> bool {
    show(message, notice, |b| b.is_page)
}

/// Shows a notice of what no view asked for: on every review page, or on the panels when no page is open (each is beside
/// a page, which would show it twice).
pub fn notify_all(message: &str, notice: &Notice) {
    if !notify_pages(message, notice) {
        show(message, notice, |_| true);
    }
}

fn show(message: &str, notice: &Notice, on: impl Fn(&Board) -> bool) -> bool {
    let screens: Vec<Screen> = boards().into_iter().filter(|(b, _)| on(b)).map(|(_, s)| s).collect();
    for screen in &screens {
        screen.notify(message, notice.clone());
    }
    !screens.is_empty()
}
