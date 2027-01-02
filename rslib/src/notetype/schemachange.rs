// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

//! Updates to notes/cards when the structure of a notetype is changed.

use std::collections::HashMap;
use std::mem;

use super::AlreadyGeneratedCardInfo;
use super::CardGenContext;
use super::CardTemplate;
use super::Notetype;
use crate::notes::UpdateNoteInnerWithoutCardsArgs;
use crate::prelude::*;
use crate::search::JoinSearches;
use crate::search::TemplateKind;

/// True if any ordinals added, removed or reordered.
fn ords_changed(ords: &[Option<u32>], previous_len: usize) -> bool {
    ords.len() != previous_len
        || ords
            .iter()
            .enumerate()
            .any(|(idx, &ord)| ord != Some(idx as u32))
}

#[derive(Default, PartialEq, Eq, Debug)]
struct TemplateOrdChanges {
    added: Vec<u32>,
    removed: Vec<u16>,
    // map of old->new
    moved: HashMap<u16, u16>,
}

impl TemplateOrdChanges {
    fn new(ords: Vec<Option<u32>>, previous_len: u32) -> Self {
        let mut changes = TemplateOrdChanges::default();
        let mut removed: Vec<_> = (0..previous_len).map(|v| Some(v as u16)).collect();
        for (idx, old_ord) in ords.into_iter().enumerate() {
            if let Some(old_ord) = old_ord {
                if let Some(entry) = removed.get_mut(old_ord as usize) {
                    // guard required to ensure we don't panic if invalid high ordinal received
                    *entry = None;
                }
                if old_ord == idx as u32 {
                    // no action
                } else {
                    changes.moved.insert(old_ord as u16, idx as u16);
                }
            } else {
                changes.added.push(idx as u32);
            }
        }

        changes.removed = removed.into_iter().flatten().collect();

        changes
    }

    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl Collection {
    /// Rewrite notes to match the updated field schema.
    /// Caller must create transaction.
    pub(crate) fn update_notes_for_changed_fields(
        &mut self,
        nt: &Notetype,
        previous_field_count: usize,
        previous_sort_idx: u32,
        normalize_text: bool,
    ) -> Result<()> {
        let usn = self.usn()?;
        let ords: Vec<_> = nt.fields.iter().map(|f| f.ord).collect();
        if !ords_changed(&ords, previous_field_count) {
            if nt.config.sort_field_idx != previous_sort_idx {
                // only need to update sort field
                self.set_schema_modified()?;
                let nids = self.search_notes_unordered(nt.id)?;
                for nid in nids {
                    let mut note = self.storage.get_note(nid)?.unwrap();
                    let original = note.clone();
                    self.update_note_inner_without_cards(UpdateNoteInnerWithoutCardsArgs {
                        note: &mut note,
                        original: &original,
                        notetype: nt,
                        usn,
                        mark_note_modified: true,
                        normalize_text,
                        update_tags: false,
                        mtime: None,
                    })?;
                }
            } else {
                // nothing to do
            }
            return Ok(());
        }

        // fields have changed
        self.set_schema_modified()?;
        let nids = self.search_notes_unordered(nt.id)?;
        let usn = self.usn()?;
        for nid in nids {
            let mut note = self.storage.get_note(nid)?.unwrap();
            let original = note.clone();
            note.reorder_fields(&ords);
            self.update_note_inner_without_cards(UpdateNoteInnerWithoutCardsArgs {
                note: &mut note,
                original: &original,
                notetype: nt,
                usn,
                mark_note_modified: true,
                normalize_text,
                update_tags: false,
                mtime: None,
            })?;
        }
        Ok(())
    }

    /// Update cards after card templates added, removed or reordered.
    /// Does not remove cards where the template still exists but creates an
    /// empty card. Caller must create transaction.
    pub(crate) fn update_cards_for_changed_templates(
        &mut self,
        nt: &Notetype,
        old_templates: &[CardTemplate],
    ) -> Result<()> {
        let usn = self.usn()?;
        let ords: Vec<_> = nt.templates.iter().map(|f| f.ord).collect();
        let changes = TemplateOrdChanges::new(ords, old_templates.len() as u32);

        if !changes.is_empty() {
            self.set_schema_modified()?;
        }

        let mut removed_cards: HashMap<NoteId, Vec<AlreadyGeneratedCardInfo>> = HashMap::new();
        // remove any cards where the template was deleted
        if !changes.removed.is_empty() {
            let ords =
                SearchBuilder::any(changes.removed.iter().cloned().map(TemplateKind::Ordinal));
            for card in self.all_cards_for_search(nt.id.and(ords))? {
                removed_cards
                    .entry(card.note_id)
                    .or_default()
                    .push(AlreadyGeneratedCardInfo::from(&card));
                self.remove_card_and_add_grave_undoable(card, usn)?;
            }
        }
        // update ordinals for cards with a repositioned template
        if !changes.moved.is_empty() {
            let ords = SearchBuilder::any(changes.moved.keys().cloned().map(TemplateKind::Ordinal));
            for mut card in self.all_cards_for_search(nt.id.and(ords))? {
                let original = card.clone();
                card.template_idx = *changes.moved.get(&card.template_idx).unwrap();
                self.update_card_inner(&mut card, original, usn)?;
            }
        }

        if should_generate_cards(&changes, nt, old_templates) {
            let last_deck = self.get_last_deck_added_to_for_notetype(nt.id);
            let ctx = CardGenContext::new(nt, last_deck, usn);
            self.generate_cards_for_notetype(&ctx, &removed_cards)?;
        }

        Ok(())
    }
}

fn should_generate_cards(
    changes: &TemplateOrdChanges,
    nt: &Notetype,
    old_templates: &[CardTemplate],
) -> bool {
    // must regenerate if any front side has changed, but also in the (unlikely)
    // case that a template has been replaced by one with an identical front
    !(changes.added.is_empty() && nt.template_fronts_are_identical(old_templates))
}

impl Notetype {
    fn template_fronts_are_identical(&self, other_templates: &[CardTemplate]) -> bool {
        self.templates
            .iter()
            .map(|t| &t.config.q_format)
            .eq(other_templates.iter().map(|t| &t.config.q_format))
    }
}

impl Note {
    pub(crate) fn reorder_fields(&mut self, new_ords: &[Option<u32>]) {
        *self.fields_mut() = new_ords
            .iter()
            .map(|ord| {
                ord.and_then(|idx| self.fields_mut().get_mut(idx as usize))
                    .map(mem::take)
                    .unwrap_or_default()
            })
            .collect();
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::card::CardQueue;
    use crate::card::CardType;
    use crate::search::SortMode;

    #[test]
    fn ord_changes() {
        assert!(!ords_changed(&[Some(0), Some(1)], 2));
        assert!(ords_changed(&[Some(0), Some(1)], 1));
        assert!(ords_changed(&[Some(1), Some(0)], 2));
        assert!(ords_changed(&[None, Some(1)], 2));
        assert!(ords_changed(&[Some(0), Some(1), None], 2));
    }

    #[test]
    fn template_changes() {
        assert_eq!(
            TemplateOrdChanges::new(vec![Some(0), Some(1)], 2),
            TemplateOrdChanges::default(),
        );
        assert_eq!(
            TemplateOrdChanges::new(vec![Some(0), Some(1)], 3),
            TemplateOrdChanges {
                removed: vec![2],
                ..Default::default()
            }
        );
        assert_eq!(
            TemplateOrdChanges::new(vec![Some(1)], 2),
            TemplateOrdChanges {
                removed: vec![0],
                moved: vec![(1, 0)].into_iter().collect(),
                ..Default::default()
            }
        );
        assert_eq!(
            TemplateOrdChanges::new(vec![Some(0), None], 1),
            TemplateOrdChanges {
                added: vec![1],
                ..Default::default()
            }
        );
        assert_eq!(
            TemplateOrdChanges::new(vec![Some(2), None, Some(0)], 2),
            TemplateOrdChanges {
                added: vec![1],
                moved: vec![(2, 0), (0, 2)].into_iter().collect(),
                removed: vec![1],
            }
        );
        assert_eq!(
            TemplateOrdChanges::new(vec![None, Some(2), None, Some(4)], 5),
            TemplateOrdChanges {
                added: vec![0, 2],
                moved: vec![(2, 1), (4, 3)].into_iter().collect(),
                removed: vec![0, 1, 3],
            }
        );
    }

    #[test]
    fn fields() -> Result<()> {
        let mut col = Collection::new();
        let mut nt = col
            .storage
            .get_notetype(col.get_current_notetype_id().unwrap())?
            .unwrap();
        let mut note = nt.new_note();
        assert_eq!(note.fields().len(), 2);
        note.set_field(0, "one")?;
        note.set_field(1, "two")?;
        col.add_note(&mut note, DeckId(1))?;

        nt.add_field("three");
        col.update_notetype(&mut nt, false)?;

        let note = col.storage.get_note(note.id)?.unwrap();
        assert_eq!(note.fields(), &["one".to_string(), "two".into(), "".into()]);

        nt.fields.remove(1);
        col.update_notetype(&mut nt, false)?;

        let note = col.storage.get_note(note.id)?.unwrap();
        assert_eq!(note.fields(), &["one".to_string(), "".into()]);

        Ok(())
    }

    #[test]
    fn field_renaming_and_deleting() -> Result<()> {
        let mut col = Collection::new();
        let mut nt = col
            .storage
            .get_notetype(col.get_current_notetype_id().unwrap())?
            .unwrap();
        nt.templates[0].config.q_format += "\n{{#Front}}{{some:Front}}{{Back}}{{/Front}}";
        nt.fields[0].name = "Test".into();
        col.update_notetype(&mut nt, false)?;
        assert_eq!(
            &nt.templates[0].config.q_format,
            "{{Test}}\n{{#Test}}{{some:Test}}{{Back}}{{/Test}}"
        );
        nt.fields.remove(0);
        col.update_notetype(&mut nt, false)?;
        assert_eq!(&nt.templates[0].config.q_format, "\n{{Back}}");

        Ok(())
    }

    #[test]
    fn cards() -> Result<()> {
        let mut col = Collection::new();
        let mut nt = col
            .storage
            .get_notetype(col.get_current_notetype_id().unwrap())?
            .unwrap();
        let mut note = nt.new_note();
        assert_eq!(note.fields().len(), 2);
        note.set_field(0, "one")?;
        note.set_field(1, "two")?;
        col.add_note(&mut note, DeckId(1))?;

        assert_eq!(
            col.search_cards(note.id, SortMode::NoOrder).unwrap().len(),
            1
        );

        // add an extra card template
        nt.add_template("card 2", "{{Front}}2", "");
        col.update_notetype(&mut nt, false)?;

        assert_eq!(
            col.search_cards(note.id, SortMode::NoOrder).unwrap().len(),
            2
        );

        Ok(())
    }

    fn note_cards(col: &mut Collection, nid: NoteId) -> Vec<Card> {
        let mut cards = col.all_cards_for_search(nid).unwrap();
        cards.sort_by_key(|c| c.template_idx);
        cards
    }

    #[test]
    fn replacing_only_template_in_one_update_generates_cards_in_original_decks() -> Result<()> {
        let mut col = Collection::new();
        let spanish = col.get_or_create_normal_deck("Spanish")?.id;
        let french = col.get_or_create_normal_deck("French")?.id;
        let mut filtered = Deck::new_filtered();
        filtered.name = NativeDeckName::from_human_name("Filtered");
        col.add_or_update_deck(&mut filtered)?;
        let filtered_id = filtered.id;

        let mut nt = (*col.get_notetype_by_name("Basic")?.unwrap()).clone();
        let mut added = Vec::new();
        for (idx, did) in [(0, spanish), (1, spanish), (2, french), (3, french)] {
            let mut note = nt.new_note();
            note.set_field(0, format!("front {idx}"))?;
            note.set_field(1, format!("back {idx}"))?;
            col.add_note(&mut note, did)?;
            let card = note_cards(&mut col, note.id).remove(0);
            added.push((note.id, did, card));
        }

        // Convert one French card to Review so its due is not a new-queue position.
        let mut review_card = added[2].2.clone();
        review_card.ctype = CardType::Review;
        review_card.queue = CardQueue::Review;
        review_card.due = 500;
        col.storage.update_card(&review_card)?;

        // Put one Spanish new card inside a filtered deck with original_due = 42.
        let mut filtered_card = added[1].2.clone();
        filtered_card.original_deck_id = spanish;
        filtered_card.deck_id = filtered_id;
        filtered_card.original_due = 42;
        filtered_card.due = 1;
        col.storage.update_card(&filtered_card)?;

        let old_template_name = nt.templates[0].name.clone();
        let old_card_ids: Vec<CardId> = added.iter().map(|(_, _, c)| c.id).collect();
        let expected_due_0 = added[0].2.due;
        let expected_due_3 = added[3].2.due;

        // Add Card 2 and remove Card 1 before a single update_notetype call.
        nt.add_template("Card 2", "New: {{Front}}", "{{Back}}");
        nt.templates.remove(0);
        col.update_notetype(&mut nt, false)?;

        for (nid, expected_did, _) in &added {
            let cards = note_cards(&mut col, *nid);
            assert_eq!(cards.len(), 1, "note {nid} should have 1 card");
            assert_eq!(cards[0].template_idx, 0);
            assert_eq!(cards[0].deck_id, *expected_did);
        }
        assert_eq!(note_cards(&mut col, added[0].0)[0].due, expected_due_0);
        assert_eq!(note_cards(&mut col, added[1].0)[0].due, 42);
        assert_ne!(note_cards(&mut col, added[2].0)[0].due, 500);
        assert_eq!(note_cards(&mut col, added[3].0)[0].due, expected_due_3);

        // Undo restores the original cards and template.
        col.undo()?;
        let restored_nt = col.get_notetype(nt.id)?.unwrap();
        assert_eq!(restored_nt.templates[0].name, old_template_name);
        let restored_card_ids: Vec<CardId> = added
            .iter()
            .map(|(nid, _, _)| note_cards(&mut col, *nid)[0].id)
            .collect();
        assert_eq!(restored_card_ids, old_card_ids);

        Ok(())
    }

    #[test]
    fn replacing_only_template_respects_template_deck_override() -> Result<()> {
        let mut col = Collection::new();
        let spanish = col.get_or_create_normal_deck("Spanish")?.id;
        let override_deck = col.get_or_create_normal_deck("Override")?.id;

        let mut nt = (*col.get_notetype_by_name("Basic")?.unwrap()).clone();
        let mut note = nt.new_note();
        note.set_field(0, "front")?;
        note.set_field(1, "back")?;
        col.add_note(&mut note, spanish)?;

        nt.add_template("Card 2", "New: {{Front}}", "{{Back}}");
        nt.templates[1].config.target_deck_id = override_deck.0;
        nt.templates.remove(0);
        col.update_notetype(&mut nt, false)?;

        let cards = note_cards(&mut col, note.id);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].deck_id, override_deck);

