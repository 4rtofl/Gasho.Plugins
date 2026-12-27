// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The hands that are up from the pages. The daemon part is told of each again and again until it is let go of: it lowers
//! one it hears nothing of for 30 seconds.
//!
//! Gasho keeps a page whose app is gone (loaded again, a phone's tab thrown away) for some minutes, only not seen any
//! more. Its hand must not stop a meeting that the person goes on with on another page, while that of a page behind
//! another tab stays up, for what is still being written there.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gasho_plugin::PluginError;
use gasho_plugin::tasks::Stop;
use gasho_plugin::time::{now, sleep};
use serde_json::json;

use super::meetings::MeetingRef;
use super::room::{Told, take, tell, told_of};
use super::servers;
use crate::types::HandSource;

/// How often the daemon part is told that a hand is still up.
const EVERY: Duration = Duration::from_secs(10);
/// How long a hand is not told of after something was done on another page: Gasho finds out within 10 seconds that a page
/// is gone.
const GRACE: Duration = Duration::from_secs(15);

gasho_plugin::part_static! {
    /// The pages that show a meeting.
    static SEATS: RefCell<Vec<Rc<Seat>>> = RefCell::default();
    /// Counts what the persons do, for its order.
    static STEPS: Cell<u64> = Cell::new(0);
}

fn step() -> u64 {
    STEPS.with(|s| s.replace(s.get() + 1) + 1)
}

/// The place of a page in a meeting, for as long as it shows it.
pub struct Seat {
    at: MeetingRef,
    hand: RefCell<Option<Hand>>,
    is_seen: Cell<bool>,
    /// When the person last came to the meeting here, or did something in it.
    used: Cell<u64>,
    /// When the person last did something in it here, in the time of the clock.
    acted: Cell<Option<u64>>,
    /// What was written here had its hand up, which went for another page.
    gave_way: Cell<bool>,
}

struct Hand {
    source: HandSource,
    /// When it went up, or something was written with it up.
    raised: u64,
    over: Stop,
}

impl Drop for Hand {
    fn drop(&mut self) {
        self.over.stop();
    }
}

/// A page's own [`Seat`]: its hand goes with it.
pub struct Seated(Rc<Seat>);

impl Drop for Seated {
    fn drop(&mut self) {
        self.lower();
        SEATS.with(|s| s.borrow_mut().retain(|o| !Rc::ptr_eq(o, &self.0)));
    }
}

impl Seated {
    pub fn new(at: MeetingRef) -> Self {
        let seat = Rc::new(Seat {
            at,
            hand: RefCell::default(),
            is_seen: Cell::new(false),
            used: Cell::new(0),
            acted: Cell::new(None),
            gave_way: Cell::new(false),
        });
        SEATS.with(|s| s.borrow_mut().push(seat.clone()));
        Self(seat)
    }

    /// Whether the person can see the page now. True when a hand that gave way is to go up again: the page is seen again.
    pub fn sees(&self, is_seen: bool) -> bool {
        let was_seen = self.0.is_seen.replace(is_seen);
        if is_seen && !was_seen {
            self.uses();
            return self.0.gave_way.replace(false);
        }
        if was_seen && !is_seen {
            give_way(&self.0.at);
        }
        false
    }

    /// The person does something in the meeting on this page.
    pub fn acts(&self) {
        self.0.acted.set(Some(now()));
        self.uses();
    }

    /// The person goes on with the meeting on this page.
    fn uses(&self) {
        self.0.used.set(step());
        give_way(&self.0.at);
    }

    pub fn is_up(&self) -> bool {
        self.0.hand.borrow().is_some()
    }

    /// The hand is up from now on, or still.
    pub fn raise(&self, source: HandSource) {
        self.0.gave_way.set(false);
        if let Some(hand) = &mut *self.0.hand.borrow_mut() {
            hand.raised = step();
            return;
        }
        let over = Stop::new();
        gasho_plugin::spawn(keep_up(self.0.clone(), source, over.clone()));
        self.0.hand.replace(Some(Hand {
            source,
            raised: step(),
            over,
        }));
    }

    /// Lets go of the hand, and says what had raised it. The daemon part is not told.
    pub fn lower(&self) -> Option<HandSource> {
        self.0.hand.take().map(|h| h.source)
    }

    /// Lets go of the hand that writing raised.
    pub fn lower_written(&self) {
        self.0.hand.borrow_mut().take_if(|h| h.source == HandSource::Typing);
    }
}

/// Lowers the hands of the pages of this meeting that nobody sees, once the person went on with it on another one.
fn give_way(at: &MeetingRef) {
    let seats = SEATS.with(|s| s.borrow().clone());
    let of_it = || seats.iter().filter(|s| s.at == *at);
    let mut lowered = None;
    for seat in of_it().filter(|s| !s.is_seen.get()) {
        let went_on = |raised: u64| of_it().any(|o| !Rc::ptr_eq(o, seat) && o.used.get() > raised);
        if let Some(hand) = seat.hand.borrow_mut().take_if(|h| went_on(h.raised)) {
            seat.gave_way.set(hand.source == HandSource::Typing);
            lowered = Some(hand.source);
        }
    }
    let Some(source) = lowered.filter(|_| of_it().all(|s| s.hand.borrow().is_none())) else {
        return;
    };
    let at = at.clone();
    gasho_plugin::spawn(async move {
        if told_of(&at).is_some_and(|m| m.goes_on())
            && let Ok(told) = tell_hand(&at, false, source, None).await
        {
            take(&at, told);
        }
    });
}

/// The person has just done something in the meeting on another page, and may have left this one for good.
fn may_be_gone(seat: &Rc<Seat>) -> bool {
    let raised = seat.hand.borrow().as_ref().map_or(0, |h| h.raised);
    let since = now().saturating_sub(GRACE.as_millis() as u64);
    let has_acted = |o: &Rc<Seat>| o.used.get() > raised && o.acted.get().is_some_and(|t| t > since);
    SEATS.with(|s| {
        let seats = s.borrow();
        let mut others = seats.iter().filter(|o| o.at == seat.at && !Rc::ptr_eq(o, seat));
        others.any(has_acted)
    })
}

async fn keep_up(seat: Rc<Seat>, source: HandSource, over: Stop) {
    let at = &seat.at;
    while over.unless_stopped(sleep(EVERY)).await.is_some() {
        if may_be_gone(&seat) {
            continue;
        }
        let is_online = servers::all().iter().any(|s| s.machine.id == at.machine && s.online);
        if is_online && told_of(at).is_some_and(|m| m.goes_on()) {
            // One that fails is told again.
            let _ = over.unless_stopped(tell_hand(at, true, source, None)).await;
        }
    }
}

pub async fn tell_hand(
    at: &MeetingRef,
    raised: bool,
    source: HandSource,
    summary: Option<&str>,
) -> Result<Told, PluginError> {
    let params = json!({ "id": at.id, "raised": raised, "source": source });
    tell(at, "handRaise", params, summary).await
}
