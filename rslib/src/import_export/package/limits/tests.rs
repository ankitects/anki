// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

//! Packages whose members decode to more data than allowed must be rejected
//! without exhausting memory or disk, and without changing the target.

use std::fs;
use std::fs::File;
use std::io::Read;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;

use anki_proto::import_export::MediaEntries;
use prost::Message;
use tempfile::tempdir;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;
use zip::ZipArchive;
use zip::ZipWriter;

use super::*;
use crate::collection::CollectionBuilder;
use crate::import_export::package::import_colpkg;
use crate::import_export::package::ExportAnkiPackageOptions;
use crate::import_export::package::ImportAnkiPackageOptions;
use crate::search::SearchNode;
use crate::tests::open_fs_test_collection;

const MEDIA_DATA: &[u8] = b"sixteen bytes!!!";
/// Small enough budget that a few MiB of decoded data exceed it, while a
/// legitimate test package still fits.
const SMALL_LIMITS: DecodeLimits = DecodeLimits {
    meta: DecodeLimits::DEFAULT.meta,
    media_list: MIB,
    budget_floor: MIB,
    budget_ratio: 1,
};

// copy_limited

#[test]
fn copy_limited_accepts_data_exactly_at_limit() {
    for zstd in [false, true] {
        let data = encode(&[7u8; 100], zstd);
        let mut out = Vec::new();
        let result = copy_limited(&data[..], &mut out, zstd, 100).unwrap();
        assert_eq!(result, Some(100));
        assert_eq!(out, [7u8; 100]);
    }
}

#[test]
fn copy_limited_rejects_data_one_byte_over_limit_without_writing_past_it() {
    for zstd in [false, true] {
        let data = encode(&[7u8; 101], zstd);
        let mut out = Vec::new();
        let result = copy_limited(&data[..], &mut out, zstd, 100).unwrap();
        assert_eq!(result, None);
        assert!(out.len() <= 100);
    }
}

// APKG

#[test]
fn apkg_import_rejects_meta_larger_than_limit() {
    let src = SourcePackage::apkg(false);
    let bomb = src.with_members(&[("meta", vec![0; 1024 * 1024])]);
    let mut target = ApkgTarget::new();

    assert_eq!(target.import(&bomb).unwrap_err(), too_large());
    target.assert_unchanged();
}

#[test]
fn apkg_import_rejects_media_list_larger_than_limit() {
    let src = SourcePackage::apkg(false);
    let bomb = src.with_members(&[("media", zstd_zeros(2 * MIB))]);
    let mut target = ApkgTarget::new();

    let result = with_test_limits(SMALL_LIMITS, || target.import(&bomb));

    assert_eq!(result.unwrap_err(), too_large());
    target.assert_unchanged();
}

#[test]
fn apkg_import_rejects_collection_exceeding_budget() {
    let src = SourcePackage::apkg(false);
    let bomb = src.with_members(&[("collection.anki21b", zstd_zeros(4 * MIB))]);
    let mut target = ApkgTarget::new();

    let result = with_test_limits(SMALL_LIMITS, || target.import(&bomb));

    assert_eq!(result.unwrap_err(), too_large());
    target.assert_unchanged();
}

#[test]
fn apkg_import_rejects_media_file_larger_than_declared_size() {
    let src = SourcePackage::apkg(false);
    let member = src.member_for("b.jpg");
    let bomb = src.with_members(&[(&member, zstd_zeros(MIB))]);
    let mut target = ApkgTarget::new();

    assert_eq!(target.import(&bomb).unwrap_err(), too_large());
    target.assert_unchanged();
}

#[test]
fn apkg_import_rejects_media_exceeding_budget_when_size_unknown() {
    let src = SourcePackage::apkg(false);
    let member = src.member_for("b.jpg");
    let bomb = src.with_members(&[
        ("media", src.media_list_with_size("b.jpg", 0)),
        (&member, zstd_zeros(4 * MIB)),
    ]);
    let mut target = ApkgTarget::new();

    let result = with_test_limits(SMALL_LIMITS, || target.import(&bomb));

    assert_eq!(result.unwrap_err(), too_large());
    target.assert_unchanged();
}

// COLPKG

