// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

use crate::prelude::*;
use crate::revlog::is_valid_scheduler_name;
use crate::revlog::RevlogEntry;
use crate::revlog::RevlogReviewKind;
use crate::scheduler::states::CardState;
use crate::scheduler::states::IntervalKind;

pub struct RevlogEntryPartial {
    interval: IntervalKind,
    last_interval: IntervalKind,
    ease_factor: f32,
    review_kind: RevlogReviewKind,
    /// Empty unless set by [Self::set_scheduler].
    scheduler: &'static str,
}

impl RevlogEntryPartial {
    pub(super) fn new(
        current: CardState,
        next: CardState,
        ease_factor: f32,
        secs_until_rollover: u32,
    ) -> Self {
        let next_interval = next.interval_kind().maybe_as_days(secs_until_rollover);
        let current_interval = current.interval_kind().maybe_as_days(secs_until_rollover);

        RevlogEntryPartial {
            interval: next_interval,
            last_interval: current_interval,
            ease_factor,
            review_kind: current.revlog_kind(),
            scheduler: "",
        }
    }

    pub(super) fn into_revlog_entry(
        self,
        usn: Usn,
        cid: CardId,
        button_chosen: u8,
        answered_at: TimestampMillis,
        taken_millis: u32,
    ) -> RevlogEntry {
        RevlogEntry {
            id: answered_at.into(),
            cid,
            usn,
            button_chosen,
            interval: self.interval.as_revlog_interval(),
            last_interval: self.last_interval.as_revlog_interval(),
            ease_factor: (self.ease_factor * 1000.0).round() as u32,
            taken_millis,
            review_kind: self.review_kind,
            scheduler: self.scheduler.into(),
        }
    }

    pub(super) fn set_scheduler(&mut self, scheduler: &'static str) {
        debug_assert!(is_valid_scheduler_name(scheduler), "{scheduler:?}");
        self.scheduler = scheduler;
    }
}
