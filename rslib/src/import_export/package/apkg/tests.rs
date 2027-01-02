// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

#![cfg(test)]

use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::io::Write;
use std::path::Path;

use anki_io::read_file;
use anki_io::write_file;
use anki_proto::import_export::ImportAnkiPackageOptions;

use crate::import_export::package::ExportAnkiPackageOptions;
use crate::import_export::ImportError;
use crate::media::files::sha1_of_data;
use crate::media::MediaManager;
use crate::prelude::*;
use crate::search::SearchNode;
use crate::sync::media::MAX_INDIVIDUAL_MEDIA_FILE_SIZE;
use crate::tests::open_fs_test_collection;
use crate::tests::DeckAdder;
use crate::tests::NoteAdder;

const SAMPLE_JPG: &str = "sample.jpg";
const SAMPLE_MP3: &str = "sample.mp3";
const SAMPLE_JS: &str = "_sample.js";
const JPG_DATA: &[u8] = b"1";
const MP3_DATA: &[u8] = b"2";
const JS_DATA: &[u8] = b"3";
const EXISTING_MP3_DATA: &[u8] = b"4";

#[test]
fn roundtrip() {
    roundtrip_inner(true);
    roundtrip_inner(false);
}

fn roundtrip_inner(legacy: bool) {
    let (mut src_col, src_tempdir) = open_fs_test_collection("src");
    let (mut target_col, _target_tempdir) = open_fs_test_collection("target");
    let apkg_path = src_tempdir.path().join("test.apkg");

    let (main_deck, sibling_deck) = src_col.add_sample_decks();
    let notetype = src_col.add_sample_notetype();
    let note = src_col.add_sample_note(&main_deck, &sibling_deck, &notetype);
    src_col.add_sample_media();
    target_col.add_conflicting_media();

    src_col
        .export_apkg(
            &apkg_path,
            ExportAnkiPackageOptions {
                with_scheduling: true,
                with_deck_configs: true,
                with_media: true,
                legacy,
            },
            SearchNode::from_deck_name("parent::sample"),
            None,
        )
        .unwrap();
    target_col
        .import_apkg(&apkg_path, ImportAnkiPackageOptions::default())
        .unwrap();

    target_col.assert_decks();
    target_col.assert_notetype(&notetype);
    target_col.assert_note_and_media(&note);

    target_col.undo().unwrap();
    target_col.assert_empty();
}

impl Collection {
    fn add_sample_decks(&mut self) -> (Deck, Deck) {
        let sample = self.add_named_deck("parent\x1fsample");
        self.add_named_deck("parent\x1fsample\x1fchild");
        let siblings = self.add_named_deck("siblings");

        (sample, siblings)
    }

    fn add_named_deck(&mut self, name: &str) -> Deck {
        let mut deck = Deck::new_normal();
        deck.name = NativeDeckName::from_native_str(name);
        self.add_deck(&mut deck).unwrap();
        deck
    }

    fn add_sample_notetype(&mut self) -> Notetype {
        let mut nt = Notetype {
            name: "sample".into(),
            ..Default::default()
        };
        nt.add_field("sample");
        nt.add_template("sample1", "{{sample}}", "<script src=_sample.js></script>");
        nt.add_template("sample2", "{{sample}}2", "");
        self.add_notetype(&mut nt, true).unwrap();
        nt
    }

    fn add_sample_note(
        &mut self,
        main_deck: &Deck,
        sibling_decks: &Deck,
        notetype: &Notetype,
    ) -> Note {
        let mut sample = notetype.new_note();
        sample.fields_mut()[0] = format!("<img src='{SAMPLE_JPG}'> [sound:{SAMPLE_MP3}]");
        sample.tags = vec!["sample".into()];
        self.add_note(&mut sample, main_deck.id).unwrap();

        let card = self
            .storage
            .get_card_by_ordinal(sample.id, 1)
            .unwrap()
            .unwrap();
        self.set_deck(&[card.id], sibling_decks.id).unwrap();

        sample
    }

    fn add_sample_media(&self) {
        self.add_media(&[
            (SAMPLE_JPG, JPG_DATA),
            (SAMPLE_MP3, MP3_DATA),
            (SAMPLE_JS, JS_DATA),
        ]);
    }

    fn add_conflicting_media(&mut self) {
        let mut file = File::create(self.media_folder.join(SAMPLE_MP3)).unwrap();
        file.write_all(EXISTING_MP3_DATA).unwrap();
    }