#[test]
fn colpkg_import_rejects_collection_exceeding_budget() {
    let src = SourcePackage::colpkg(false, MEDIA_DATA);
    let bomb = src.with_members(&[("collection.anki21b", zstd_zeros(4 * MIB))]);
    let target = ColpkgTarget::new();

    let result = with_test_limits(SMALL_LIMITS, || target.import(&bomb));

    assert_eq!(result.unwrap_err(), too_large());
    target.assert_unchanged();
}

#[test]
fn colpkg_import_rejects_media_file_larger_than_declared_size() {
    let src = SourcePackage::colpkg(false, MEDIA_DATA);
    let member = src.member_for("b.jpg");
    let bomb = src.with_members(&[(&member, zstd_zeros(MIB))]);
    let target = ColpkgTarget::new();

    assert_eq!(target.import(&bomb).unwrap_err(), too_large());
    target.assert_unchanged();
}

#[test]
fn colpkg_import_rejects_media_exceeding_budget_when_size_unknown() {
    let src = SourcePackage::colpkg(false, MEDIA_DATA);
    let member = src.member_for("b.jpg");
    let bomb = src.with_members(&[
        ("media", src.media_list_with_size("b.jpg", 0)),
        (&member, zstd_zeros(4 * MIB)),
    ]);
    let target = ColpkgTarget::new();

    let result = with_test_limits(SMALL_LIMITS, || target.import(&bomb));

    assert_eq!(result.unwrap_err(), too_large());
    target.assert_unchanged();
}

#[test]
fn colpkg_import_rejects_declared_media_sizes_exceeding_budget_before_decoding() {
    let src = SourcePackage::colpkg(false, MEDIA_DATA);
    let bomb = src.with_members(&[("media", src.media_list_with_size("b.jpg", u32::MAX))]);
    let target = ColpkgTarget::new();

    let result = with_test_limits(SMALL_LIMITS, || target.import(&bomb));

    assert_eq!(result.unwrap_err(), too_large());
    target.assert_unchanged();
}

#[test]
fn legacy_colpkg_import_rejects_media_exceeding_budget() {
    let big_media = vec![0; 4 * MIB as usize];
    let src = SourcePackage::colpkg(true, &big_media);
    let target = ColpkgTarget::new();

    let result = with_test_limits(SMALL_LIMITS, || target.import(&src.path));

    assert_eq!(result.unwrap_err(), too_large());
    target.assert_unchanged();
}

#[test]
fn colpkg_import_accepts_media_with_unknown_size_within_budget() {
    let src = SourcePackage::colpkg(false, MEDIA_DATA);
    let package = src.with_members(&[("media", src.media_list_with_size("b.jpg", 0))]);
    let target = ColpkgTarget::new();

    with_test_limits(SMALL_LIMITS, || target.import(&package)).unwrap();

    assert_eq!(fs::read(target.media.join("b.jpg")).unwrap(), MEDIA_DATA);
}

// helpers

fn encode(data: &[u8], zstd: bool) -> Vec<u8> {
    if zstd {
        zstd::encode_all(data, 0).unwrap()
    } else {
        data.to_vec()
    }
}

fn zstd_zeros(len: u64) -> Vec<u8> {
    encode(&vec![0; len as usize], true)
}

fn add_sample_content(col: &mut Collection, media: &[u8]) {
    let notetype = col.get_notetype_by_name("Basic").unwrap().unwrap();
    let mut note = notetype.new_note();
    note.set_field(0, "<img src=a.jpg><img src=b.jpg>").unwrap();
    col.add_note(&mut note, DeckId(1)).unwrap();
    let mgr = col.media().unwrap();
    mgr.add_file("a.jpg", MEDIA_DATA).unwrap();
    mgr.add_file("b.jpg", media).unwrap();
}

/// A legitimately exported package with a note referencing a.jpg and b.jpg.
struct SourcePackage {
    dir: TempDir,
    path: PathBuf,
}

impl SourcePackage {
    fn apkg(legacy: bool) -> Self {
        let (mut col, dir) = open_fs_test_collection("src");
        add_sample_content(&mut col, MEDIA_DATA);
        let path = dir.path().join("src.apkg");
        col.export_apkg(
            &path,
            ExportAnkiPackageOptions {
                with_scheduling: false,
                with_deck_configs: false,
                with_media: true,
                legacy,
            },
            SearchNode::WholeCollection,
            None,
        )
        .unwrap();
        Self { dir, path }
    }

