// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

mod card;
mod custom_study;

use crate::config::ConfigKey;
use crate::config::SchedulerVersion;
use crate::decks::FilteredDeck;
use crate::decks::FilteredSearchTerm;
use crate::error::FilteredDeckError;
use crate::prelude::*;
use crate::scheduler::timing::SchedTimingToday;
use crate::search::writer::deck_search;
use crate::search::writer::normalize_search;
use crate::search::SortMode;
use crate::storage::card::filtered::order_and_limit_for_search;

/// Contains the parts of a filtered deck required for modifying its settings in
/// the UI.
pub struct FilteredDeckForUpdate {
    pub id: DeckId,
    pub human_name: String,
    pub config: FilteredDeck,
    pub allow_empty: bool,
}

pub(crate) struct DeckFilterContext<'a> {
    pub target_deck: DeckId,
    pub config: &'a FilteredDeck,
    pub usn: Usn,
    pub timing: SchedTimingToday,
}

impl Collection {
    /// Get an existing filtered deck, or create a new one if `deck_id` is 0.
    /// The new deck will not be added to the DB.
    pub fn get_or_create_filtered_deck(
        &mut self,
        deck_id: DeckId,
    ) -> Result<FilteredDeckForUpdate> {
        let deck = if deck_id.0 == 0 {
            self.new_filtered_deck_for_adding()?
        } else {
            self.storage.get_deck(deck_id)?.or_not_found(deck_id)?
        };

        deck.try_into()
    }

    /// If the provided `deck_id` is 0, add provided deck to the DB, and rebuild
    /// it. If the searches are invalid or do not match anything, adding is
    /// aborted. If an existing deck is provided, it will be updated.
    /// Invalid searches or an empty match will abort the update.
    /// Returns the deck_id, which will have changed if the id was 0.
    pub fn add_or_update_filtered_deck(
        &mut self,
        deck: FilteredDeckForUpdate,
    ) -> Result<OpOutput<DeckId>> {
        self.transact(Op::BuildFilteredDeck, |col| {
            col.add_or_update_filtered_deck_inner(deck)
        })
    }

    pub fn empty_filtered_deck(&mut self, did: DeckId) -> Result<OpOutput<()>> {
        self.transact(Op::EmptyFilteredDeck, |col| {
            let deck = col.get_deck(did)?.or_not_found(did)?;
            col.return_all_cards_in_filtered_deck(&deck)
        })
    }

    // Unlike the old Python code, this also marks the cards as modified.
    pub fn rebuild_filtered_deck(&mut self, did: DeckId) -> Result<OpOutput<usize>> {
        self.transact(Op::RebuildFilteredDeck, |col| {
            let deck = col.get_deck(did)?.or_not_found(did)?;
            col.rebuild_filtered_deck_inner(&deck, col.usn()?)
        })
    }
}

impl Collection {
    pub(crate) fn return_all_cards_in_filtered_deck(&mut self, deck: &Deck) -> Result<()> {
        if !deck.is_filtered() {
            return Err(FilteredDeckError::FilteredDeckRequired.into());
        }
        let cids = self.storage.all_cards_in_single_deck(deck.id)?;
        self.return_cards_to_home_deck(&cids)
    }

    // Unlike the old Python code, this also marks the cards as modified.
    fn return_cards_to_home_deck(&mut self, cids: &[CardId]) -> Result<()> {
        let usn = self.usn()?;
        for cid in cids {
            if let Some(mut card) = self.storage.get_card(*cid)? {
                let original = card.clone();
                card.remove_from_filtered_deck_restoring_queue();
                self.update_card_inner(&mut card, original, usn)?;
            }
        }
        Ok(())
    }

    fn build_filtered_deck(&mut self, ctx: DeckFilterContext) -> Result<usize> {
        let start = -100_000;
        let mut position = start;
        let fsrs_enabled = self.fsrs_enabled();
        for term in ctx.config.search_terms.iter().take(2) {
            position = self.move_cards_matching_term(&ctx, term, position, fsrs_enabled)?;
        }

        Ok((position - start) as usize)
    }