    fn assert_decks(&mut self) {
        let existing_decks: HashSet<_> = self
            .get_all_deck_names(true)
            .unwrap()
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        for deck in ["parent", "parent::sample", "siblings"] {
            assert!(existing_decks.contains(deck));
        }
        assert!(!existing_decks.contains("parent::sample::child"));
    }

    fn assert_notetype(&mut self, notetype: &Notetype) {
        assert!(self.get_notetype(notetype.id).unwrap().is_some());
    }

    fn assert_note_and_media(&mut self, note: &Note) {
        let sha1 = sha1_of_data(MP3_DATA);
        let new_mp3_name = format!("sample-{}.mp3", hex::encode(sha1));
        let csums = MediaManager::new(&self.media_folder, &self.media_db)
            .unwrap()
            .all_checksums_as_is();

        for (fname, orig_data) in [
            (SAMPLE_JPG, JPG_DATA),
            (SAMPLE_MP3, EXISTING_MP3_DATA),
            (new_mp3_name.as_str(), MP3_DATA),
            (SAMPLE_JS, JS_DATA),
        ] {
            // data should have been copied correctly
            assert_eq!(read_file(self.media_folder.join(fname)).unwrap(), orig_data);
            // and checksums in media db should be valid
            assert_eq!(*csums.get(fname).unwrap(), sha1_of_data(orig_data));
        }

        let imported_note = self.storage.get_note(note.id).unwrap().unwrap();
        assert!(imported_note.fields()[0].contains(&new_mp3_name));
    }

    fn assert_empty(&self) {
        assert!(self.get_all_deck_names(true).unwrap().is_empty());
        assert!(self.storage.get_all_note_ids().unwrap().is_empty());
        assert!(self.storage.get_all_card_ids().unwrap().is_empty());
        assert!(self.storage.all_tags().unwrap().is_empty());
    }
}

fn export_and_reimport_with_fsrs_params(with_scheduling: bool) -> DeckConfig {
    let (mut src_col, src_tempdir) = open_fs_test_collection("src");
    let (mut target_col, _target_tempdir) = open_fs_test_collection("target");
    let apkg_path = src_tempdir.path().join("fsrs.apkg");

    let deck = DeckAdder::new("fsrs-deck")
        .with_config(|c| {
            c.name = "fsrs-config".into();
            c.inner.fsrs_params_4 = vec![0.1; 17];
            c.inner.fsrs_params_5 = vec![0.2; 19];
            c.inner.fsrs_params_6 = vec![0.3; 21];
        })
        .add(&mut src_col);
    NoteAdder::basic(&mut src_col)
        .deck(deck.id)
        .add(&mut src_col);

    src_col
        .export_apkg(
            &apkg_path,
            ExportAnkiPackageOptions {
                with_scheduling,
                with_deck_configs: true,
                with_media: false,
                legacy: false,
            },
            SearchNode::WholeCollection,
            None,
        )
        .unwrap();
    target_col
        .import_apkg(
            &apkg_path,
            ImportAnkiPackageOptions {
                with_scheduling: true,
                with_deck_configs: true,
                ..Default::default()
            },
        )
        .unwrap();

    target_col
        .storage
        .all_deck_config()
        .unwrap()
        .into_iter()
        .find(|c| c.name == "fsrs-config")
        .expect("custom config should have been imported")
}

#[test]
fn fsrs_params_preserved_on_export_with_scheduling() {
    let conf = export_and_reimport_with_fsrs_params(true);
    assert_eq!(conf.inner.fsrs_params_4.len(), 17);
    assert_eq!(conf.inner.fsrs_params_5.len(), 19);
    assert_eq!(conf.inner.fsrs_params_6.len(), 21);
}

#[test]
fn fsrs_params_stripped_on_export_without_scheduling() {
    let conf = export_and_reimport_with_fsrs_params(false);
    assert!(conf.inner.fsrs_params_4.is_empty());
    assert!(conf.inner.fsrs_params_5.is_empty());
    assert!(conf.inner.fsrs_params_6.is_empty());
}

#[test]
fn invalid_package_returns_import_error() {
    let (mut col, tempdir) = open_fs_test_collection("target");
    let apkg_path = tempdir.path().join("invalid.apkg");
    write_file(&apkg_path, b"not a zip archive").unwrap();

    let error = col
        .import_apkg(&apkg_path, ImportAnkiPackageOptions::default())
        .unwrap_err();

    assert_eq!(
        error,
        AnkiError::ImportError {
            source: ImportError::Corrupt
        }
    );
}

fn create_sparse_file(path: &Path, prefix: &[u8], len: u64) {
    let mut file = File::create(path).unwrap();
    file.write_all(prefix).unwrap();
    file.set_len(len).unwrap();
}

