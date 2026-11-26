// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

use std::io::Read;
use std::net::IpAddr;

use axum::extract::Multipart;
use bytes::Buf;
use bytes::Bytes;
use flate2::read::GzDecoder;
use tokio::task::spawn_blocking;

use crate::sync::error::HttpResult;
use crate::sync::error::OrHttpErr;
use crate::sync::request::RawSyncBody;
use crate::sync::request::RawSyncRequest;
use crate::sync::version::SyncVersion;
use crate::sync::version::SYNC_VERSION_10_V2_TIMEZONE;

impl RawSyncRequest {
    pub(super) async fn from_multipart(
        mut multi: Multipart,
        ip: IpAddr,
    ) -> HttpResult<RawSyncRequest> {
        let mut host_key = String::new();
        let mut session_key = String::new();
        let mut media_client_version = None;
        let mut compressed = false;
        let mut data = None;
        while let Some(field) = multi
            .next_field()
            .await
            .or_bad_request("invalid multipart")?
        {
            match field.name() {
                Some("c") => {
                    // normal syncs should always be compressed, but media syncs may compress the
                    // zip instead
                    let c = field.text().await.or_bad_request("malformed c")?;
                    compressed = c != "0";
                }
                Some("k") | Some("sk") => {
                    host_key = field.text().await.or_bad_request("malformed (s)k")?;
                }
                Some("s") => session_key = field.text().await.or_bad_request("malformed s")?,
                Some("v") => {
                    media_client_version = Some(field.text().await.or_bad_request("malformed v")?)
                }
                Some("data") => {
                    data = Some(
                        field
                            .bytes()
                            .await
                            .or_bad_request("missing data for multi")?,
                    )
                }
                _ => {}
            }
        }
        Ok(Self {
            ip,
            sync_key: host_key,
            session_key,
            media_client_version,
            // may be lower - the old protocol didn't provide the version on every request
            sync_version: SyncVersion(SYNC_VERSION_10_V2_TIMEZONE),
            client_version: String::new(),
            body: RawSyncBody::Multipart {
                data: data.unwrap_or_default(),
                compressed,
            },
        })
    }
}

/// Decompresses at most `max_uncompressed_bytes`; anything beyond that is
/// discarded.
pub async fn decode_gzipped_data(data: Bytes, max_uncompressed_bytes: u64) -> HttpResult<Vec<u8>> {
    // actix uses this threshold, so presumably they've measured
    if data.len() < 2049 {
        decode_gzipped_data_inner(data, max_uncompressed_bytes)
    } else {
        spawn_blocking(move || decode_gzipped_data_inner(data, max_uncompressed_bytes))
            .await
            .or_internal_err("decode gzip join")?
    }
}

fn decode_gzipped_data_inner(data: Bytes, max_uncompressed_bytes: u64) -> HttpResult<Vec<u8>> {
    let mut gz = GzDecoder::new(data.reader()).take(max_uncompressed_bytes);
    let mut data = Vec::new();
    gz.read_to_end(&mut data).or_bad_request("invalid gzip")?;
    Ok(data)
}
