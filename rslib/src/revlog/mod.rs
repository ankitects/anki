// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

pub(crate) mod undo;

use num_enum::TryFromPrimitive;
use serde::Deserialize;
use serde_repr::Deserialize_repr;
use serde_repr::Serialize_repr;
use serde_tuple::Serialize_tuple;

use crate::define_newtype;
use crate::prelude::*;
use crate::serde::default_on_invalid;
use crate::serde::deserialize_int_from_number;

define_newtype!(RevlogId, i64);

impl RevlogId {
    pub fn new() -> Self {
        RevlogId(TimestampMillis::now().0)
    }

    pub fn as_secs(self) -> TimestampSecs {
        TimestampSecs(self.0 / 1000)
    }
}

impl From<TimestampMillis> for RevlogId {
    fn from(m: TimestampMillis) -> Self {
        RevlogId(m.0)
    }
}

#[derive(Serialize_tuple, Deserialize, Debug, Default, PartialEq, Eq, Clone)]
pub struct RevlogEntry {
    pub id: RevlogId,
    pub cid: CardId,
    pub usn: Usn,
    /// - In the V1 scheduler, 3 represents easy in the learning case.
    /// - 0 represents manual rescheduling.
    #[serde(rename = "ease")]
    pub button_chosen: u8,
    /// Positive values are in days, negative values in seconds.
    #[serde(rename = "ivl", deserialize_with = "deserialize_int_from_number")]
    pub interval: i32,
    /// Positive values are in days, negative values in seconds.
    #[serde(rename = "lastIvl", deserialize_with = "deserialize_int_from_number")]
    pub last_interval: i32,
    /// Card's ease after answering, stored as 10x the %, eg 2500 represents
    /// 250%. When FSRS is active, difficulty is normalized to 100-1100 range,
    /// so a 0 difficulty can be distinguished from SM-2 learning.
    #[serde(rename = "factor", deserialize_with = "deserialize_int_from_number")]
    pub ease_factor: u32,
    /// Amount of milliseconds taken to answer the card.
    #[serde(rename = "time", deserialize_with = "deserialize_int_from_number")]
    pub taken_millis: u32,
    #[serde(rename = "type", default, deserialize_with = "default_on_invalid")]
    pub review_kind: RevlogReviewKind,
    /// Name of the scheduling algorithm that computed the card's next state,
    /// e.g. "sm2" or "fsrs-6". Empty when unknown: old entries, entries from
    /// clients that don't set it, and entries no scheduler produced (manual
    /// rescheduling, reset, cramming). Values received from other clients are
    /// stored as-is. Sent on the wire from sync version 12.
    #[serde(default)]
    pub scheduler: String,
}

pub(crate) const SCHEDULER_SM2: &str = "sm2";

/// True if `name` may be written to [RevlogEntry::scheduler] by this client:
/// 1-32 characters of `[a-z0-9._-]`. Only for values we produce; values
/// received via sync or import are never checked.
pub(crate) fn is_valid_scheduler_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'))
}

/// The revlog entry as sent to clients using sync version 11 or older, which
/// reject an array with a 10th element.
#[derive(Serialize_tuple)]
pub(crate) struct RevlogEntryV11 {
    id: RevlogId,
    cid: CardId,
    usn: Usn,
    ease: u8,
    ivl: i32,
    last_ivl: i32,
    factor: u32,
    time: u32,
    review_kind: RevlogReviewKind,
}

impl From<&RevlogEntry> for RevlogEntryV11 {
    fn from(e: &RevlogEntry) -> Self {
        RevlogEntryV11 {
            id: e.id,
            cid: e.cid,
            usn: e.usn,
            ease: e.button_chosen,
            ivl: e.interval,
            last_ivl: e.last_interval,
            factor: e.ease_factor,
            time: e.taken_millis,
            review_kind: e.review_kind,
        }
    }
}

#[derive(Serialize_repr, Deserialize_repr, Debug, PartialEq, Eq, TryFromPrimitive, Clone, Copy)]
#[repr(u8)]
#[derive(Default)]
pub enum RevlogReviewKind {
    #[default]
    Learning = 0,
    Review = 1,
    Relearning = 2,
    /// Old Anki versions called this "Cram" or "Early". It's assigned when
    /// reviewing cards before they're due, or when rescheduling is
    /// disabled.
    Filtered = 3,
    Manual = 4,
    Rescheduled = 5,
}

impl RevlogEntry {
    pub(crate) fn interval_secs(&self) -> u64 {
        if self.interval > 0 {
            self.interval as u64 * 86_400
        } else {
            self.interval.unsigned_abs() as u64
        }
    }

    pub(crate) fn last_interval_secs(&self) -> u64 {
        if self.last_interval > 0 {
            self.last_interval as u64 * 86_400
        } else {
            self.last_interval.unsigned_abs() as u64
        }
    }