fn read_file_prefix(path: &Path, len: usize) -> Vec<u8> {
    let mut file = File::open(path).unwrap();
    let mut buf = vec![0; len];
    file.read_exact(&mut buf).unwrap();
    buf
}

fn assert_preserves_oversized_untracked_media_file(legacy: bool) {
    let (mut src_col, src_tempdir) = open_fs_test_collection("src");
    let (mut target_col, _target_tempdir) = open_fs_test_collection("target");
    let apkg_path = src_tempdir.path().join("oversized.apkg");

    let (main_deck, sibling_deck) = src_col.add_sample_decks();
    let notetype = src_col.add_sample_notetype();
    let note = src_col.add_sample_note(&main_deck, &sibling_deck, &notetype);
    src_col.add_sample_media();

    let large_size = MAX_INDIVIDUAL_MEDIA_FILE_SIZE as u64 + 1;
    let existing_prefix = b"EXISTING_LARGE_MEDIA";
    let existing_path = target_col.media_folder.join(SAMPLE_MP3);
    create_sparse_file(&existing_path, existing_prefix, large_size);

    src_col
        .export_apkg(
            &apkg_path,
            ExportAnkiPackageOptions {
                with_scheduling: true,
                with_deck_configs: true,
                with_media: true,
                legacy,
            },
            SearchNode::from_deck_name("parent::sample"),
            None,
        )
        .unwrap();
    target_col
        .import_apkg(&apkg_path, ImportAnkiPackageOptions::default())
        .unwrap();

    assert_eq!(existing_path.metadata().unwrap().len(), large_size);
    assert_eq!(
        read_file_prefix(&existing_path, existing_prefix.len()),
        existing_prefix
    );

    let sha1 = sha1_of_data(MP3_DATA);
    let new_mp3_name = format!("sample-{}.mp3", hex::encode(sha1));
    assert_eq!(
        read_file(target_col.media_folder.join(&new_mp3_name)).unwrap(),
        MP3_DATA
    );
    let csums = MediaManager::new(&target_col.media_folder, &target_col.media_db)
        .unwrap()
        .all_checksums_as_is();
    assert_eq!(*csums.get(&new_mp3_name).unwrap(), sha1);

    let imported_note = target_col.storage.get_note(note.id).unwrap().unwrap();
    assert!(imported_note.fields()[0].contains(&new_mp3_name));
}

#[test]
fn import_preserves_oversized_untracked_media_file() {
    assert_preserves_oversized_untracked_media_file(false);
    assert_preserves_oversized_untracked_media_file(true);
}

#[test]
fn import_preserves_oversized_media_on_case_only_collision() {
    let (mut src_col, src_tempdir) = open_fs_test_collection("src");
    let (mut target_col, _target_tempdir) = open_fs_test_collection("target");
    let apkg_path = src_tempdir.path().join("case_collision.apkg");

    let imported_data = b"small clip";
    let deck = DeckAdder::new("case-deck").add(&mut src_col);
    let note = NoteAdder::basic(&mut src_col)
        .deck(deck.id)
        .fields(&["[sound:lecture1.mp4]", ""])
        .add(&mut src_col);
    src_col.add_media(&[("lecture1.mp4", imported_data)]);

    let large_size = MAX_INDIVIDUAL_MEDIA_FILE_SIZE as u64 + 1;
    let existing_prefix = b"LARGE_VIDEO";
    let existing_path = target_col.media_folder.join("Lecture1.mp4");
    create_sparse_file(&existing_path, existing_prefix, large_size);

    src_col
        .export_apkg(
            &apkg_path,
            ExportAnkiPackageOptions {
                with_scheduling: true,
                with_deck_configs: true,
                with_media: true,
                legacy: false,
            },
            SearchNode::WholeCollection,
            None,
        )
        .unwrap();
    target_col
        .import_apkg(&apkg_path, ImportAnkiPackageOptions::default())
        .unwrap();

    assert_eq!(existing_path.metadata().unwrap().len(), large_size);
    assert_eq!(
        read_file_prefix(&existing_path, existing_prefix.len()),
        existing_prefix
    );

    let sha1 = sha1_of_data(imported_data);
    let remapped_name = format!("lecture1-{}.mp4", hex::encode(sha1));
    assert_eq!(
        read_file(target_col.media_folder.join(&remapped_name)).unwrap(),
        imported_data
    );
    let imported_note = target_col.storage.get_note(note.id).unwrap().unwrap();
    assert!(imported_note.fields()[0].contains(&remapped_name));
}