    /// Move matching cards into filtered deck.
    /// Returns the new starting position.
    fn move_cards_matching_term(
        &mut self,
        ctx: &DeckFilterContext,
        term: &FilteredSearchTerm,
        mut position: i32,
        fsrs: bool,
    ) -> Result<i32> {
        let search = format!(
            "{} -is:suspended -is:buried -deck:filtered",
            if term.search.trim().is_empty() {
                "".to_string()
            } else {
                format!("({})", term.search)
            }
        );
        let order = order_and_limit_for_search(term, ctx.timing, fsrs);

        for mut card in self.all_cards_for_search_in_order(&search, SortMode::Custom(order))? {
            let original = card.clone();
            card.move_into_filtered_deck(ctx, position);
            self.update_card_inner(&mut card, original, ctx.usn)?;
            position += 1;
        }

        Ok(position)
    }

    fn get_next_filtered_deck_name(&self) -> NativeDeckName {
        NativeDeckName::from_native_str(format!(
            "Filtered Deck {}",
            TimestampSecs::now().time_string()
        ))
    }

    fn add_or_update_filtered_deck_inner(
        &mut self,
        mut update: FilteredDeckForUpdate,
    ) -> Result<DeckId> {
        let usn = self.usn()?;
        let allow_empty = update.allow_empty;

        // check the searches are valid, and normalize them
        for term in &mut update.config.search_terms {
            term.search = normalize_search(&term.search)?
        }

        // add or update the deck
        let mut deck: Deck;
        if update.id.0 == 0 {
            deck = Deck::new_filtered();
            apply_update_to_filtered_deck(&mut deck, update);
            self.add_deck_inner(&mut deck, usn)?;
        } else {
            let original = self.storage.get_deck(update.id)?.or_not_found(update.id)?;
            deck = original.clone();
            apply_update_to_filtered_deck(&mut deck, update);
            self.update_deck_inner(&mut deck, original, usn)?;
        }

        // rebuild it
        let count = self.rebuild_filtered_deck_inner(&deck, usn)?;

        // if it failed to match any cards, we revert the changes
        if count == 0 && !allow_empty {
            Err(FilteredDeckError::SearchReturnedNoCards.into())
        } else {
            // update current deck and return id
            self.set_config(ConfigKey::CurrentDeckId, &deck.id)?;
            Ok(deck.id)
        }
    }

    fn rebuild_filtered_deck_inner(&mut self, deck: &Deck, usn: Usn) -> Result<usize> {
        if self.scheduler_version() == SchedulerVersion::V1 {
            return Err(AnkiError::SchedulerUpgradeRequired);
        }

        let config = deck.filtered()?;
        let timing = self.timing_today()?;
        let ctx = DeckFilterContext {
            target_deck: deck.id,
            config,
            usn,
            timing,
        };

        self.return_all_cards_in_filtered_deck(deck)?;
        self.build_filtered_deck(ctx)
    }

    fn new_filtered_deck_for_adding(&mut self) -> Result<Deck> {
        let mut deck = Deck {
            name: self.get_next_filtered_deck_name(),
            ..Deck::new_filtered()
        };
        if let Some(current) = self.get_deck(self.get_current_deck_id())? {
            if !current.is_filtered() && current.id.0 != 0 {
                // start with a search based on the selected deck name
                let search = deck_search(&current.human_name());
                let term1 = deck
                    .filtered_mut()
                    .unwrap()
                    .search_terms
                    .get_mut(0)
                    .unwrap();
                term1.search = format!("{search} is:due");
                let term2 = deck
                    .filtered_mut()
                    .unwrap()
                    .search_terms
                    .get_mut(1)
                    .unwrap();
                term2.search = format!("{search} is:new");
            }
        }

        Ok(deck)
    }
}

impl TryFrom<Deck> for FilteredDeckForUpdate {
    type Error = AnkiError;

    fn try_from(value: Deck) -> Result<Self, Self::Error> {
        let human_name = value.human_name();
        match value.kind {
            DeckKind::Filtered(filtered) => Ok(FilteredDeckForUpdate {
                id: value.id,
                human_name,
                config: filtered,
                allow_empty: false,
            }),
            _ => invalid_input!("not filtered"),
        }
    }
}

