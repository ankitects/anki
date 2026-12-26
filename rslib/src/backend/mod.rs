// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

mod adding;
mod ankidroid;
mod ankihub;
mod ankiweb;
mod card_rendering;
mod collection;
mod config;
pub(crate) mod dbproxy;
mod error;
mod github;
mod i18n;
mod import_export;
mod media;
mod ops;
mod sync;

use std::ops::Deref;
use std::result;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::thread::JoinHandle;

use futures::future::AbortHandle;
use prost::Message;
use reqwest::Client;
use tokio::runtime;
use tokio::runtime::Runtime;

use crate::backend::dbproxy::db_command_bytes;
use crate::backend::sync::SyncState;
use crate::prelude::*;
use crate::progress::Progress;
use crate::progress::ProgressState;
use crate::progress::ThrottlingProgressHandler;

#[derive(Clone)]
#[repr(transparent)]
pub struct Backend(Arc<BackendInner>);

impl Deref for Backend {
    type Target = BackendInner;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

pub struct BackendInner {
    col: Mutex<Option<Collection>>,
    pub(crate) tr: I18n,
    server: bool,
    sync_abort: Mutex<Option<AbortHandle>>,
    progress_state: Arc<Mutex<ProgressState>>,
    runtime: OnceLock<Runtime>,
    state: Mutex<BackendState>,
    backup_task: Mutex<Option<JoinHandle<Result<()>>>>,
    media_sync_task: Mutex<Option<JoinHandle<Result<()>>>>,
    web_client: Mutex<Option<Client>>,
    #[cfg(feature = "rustls")]
    tls_settings: Mutex<TlsSettings>,
}

#[cfg(feature = "rustls")]
#[derive(Default, Clone)]
struct TlsSettings {
    root_certificate: Option<reqwest::Certificate>,
    client_identity: Option<reqwest::Identity>,
}

#[derive(Default)]
struct BackendState {
    sync: SyncState,
}

pub fn init_backend(init_msg: &[u8]) -> result::Result<Backend, String> {
    let input: anki_proto::backend::BackendInit =
        match anki_proto::backend::BackendInit::decode(init_msg) {
            Ok(req) => req,
            Err(_) => return Err("couldn't decode init request".into()),
        };

    let tr = I18n::new(&input.preferred_langs);

    Ok(Backend::new(tr, input.server))
}

impl Backend {
    pub fn new(tr: I18n, server: bool) -> Backend {
        Backend(Arc::new(BackendInner {
            col: Mutex::new(None),
            tr,
            server,
            sync_abort: Mutex::new(None),
            progress_state: Arc::new(Mutex::new(ProgressState {
                want_abort: false,
                last_progress: None,
            })),
            runtime: OnceLock::new(),
            state: Mutex::new(BackendState::default()),
            backup_task: Mutex::new(None),
            media_sync_task: Mutex::new(None),
            web_client: Mutex::new(None),
            #[cfg(feature = "rustls")]
            tls_settings: Mutex::new(TlsSettings::default()),
        }))
    }

    pub fn i18n(&self) -> &I18n {
        &self.tr
    }

    pub fn run_db_command_bytes(&self, input: &[u8]) -> result::Result<Vec<u8>, Vec<u8>> {
        self.db_command(input).map_err(|err| {
            let backend_err = err.into_protobuf(&self.tr);
            let mut bytes = Vec::new();
            backend_err.encode(&mut bytes).unwrap();
            bytes
        })
    }

    /// If collection is open, run the provided closure while holding
    /// the mutex.
    /// If collection is not open, return an error.
    pub(crate) fn with_col<F, T>(&self, func: F) -> Result<T>
    where
        F: FnOnce(&mut Collection) -> Result<T>,
    {
        func(
            self.col
                .lock()
                .unwrap()
                .as_mut()
                .ok_or(AnkiError::CollectionNotOpen)?,
        )
    }

    fn runtime_handle(&self) -> runtime::Handle {
        self.runtime
            .get_or_init(|| {
                runtime::Builder::new_multi_thread()
                    .worker_threads(1)
                    .enable_all()
                    .build()
                    .unwrap()
            })
            .handle()
            .clone()
    }

    #[cfg(feature = "rustls")]
    fn set_custom_certificate_inner(&self, cert_str: String) -> Result<()> {
        use std::io::Cursor;
        use std::io::Read;

        use reqwest::Certificate;

        if cert_str.is_empty() {
            return self.update_tls_settings(|tls| tls.root_certificate = None);
        }

        if rustls_pemfile::read_all(Cursor::new(cert_str.as_bytes()).by_ref()).count() != 1 {
            return Err(AnkiError::InvalidCertificateFormat);
        }

        let certificate = Certificate::from_pem(cert_str.as_bytes())
            .or(Err(AnkiError::InvalidCertificateFormat))?;
        self.update_tls_settings(|tls| tls.root_certificate = Some(certificate))
    }

    #[cfg(feature = "rustls")]
    fn set_client_certificate_inner(
        &self,
        input: anki_proto::sync::SetClientCertificateRequest,
    ) -> Result<()> {
        if input.certificate.is_empty() && input.private_key.is_empty() {
            return self.update_tls_settings(|tls| tls.client_identity = None);
        }

        let pem = format!("{}\n{}", input.certificate, input.private_key);
        let identity = reqwest::Identity::from_pem(pem.as_bytes())
            .or(Err(AnkiError::InvalidCertificateFormat))?;
        self.update_tls_settings(|tls| tls.client_identity = Some(identity))
    }