#[test]
fn import_skips_static_file_when_oversized_local_file_exists() {
    let (mut src_col, src_tempdir) = open_fs_test_collection("src");
    let (mut target_col, _target_tempdir) = open_fs_test_collection("target");
    let apkg_path = src_tempdir.path().join("static_oversized.apkg");

    let imported_data = b"imported script";
    let mut nt = Notetype {
        name: "static-nt".into(),
        ..Default::default()
    };
    nt.add_field("Front");
    nt.add_template("Card 1", "{{Front}}", "<script src=_large.js></script>");
    src_col.add_notetype(&mut nt, true).unwrap();
    let deck = DeckAdder::new("static-deck").add(&mut src_col);
    let mut note = nt.new_note();
    note.fields_mut()[0] = "hello".into();
    src_col.add_note(&mut note, deck.id).unwrap();
    src_col.add_media(&[("_large.js", imported_data)]);

    let large_size = MAX_INDIVIDUAL_MEDIA_FILE_SIZE as u64 + 1;
    let existing_prefix = b"LOCAL_LARGE_SCRIPT";
    let existing_path = target_col.media_folder.join("_large.js");
    create_sparse_file(&existing_path, existing_prefix, large_size);

    src_col
        .export_apkg(
            &apkg_path,
            ExportAnkiPackageOptions {
                with_scheduling: true,
                with_deck_configs: true,
                with_media: true,
                legacy: false,
            },
            SearchNode::WholeCollection,
            None,
        )
        .unwrap();
    target_col
        .import_apkg(&apkg_path, ImportAnkiPackageOptions::default())
        .unwrap();

    assert_eq!(existing_path.metadata().unwrap().len(), large_size);
    assert_eq!(
        read_file_prefix(&existing_path, existing_prefix.len()),
        existing_prefix
    );
    let remapped_name = format!("_large-{}.js", hex::encode(sha1_of_data(imported_data)));
    assert!(!target_col.media_folder.join(remapped_name).exists());
}

#[test]
fn import_handles_zero_byte_untracked_local_media() {
    let (mut src_col, src_tempdir) = open_fs_test_collection("src");
    let (mut target_col, _target_tempdir) = open_fs_test_collection("target");
    let apkg_path = src_tempdir.path().join("zero_byte.apkg");

    let deck = DeckAdder::new("zero-deck").add(&mut src_col);
    let conflicting_note = NoteAdder::basic(&mut src_col)
        .deck(deck.id)
        .fields(&["[sound:sample.mp3]", ""])
        .add(&mut src_col);
    let identical_note = NoteAdder::basic(&mut src_col)
        .deck(deck.id)
        .fields(&["[sound:empty.mp3]", ""])
        .add(&mut src_col);
    src_col.add_media(&[(SAMPLE_MP3, MP3_DATA), ("empty.mp3", b"")]);

    let existing_conflict = target_col.media_folder.join(SAMPLE_MP3);
    let existing_empty = target_col.media_folder.join("empty.mp3");
    write_file(&existing_conflict, b"").unwrap();
    write_file(&existing_empty, b"").unwrap();

    src_col
        .export_apkg(
            &apkg_path,
            ExportAnkiPackageOptions {
                with_scheduling: true,
                with_deck_configs: true,
                with_media: true,
                legacy: false,
            },
            SearchNode::WholeCollection,
            None,
        )
        .unwrap();
    target_col
        .import_apkg(&apkg_path, ImportAnkiPackageOptions::default())
        .unwrap();

    assert_eq!(existing_conflict.metadata().unwrap().len(), 0);
    let remapped_mp3 = format!("sample-{}.mp3", hex::encode(sha1_of_data(MP3_DATA)));
    assert_eq!(
        read_file(target_col.media_folder.join(&remapped_mp3)).unwrap(),
        MP3_DATA
    );
    let imported_conflict = target_col
        .storage
        .get_note(conflicting_note.id)
        .unwrap()
        .unwrap();
    assert!(imported_conflict.fields()[0].contains(&remapped_mp3));

    assert_eq!(existing_empty.metadata().unwrap().len(), 0);
    let unexpected_empty = format!("empty-{}.mp3", hex::encode(sha1_of_data(b"")));
    assert!(!target_col.media_folder.join(unexpected_empty).exists());
    let imported_identical = target_col
        .storage
        .get_note(identical_note.id)
        .unwrap()
        .unwrap();
    assert_eq!(imported_identical.fields()[0], "[sound:empty.mp3]");
}