fn apply_update_to_filtered_deck(deck: &mut Deck, update: FilteredDeckForUpdate) {
    deck.id = update.id;
    deck.name = NativeDeckName::from_human_name(&update.human_name);
    deck.kind = DeckKind::Filtered(update.config);
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::card::CardQueue;
    use crate::tests::NoteAdder;

    fn add_notes_with_undo_and_redo(col: &mut Collection) -> Result<(NoteId, NoteId)> {
        let a = NoteAdder::basic(col).fields(&["A", ""]).add(col);
        let b = NoteAdder::basic(col).fields(&["B", ""]).add(col);
        col.undo()?;
        assert_eq!(
            (col.can_undo(), col.can_redo()),
            (Some(&Op::AddNote), Some(&Op::AddNote))
        );
        Ok((a.id, b.id))
    }

    #[test]
    fn rebuild_filtered_deck_preserves_history_when_deck_is_normal() -> Result<()> {
        let mut col = Collection::new();
        let (a, b) = add_notes_with_undo_and_redo(&mut col)?;
        let deck_before = col.storage.get_deck(DeckId(1))?.unwrap();
        let cards_before = col.storage.all_cards_of_note(a)?;

        assert!(matches!(
            col.rebuild_filtered_deck(DeckId(1)),
            Err(AnkiError::FilteredDeckError {
                source: FilteredDeckError::FilteredDeckRequired
            })
        ));

        assert_eq!(col.storage.get_deck(DeckId(1))?, Some(deck_before));
        assert!(col.storage.get_note(a)?.is_some());
        assert_eq!(col.storage.all_cards_of_note(a)?, cards_before);
        assert!(col.storage.get_note(b)?.is_none());
        assert!(col.storage.all_cards_of_note(b)?.is_empty());
        assert_eq!(
            (col.can_undo(), col.can_redo()),
            (Some(&Op::AddNote), Some(&Op::AddNote))
        );

        col.undo()?;
        assert!(col.storage.get_note(a)?.is_none());
        assert!(col.storage.all_cards_of_note(a)?.is_empty());
        col.redo()?;
        assert!(col.storage.get_note(a)?.is_some());
        assert_eq!(col.storage.all_cards_of_note(a)?.len(), 1);
        assert!(col.storage.get_note(b)?.is_none());
        col.redo()?;
        assert!(col.storage.get_note(b)?.is_some());
        assert_eq!(col.storage.all_cards_of_note(b)?.len(), 1);
        assert_eq!(col.can_redo(), None);
        Ok(())
    }

    #[test]
    fn filtered_deck_creation_preserves_history_when_no_cards_match() -> Result<()> {
        let mut col = Collection::new();
        let (a, b) = add_notes_with_undo_and_redo(&mut col)?;
        let decks_before = col.storage.get_all_deck_names()?;
        let cards_before = col.storage.all_cards_of_note(a)?;
        let current_deck_before = col.get_current_deck_id();

        let mut update = col.get_or_create_filtered_deck(DeckId(0))?;
        update.human_name = "No Matches".into();
        update.config.search_terms = vec![FilteredSearchTerm {
            search: "tag:missing".into(),
            limit: 100,
            ..Default::default()
        }];
        update.allow_empty = false;

        assert!(matches!(
            col.add_or_update_filtered_deck(update),
            Err(AnkiError::FilteredDeckError {
                source: FilteredDeckError::SearchReturnedNoCards
            })
        ));

        assert_eq!(col.get_deck_id("No Matches")?, None);
        assert_eq!(col.storage.get_all_deck_names()?, decks_before);
        assert_eq!(col.get_current_deck_id(), current_deck_before);
        assert!(col.storage.get_note(a)?.is_some());
        assert_eq!(col.storage.all_cards_of_note(a)?, cards_before);
        assert!(col.storage.get_note(b)?.is_none());
        assert!(col.storage.all_cards_of_note(b)?.is_empty());
        assert_eq!(
            (col.can_undo(), col.can_redo()),
            (Some(&Op::AddNote), Some(&Op::AddNote))
        );

        col.undo()?;
        assert!(col.storage.get_note(a)?.is_none());
        assert!(col.storage.all_cards_of_note(a)?.is_empty());
        col.redo()?;
        assert!(col.storage.get_note(a)?.is_some());
        assert_eq!(col.storage.all_cards_of_note(a)?.len(), 1);
        assert!(col.storage.get_note(b)?.is_none());
        col.redo()?;
        assert!(col.storage.get_note(b)?.is_some());
        assert_eq!(col.storage.all_cards_of_note(b)?.len(), 1);
        assert_eq!(col.can_redo(), None);
        Ok(())
    }

    #[test]
    fn filtered_deck_update_rolls_back_and_preserves_undo_when_no_cards_match() -> Result<()> {
        let mut col = Collection::new();
        let note = NoteAdder::basic(&mut col).add(&mut col);
        let home_card = col.storage.all_cards_of_note(note.id)?.remove(0);
        assert!(home_card.due > 0);

        let mut update = col.get_or_create_filtered_deck(DeckId(0))?;
        update.human_name = "Populated".into();
        update.config.search_terms = vec![FilteredSearchTerm {
            search: "deck:Default".into(),
            limit: 100,
            ..Default::default()
        }];
        update.config.reschedule = false;
        update.allow_empty = false;
        let did = col.add_or_update_filtered_deck(update)?.output;
        let deck_before = col.storage.get_deck(did)?.unwrap();
        let filtered_card = col.storage.get_card(home_card.id)?.unwrap();
        assert_eq!(filtered_card.deck_id, did);
        assert_eq!(filtered_card.original_deck_id, home_card.deck_id);
        assert_eq!(filtered_card.original_due, home_card.due);
        assert_ne!(filtered_card.due, home_card.due);
        assert_eq!(filtered_card.queue, CardQueue::Review);
        assert_ne!(filtered_card.queue, home_card.queue);
        assert_eq!(col.can_undo(), Some(&Op::BuildFilteredDeck));

        // The update saves settings and empties the deck before rejecting the search.
        let mut update = col.get_or_create_filtered_deck(did)?;
        update.config.search_terms[0].search = "tag:missing".into();
        update.config.reschedule = true;
        update.allow_empty = false;
        assert!(matches!(
            col.add_or_update_filtered_deck(update),
            Err(AnkiError::FilteredDeckError {
                source: FilteredDeckError::SearchReturnedNoCards
            })
        ));

        let restored_deck = col.storage.get_deck(did)?.unwrap();
        assert_eq!(restored_deck.name, deck_before.name);
        assert_eq!(restored_deck.filtered()?, deck_before.filtered()?);
        let card = col.storage.get_card(home_card.id)?.unwrap();
        assert_eq!(card.deck_id, filtered_card.deck_id);
        assert_eq!(card.original_deck_id, filtered_card.original_deck_id);
        assert_eq!(card.due, filtered_card.due);
        assert_eq!(card.original_due, filtered_card.original_due);
        assert_eq!(card.queue, filtered_card.queue);
        assert_eq!(card.ctype, filtered_card.ctype);
        assert_eq!(col.can_undo(), Some(&Op::BuildFilteredDeck));

        col.undo()?;
        assert!(col.storage.get_deck(did)?.is_none());
        let card = col.storage.get_card(home_card.id)?.unwrap();
        assert_eq!(card.deck_id, home_card.deck_id);
        assert_eq!(card.original_deck_id, home_card.original_deck_id);
        assert_eq!(card.due, home_card.due);
        assert_eq!(card.original_due, home_card.original_due);
        assert_eq!(card.queue, home_card.queue);
        assert_eq!(card.ctype, home_card.ctype);
        assert!(col.storage.get_note(note.id)?.is_some());

        assert_eq!(col.can_undo(), Some(&Op::AddNote));
        col.undo()?;
        assert!(col.storage.get_note(note.id)?.is_none());
        assert!(col.storage.get_card(home_card.id)?.is_none());
        Ok(())
    }
}
