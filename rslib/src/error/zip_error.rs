// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

use anki_io::FileIoError;
use anki_io::FileOp;

use crate::error::SyncErrorKind;
use crate::import_export::ImportError;
use crate::prelude::*;

pub(crate) trait ZipResultExt<T> {
    fn or_sync_error(self) -> Result<T>;
    fn or_import_error(self) -> Result<T>;
    fn or_export_error(self, path: impl AsRef<std::path::Path>) -> Result<T>;
}

impl<T> ZipResultExt<T> for zip::result::ZipResult<T> {
    fn or_sync_error(self) -> Result<T> {
        self.map_err(|err| AnkiError::sync_error(err.to_string(), SyncErrorKind::Other))
    }

    fn or_import_error(self) -> Result<T> {
        self.map_err(|_| AnkiError::ImportError {
            source: ImportError::Corrupt,
        })
    }

    fn or_export_error(self, path: impl AsRef<std::path::Path>) -> Result<T> {
        self.map_err(|err| {
            FileIoError {
                path: path.as_ref().to_path_buf(),
                op: FileOp::Write,
                source: std::io::Error::from(err),
            }
            .into()
        })
    }
}