    /// Returns true if this entry represents a reset operation.
    /// These entries are created when a card is reset using
    /// [`Collection::reschedule_cards_as_new`].
    /// The 0 value of `ease_factor` differentiates it
    /// from entry created by [`Collection::set_due_date`] that has
    /// `RevlogReviewKind::Manual` but non-zero `ease_factor`.
    pub(crate) fn is_reset(&self) -> bool {
        self.review_kind == RevlogReviewKind::Manual && self.ease_factor == 0
    }

    /// Returns true if this entry represents a cramming operation.
    /// These entries are created when a card is reviewed in a
    /// filtered deck with "Reschedule cards based on my answers
    /// in this deck" disabled.
    /// [`crate::scheduler::answering::CardStateUpdater::apply_preview_state`].
    /// The 0 value of `ease_factor` distinguishes it from the entry
    /// created when a card is reviewed before its due date in a
    /// filtered deck with reschedule enabled or using Grade Now.
    pub(crate) fn is_cramming(&self) -> bool {
        self.review_kind == RevlogReviewKind::Filtered && self.ease_factor == 0
    }

    pub(crate) fn has_rating(&self) -> bool {
        self.button_chosen > 0
    }

    /// Returns true if the review entry is not manually rescheduled and not
    /// cramming. Used to filter out entries that shouldn't be considered
    /// for statistics and scheduling.
    pub(crate) fn has_rating_and_affects_scheduling(&self) -> bool {
        // not rescheduled/set due date/reset
        self.has_rating()
            // not cramming
            && !self.is_cramming()
    }
}

impl Collection {
    // set due date or reset
    pub(crate) fn log_manually_scheduled_review(
        &mut self,
        card: &Card,
        original_interval: u32,
        usn: Usn,
    ) -> Result<()> {
        self.log_scheduled_review(card, original_interval, usn, RevlogReviewKind::Manual)
    }

    // reschedule cards on change
    pub(crate) fn log_rescheduled_review(
        &mut self,
        card: &Card,
        original_interval: u32,
        usn: Usn,
    ) -> Result<()> {
        self.log_scheduled_review(card, original_interval, usn, RevlogReviewKind::Rescheduled)
    }

    fn log_scheduled_review(
        &mut self,
        card: &Card,
        original_interval: u32,
        usn: Usn,
        review_kind: RevlogReviewKind,
    ) -> Result<()> {
        let ease_factor = u32::from(
            card.memory_state
                .map(|s| (s.difficulty_shifted() * 1000.) as u16)
                .unwrap_or(card.ease_factor),
        );
        let entry = RevlogEntry {
            id: RevlogId::new(),
            cid: card.id,
            usn,
            button_chosen: 0,
            interval: i32::try_from(card.interval).unwrap_or(i32::MAX),
            last_interval: i32::try_from(original_interval).unwrap_or(i32::MAX),
            ease_factor,
            taken_millis: 0,
            review_kind,
            // no scheduling algorithm computed this state
            scheduler: String::new(),
        };
        self.add_revlog_entry_undoable(entry)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_secs_handles_days_seconds_and_extremes() {
        // (stored interval, expected seconds)
        let cases: [(i32, u64); 6] = [
            (0, 0),
            (-600, 600),             // learning step: 10 minutes
            (1, 86_400),             // 1 day
            (24_856, 2_147_558_400), // just past the old u32 cap
            (i32::MAX, 185_542_587_100_800),
            (i32::MIN, 2_147_483_648), // old code returned i32::MAX here
        ];
        for (ivl, expected) in cases {
            let entry = RevlogEntry {
                interval: ivl,
                last_interval: -1, // differs, so a field mixup fails
                ..Default::default()
            };
            assert_eq!(entry.interval_secs(), expected, "interval {ivl}");

            let entry = RevlogEntry {
                interval: -1,
                last_interval: ivl,
                ..Default::default()
            };
            assert_eq!(entry.last_interval_secs(), expected, "last_interval {ivl}");
        }
    }

    #[test]
    fn revlog_entry_from_old_peer_has_empty_scheduler() {
        let entry: RevlogEntry = serde_json::from_str("[1,2,-1,3,5,2,2500,4000,1]").unwrap();

        assert_eq!(entry.button_chosen, 3);
        assert_eq!(entry.review_kind, RevlogReviewKind::Review);
        assert_eq!(entry.scheduler, "");
    }

    #[test]
    fn revlog_entry_reads_trailing_scheduler() {
        let entry: RevlogEntry =
            serde_json::from_str(r#"[1,2,-1,3,5,2,2500,4000,1,"fsrs-6"]"#).unwrap();

        assert_eq!(entry.scheduler, "fsrs-6");
    }

    #[test]
    fn scheduler_name_validation_accepts_only_short_lowercase_names() {
        for name in [SCHEDULER_SM2, "fsrs-4.5", "my_addon-v2", &"a".repeat(32)] {
            assert!(is_valid_scheduler_name(name), "{name:?} should be valid");
        }
        for name in ["", "UPPER", "fsrs 6", "fsrs/6", "é", &"a".repeat(33)] {
            assert!(!is_valid_scheduler_name(name), "{name:?} should be invalid");
        }
    }
}