    fn colpkg(legacy: bool, b_jpg: &[u8]) -> Self {
        let (mut col, dir) = open_fs_test_collection("src");
        add_sample_content(&mut col, b_jpg);
        let path = dir.path().join("src.colpkg");
        col.export_colpkg(&path, true, legacy).unwrap();
        Self { dir, path }
    }

    fn archive(&self) -> ZipArchive<File> {
        ZipArchive::new(File::open(&self.path).unwrap()).unwrap()
    }

    fn media_entries(&self) -> MediaEntries {
        let mut archive = self.archive();
        let mut buf = Vec::new();
        archive
            .by_name("media")
            .unwrap()
            .read_to_end(&mut buf)
            .unwrap();
        MediaEntries::decode(&*zstd::decode_all(&*buf).unwrap()).unwrap()
    }

    /// Name of the archive member holding the media file `name`.
    fn member_for(&self, name: &str) -> String {
        self.media_entries()
            .entries
            .iter()
            .position(|entry| entry.name == name)
            .unwrap()
            .to_string()
    }

    /// The media list, with the declared size of `name` replaced.
    fn media_list_with_size(&self, name: &str, size: u32) -> Vec<u8> {
        let mut entries = self.media_entries();
        for entry in &mut entries.entries {
            if entry.name == name {
                entry.size = size;
            }
        }
        encode(&entries.encode_to_vec(), true)
    }

    /// A copy of this package with the given members replaced.
    fn with_members(&self, members: &[(&str, Vec<u8>)]) -> PathBuf {
        let path = self.dir.path().join("modified.pkg");
        let mut writer = ZipWriter::new(File::create(&path).unwrap());
        let mut archive = self.archive();
        for i in 0..archive.len() {
            let file = archive.by_index_raw(i).unwrap();
            let name = file.name().unwrap().to_string();
            if !members.iter().any(|(member, _)| *member == name) {
                writer.raw_copy_file(file).unwrap();
            }
        }
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in members {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
        path
    }
}

/// An empty collection to import an APKG into.
struct ApkgTarget {
    col: Collection,
    _dir: TempDir,
}

impl ApkgTarget {
    fn new() -> Self {
        let (col, _dir) = open_fs_test_collection("target");
        Self { col, _dir }
    }

    fn import(&mut self, package: &Path) -> Result<()> {
        self.col
            .import_apkg(package, ImportAnkiPackageOptions::default())
            .map(|_| ())
    }

    fn assert_unchanged(&self) {
        let notes: u32 = self
            .col
            .storage
            .db_scalar("select count() from notes")
            .unwrap();
        assert_eq!(notes, 0);
        assert_eq!(dir_listing(&self.col.media_folder), Vec::<String>::new());
    }
}

/// An existing collection, with one media file, to restore a COLPKG over.
struct ColpkgTarget {
    _dir: TempDir,
    dir: PathBuf,
    col_path: PathBuf,
    media: PathBuf,
    media_db: PathBuf,
    original_col: Vec<u8>,
    original_listing: Vec<String>,
    original_media_listing: Vec<String>,
}

impl ColpkgTarget {
    fn new() -> Self {
        let _dir = tempdir().unwrap();
        let dir = _dir.path().to_path_buf();
        let col_path = dir.join("target.anki2");
        let col = CollectionBuilder::new(&col_path)
            .with_desktop_media_paths()
            .build()
            .unwrap();
        col.media()
            .unwrap()
            .add_file("existing.jpg", b"keep")
            .unwrap();
        col.close(None).unwrap();
        let media = dir.join("target.media");
        let media_db = dir.join("target.mdb");
        Self {
            original_col: fs::read(&col_path).unwrap(),
            original_listing: dir_listing(&dir),
            original_media_listing: dir_listing(&media),
            _dir,
            dir,
            col_path,
            media,
            media_db,
        }
    }

    fn import(&self, package: &Path) -> Result<()> {
        let progress = Collection::new().new_progress_handler();
        import_colpkg(
            package.to_str().unwrap(),
            self.col_path.to_str().unwrap(),
            &self.media,
            &self.media_db,
            progress,
        )
    }

    fn assert_unchanged(&self) {
        assert_eq!(fs::read(&self.col_path).unwrap(), self.original_col);
        assert_eq!(dir_listing(&self.dir), self.original_listing);
        assert_eq!(dir_listing(&self.media), self.original_media_listing);
        assert_eq!(fs::read(self.media.join("existing.jpg")).unwrap(), b"keep");
    }
}

fn dir_listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}