        Ok(())
    }

    #[test]
    fn removing_only_active_template_and_adding_new_one_keeps_all_notes_with_cards() -> Result<()> {
        let mut col = Collection::new();
        let spanish = col.get_or_create_normal_deck("Spanish")?.id;
        let french = col.get_or_create_normal_deck("French")?.id;

        let mut nt = (*col
            .get_notetype_by_name("Basic (optional reversed card)")?
            .unwrap())
        .clone();
        let mut with_reverse = nt.new_note();
        with_reverse.set_field(0, "front 1")?;
        with_reverse.set_field(1, "back 1")?;
        with_reverse.set_field(2, "y")?;
        col.add_note(&mut with_reverse, spanish)?;

        let mut without_reverse = nt.new_note();
        without_reverse.set_field(0, "front 2")?;
        without_reverse.set_field(1, "back 2")?;
        col.add_note(&mut without_reverse, french)?;

        // Save 1: remove Card 1; the note without Add Reverse loses its only card.
        nt.templates.remove(0);
        col.update_notetype(&mut nt, false)?;

        let rev_cards = note_cards(&mut col, with_reverse.id);
        assert_eq!(rev_cards.len(), 1);
        assert_eq!(rev_cards[0].template_idx, 0);
        assert_eq!(rev_cards[0].deck_id, spanish);

        let no_rev_cards = note_cards(&mut col, without_reverse.id);
        assert_eq!(no_rev_cards.len(), 1);
        assert_eq!(no_rev_cards[0].template_idx, 0);
        assert_eq!(no_rev_cards[0].deck_id, french);

        let empty = col.empty_cards()?;
        let empty_for_nt = empty
            .iter()
            .find(|(id, _)| *id == nt.id)
            .map(|(_, notes)| notes.as_slice())
            .unwrap_or(&[]);
        assert_eq!(empty_for_nt.len(), 1);
        assert_eq!(empty_for_nt[0].nid, without_reverse.id);

        // Save 2: reload after Save 1, add a new card type; both notes receive card ord
        // 1 in their original deck.
        let mut nt = (*col.get_notetype(nt.id)?.unwrap()).clone();
        nt.add_template("Card 2", "{{Front}}", "{{Back}}");
        col.update_notetype(&mut nt, false)?;

        let rev_cards = note_cards(&mut col, with_reverse.id);
        assert_eq!(rev_cards.len(), 2);
        assert_eq!(rev_cards[1].template_idx, 1);
        assert_eq!(rev_cards[1].deck_id, spanish);

        let no_rev_cards = note_cards(&mut col, without_reverse.id);
        assert_eq!(no_rev_cards.len(), 2);
        assert_eq!(no_rev_cards[1].template_idx, 1);
        assert_eq!(no_rev_cards[1].deck_id, french);

        Ok(())
    }

