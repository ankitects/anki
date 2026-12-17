// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

use anki_io::atomic_rename;
use anki_io::new_tempfile_in_parent_of;
use anki_io::read_file;
use reqwest::Client;
use tokio::io::BufWriter;

use crate::collection::CollectionBuilder;
use crate::prelude::*;
use crate::storage::SchemaVersion;
use crate::sync::collection::protocol::EmptyInput;
use crate::sync::error::HttpResult;
use crate::sync::error::OrHttpErr;
use crate::sync::http_client::HttpSyncClient;
use crate::sync::login::SyncAuth;

impl Collection {
    /// Download collection from AnkiWeb. Caller must re-open afterwards.
    pub async fn full_download(self, auth: SyncAuth, client: Client) -> Result<()> {
        self.full_download_with_server(HttpSyncClient::new(auth, client))
            .await
    }

    // pub for tests
    pub(super) async fn full_download_with_server(self, server: HttpSyncClient) -> Result<()> {
        let col_path = self.col_path.clone();
        let _col_folder = col_path.parent().or_invalid("couldn't get col_folder")?;
        let progress = self.new_progress_handler();
        self.close(None)?;
        // stream straight to disk, so large collections don't need to fit in memory
        let temp_file = new_tempfile_in_parent_of(&col_path)?;
        {
            let file = tokio::fs::File::from_std(temp_file.as_file().try_clone()?);
            let mut writer = BufWriter::with_capacity(1024 * 1024, file);
            server
                .download_into_with_progress(EmptyInput::request(), progress, &mut writer)
                .await?;
        }
        // check file ok
        let col = CollectionBuilder::new(temp_file.path())
            .set_check_integrity(true)
            .build()?;
        col.storage.db.execute_batch("update col set ls=mod")?;
        col.close(None)?;
        atomic_rename(temp_file, &col_path, true)?;
        Ok(())
    }
}

/// Returns the server's collection in a schema the client can open. A copy is
/// downgraded, so the server's own collection keeps its latest schema and data.
pub fn server_download(
    col: &mut Option<Collection>,
    schema_version: SchemaVersion,
) -> HttpResult<Vec<u8>> {
    let mut col = col.take().or_internal_err("take col")?;
    col.transact_no_undo(|col| col.storage.increment_usn())
        .or_internal_err("incr usn")?;
    let copy = col
        .close_and_copy_downgraded(schema_version)
        .or_internal_err("downgrade copy")?;
    read_file(copy.path()).or_internal_err("read col")
}