    /// Rebuild the web client with the changed settings. If they can't be used,
    /// the previous client and settings are kept.
    #[cfg(feature = "rustls")]
    fn update_tls_settings(&self, change: impl FnOnce(&mut TlsSettings)) -> Result<()> {
        let mut tls_settings = self.tls_settings.lock().unwrap();
        let mut new_settings = tls_settings.clone();
        change(&mut new_settings);

        let mut builder = Client::builder().http1_only();
        if let Some(certificate) = &new_settings.root_certificate {
            builder = builder
                .use_rustls_tls()
                .add_root_certificate(certificate.clone());
        }
        if let Some(identity) = &new_settings.client_identity {
            builder = builder.use_rustls_tls().identity(identity.clone());
        }
        let new_client = builder
            .build()
            .or(Err(AnkiError::InvalidCertificateFormat))?;

        *self.web_client.lock().unwrap() = Some(new_client);
        *tls_settings = new_settings;
        Ok(())
    }

    fn web_client(&self) -> Client {
        // currently limited to http1, as nginx doesn't support http2 proxies
        let mut web_client = self.web_client.lock().unwrap();

        web_client
            .get_or_insert_with(|| Client::builder().http1_only().build().unwrap())
            .clone()
    }

    fn db_command(&self, input: &[u8]) -> Result<Vec<u8>> {
        self.with_col(|col| db_command_bytes(col, input))
    }

    /// Useful for operations that function with a closed collection, such as
    /// a colpkg import. For collection operations, you can use
    /// [Collection::new_progress_handler] instead.
    pub(crate) fn new_progress_handler<P: Into<Progress> + Default + Clone>(
        &self,
    ) -> ThrottlingProgressHandler<P> {
        ThrottlingProgressHandler::new(self.progress_state.clone())
    }
}

#[cfg(all(test, feature = "rustls"))]
mod tests {
    use anki_proto::sync::SetClientCertificateRequest;
    use reqwest::StatusCode;
    use tokio::io::AsyncReadExt;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;
    use tokio_rustls::rustls::server::WebPkiClientVerifier;
    use tokio_rustls::rustls::RootCertStore;
    use tokio_rustls::rustls::ServerConfig;
    use tokio_rustls::TlsAcceptor;

    use super::*;
    use crate::services::BackendSyncService;

    // A self-signed certificate for 127.0.0.1, used by both the server and client.
    const CERT: &str = include_str!("../../tests/support/tls.pem");
    const KEY: &str = include_str!("../../tests/support/tls.key");

    /// Start an HTTPS server that answers with 200 if the client presents a
    /// certificate, and with 400 if it doesn't.
    async fn start_server() -> String {
        let certs: Vec<_> = rustls_pemfile::certs(&mut CERT.as_bytes())
            .map(|cert| cert.unwrap())
            .collect();
        let key = rustls_pemfile::private_key(&mut KEY.as_bytes())
            .unwrap()
            .unwrap();
        let mut roots = RootCertStore::empty();
        roots.add_parsable_certificates(certs.clone());
        let verifier = WebPkiClientVerifier::builder(Arc::new(roots))
            .allow_unauthenticated()
            .build()
            .unwrap();
        let config = ServerConfig::builder()
            .with_client_cert_verifier(verifier)
            .with_single_cert(certs, key)
            .unwrap();
        let acceptor = TlsAcceptor::from(Arc::new(config));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                // fails if the client doesn't trust the server
                let Ok(mut stream) = acceptor.accept(stream).await else {
                    continue;
                };
                let status = match stream.get_ref().1.peer_certificates() {
                    Some(_) => "200 OK",
                    None => "400 Bad Request",
                };
                let response =
                    format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                let _ = stream.read(&mut [0; 1024]).await;
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        });
        format!("https://{addr}")
    }

    fn get(backend: &Backend, url: &str) -> reqwest::Result<StatusCode> {
        backend
            .runtime_handle()
            .block_on(backend.web_client().get(url).send())
            .map(|response| response.status())
    }

    fn set_root(backend: &Backend) -> bool {
        let root = anki_proto::generic::String { val: CERT.into() };
        backend.set_custom_certificate(root).unwrap().val
    }

    fn set_client(backend: &Backend, certificate: &str, private_key: &str) -> bool {
        let request = SetClientCertificateRequest {
            certificate: certificate.into(),
            private_key: private_key.into(),
        };
        backend.set_client_certificate(request).unwrap().val
    }

    #[test]
    fn client_certificate_and_custom_root_work_together() {
        let backend = Backend::new(I18n::template_only(), false);
        let url = backend.runtime_handle().block_on(start_server());

        assert!(set_client(&backend, CERT, KEY));
        assert!(get(&backend, &url).is_err());
        assert!(set_root(&backend));
        assert_eq!(get(&backend, &url).unwrap(), StatusCode::OK);

        assert!(set_client(&backend, "", ""));
        assert_eq!(get(&backend, &url).unwrap(), StatusCode::BAD_REQUEST);
        assert!(set_client(&backend, CERT, KEY));
        assert_eq!(get(&backend, &url).unwrap(), StatusCode::OK);
    }

    #[test]
    fn invalid_client_certificate_keeps_the_previous_one() {
        let backend = Backend::new(I18n::template_only(), false);
        let url = backend.runtime_handle().block_on(start_server());
        assert!(set_root(&backend));
        assert!(set_client(&backend, CERT, KEY));

        // passes PEM parsing, and is only rejected when building the client
        let bad_key = CERT.replace("CERTIFICATE", "PRIVATE KEY");
        for (certificate, private_key) in [("invalid", "invalid"), (CERT, ""), (CERT, &bad_key)] {
            assert!(!set_client(&backend, certificate, private_key));
        }
        assert_eq!(get(&backend, &url).unwrap(), StatusCode::OK);
        // the rejected settings must not affect later changes
        assert!(set_root(&backend));
        assert_eq!(get(&backend, &url).unwrap(), StatusCode::OK);
    }
}