    #[test]
    fn updating_templates_generates_cards_for_preexisting_cardless_note() -> Result<()> {
        let mut col = Collection::new();
        let spanish = col.get_or_create_normal_deck("Spanish")?.id;

        let mut nt = (*col.get_notetype_by_name("Basic")?.unwrap()).clone();
        let mut note = nt.new_note();
        note.set_field(0, "front")?;
        note.set_field(1, "back")?;
        col.add_note(&mut note, spanish)?;

        let cid = note_cards(&mut col, note.id)[0].id;
        col.storage.remove_card(cid)?;
        assert!(note_cards(&mut col, note.id).is_empty());

        nt.add_template("Card 2", "{{Front}} 2", "{{Back}}");
        col.update_notetype(&mut nt, false)?;

        let cards = note_cards(&mut col, note.id);
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].template_idx, 0);
        assert_eq!(cards[0].deck_id, spanish);
        assert_eq!(cards[1].template_idx, 1);
        assert_eq!(cards[1].deck_id, spanish);

        Ok(())
    }

    #[test]
    fn replacing_template_with_surviving_sibling_uses_surviving_card_deck() -> Result<()> {
        let mut col = Collection::new();
        let spanish = col.get_or_create_normal_deck("Spanish")?.id;
        let french = col.get_or_create_normal_deck("French")?.id;

        let mut nt = (*col
            .get_notetype_by_name("Basic (and reversed card)")?
            .unwrap())
        .clone();
        let mut note = nt.new_note();
        note.set_field(0, "front")?;
        note.set_field(1, "back")?;
        col.add_note(&mut note, spanish)?;

        let ord1_id = note_cards(&mut col, note.id)[1].id;
        col.set_deck(&[ord1_id], french)?;

        nt.add_template("Card 3", "{{Front}} 3", "{{Back}}");
        nt.templates.remove(0);
        col.update_notetype(&mut nt, false)?;

        let cards = note_cards(&mut col, note.id);
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].id, ord1_id);
        assert_eq!(cards[0].template_idx, 0);
        assert_eq!(cards[0].deck_id, french);
        assert_eq!(cards[1].template_idx, 1);
        assert_eq!(cards[1].deck_id, french);

        Ok(())
    }
}
