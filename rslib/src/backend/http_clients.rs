// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

#[cfg(any(feature = "rustls", feature = "native-tls"))]
use reqwest::Certificate;
use reqwest::Client;
use reqwest::ClientBuilder;
#[cfg(any(feature = "rustls", feature = "native-tls"))]
use reqwest::Identity;

use super::Backend;
#[cfg(any(feature = "rustls", feature = "native-tls"))]
use crate::prelude::*;

#[derive(Default)]
pub(super) struct HttpClients {
    tls: TlsSettings,
    web: Option<Client>,
    sync: Option<Client>,
}

#[derive(Default, Clone)]
struct TlsSettings {
    #[cfg(any(feature = "rustls", feature = "native-tls"))]
    root_certificate: Option<Certificate>,
    #[cfg(any(feature = "rustls", feature = "native-tls"))]
    client_identity: Option<Identity>,
}

impl TlsSettings {
    fn web_client_builder(&self) -> ClientBuilder {
        // currently limited to http1, as nginx doesn't support http2 proxies
        let builder = Client::builder().http1_only();
        #[cfg(any(feature = "rustls", feature = "native-tls"))]
        if let Some(certificate) = &self.root_certificate {
            return prefer_rustls(builder).add_root_certificate(certificate.clone());
        }
        builder
    }

    fn sync_client_builder(&self) -> ClientBuilder {
        let builder = self.web_client_builder();
        #[cfg(any(feature = "rustls", feature = "native-tls"))]
        if let Some(identity) = &self.client_identity {
            return prefer_rustls(builder).identity(identity.clone());
        }
        builder
    }
}

impl Backend {
    /// The client for requests that are not part of syncing. It never presents
    /// the client certificate.
    pub(super) fn web_client(&self) -> Client {
        let mut clients = self.http_clients.lock().unwrap();
        let HttpClients { tls, web, .. } = &mut *clients;
        web.get_or_insert_with(|| tls.web_client_builder().build().unwrap())
            .clone()
    }

    /// The client for syncing. It presents the client certificate if one is
    /// set.
    pub(super) fn sync_client(&self) -> Client {
        let mut clients = self.http_clients.lock().unwrap();
        let HttpClients { tls, sync, .. } = &mut *clients;
        sync.get_or_insert_with(|| tls.sync_client_builder().build().unwrap())
            .clone()
    }

    #[cfg(feature = "rustls")]
    pub(super) fn set_custom_certificate_inner(&self, certificate: &str) -> Result<()> {
        let certificate = if certificate.is_empty() {
            None
        } else {
            Some(root_certificate(certificate)?)
        };
        self.update_tls_settings(|tls| tls.root_certificate = certificate)
    }

    #[cfg(any(feature = "rustls", feature = "native-tls"))]
    pub(super) fn set_client_certificate_inner(
        &self,
        certificate: &str,
        private_key: &str,
    ) -> Result<()> {
        let identity = if certificate.is_empty() && private_key.is_empty() {
            None
        } else {
            Some(client_identity(certificate, private_key)?)
        };
        self.update_tls_settings(|tls| tls.client_identity = identity)
    }

    /// Existing clients and settings are kept if the new settings are not
    /// usable.
    #[cfg(any(feature = "rustls", feature = "native-tls"))]
    fn update_tls_settings(&self, update: impl FnOnce(&mut TlsSettings)) -> Result<()> {
        let mut clients = self.http_clients.lock().unwrap();
        let mut tls = clients.tls.clone();
        update(&mut tls);
        let build =
            |builder: ClientBuilder| builder.build().or(Err(AnkiError::InvalidCertificateFormat));
        *clients = HttpClients {
            web: Some(build(tls.web_client_builder())?),
            sync: Some(build(tls.sync_client_builder())?),
            tls,
        };
        Ok(())
    }
}

/// If both TLS backends are enabled, reqwest defaults to native-tls, which can't
/// use an identity that was loaded for rustls.
#[cfg(any(feature = "rustls", feature = "native-tls"))]
fn prefer_rustls(builder: ClientBuilder) -> ClientBuilder {
    #[cfg(feature = "rustls")]
    let builder = builder.use_rustls_tls();
    builder
}

#[cfg(feature = "rustls")]
fn root_certificate(certificate: &str) -> Result<Certificate> {
    if rustls_pemfile::read_all(&mut certificate.as_bytes()).count() != 1 {
        return Err(AnkiError::InvalidCertificateFormat);
    }
    Certificate::from_pem(certificate.as_bytes()).or(Err(AnkiError::InvalidCertificateFormat))
}

#[cfg(feature = "rustls")]
fn client_identity(certificate: &str, private_key: &str) -> Result<Identity> {
    Identity::from_pem(format!("{certificate}\n{private_key}").as_bytes())
        .or(Err(AnkiError::InvalidCertificateFormat))
}

#[cfg(all(feature = "native-tls", not(feature = "rustls")))]
fn client_identity(certificate: &str, private_key: &str) -> Result<Identity> {
    // When loading a PEM identity, native-tls panics on iOS. On Windows, it leaves
    // the private key in the user's key store, and presents the wrong certificate
    // if intermediates are included.
    if cfg!(any(windows, target_os = "ios")) {
        return Err(AnkiError::InvalidCertificateFormat);
    }
    // native-tls rejects keys with leading whitespace
    Identity::from_pkcs8_pem(certificate.as_bytes(), private_key.trim().as_bytes())
        .or(Err(AnkiError::InvalidCertificateFormat))
}

#[cfg(all(
    test,
    any(feature = "rustls", all(feature = "native-tls", not(windows)))
))]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use anki_proto::sync::SetClientCertificateRequest;
    use anki_proto::sync::SyncAuth;
    use anki_proto::sync::SyncLoginRequest;
    use reqwest::StatusCode;
    use tempfile::tempdir;
    use tempfile::TempDir;
    use tokio::io::copy_bidirectional;
    use tokio::net::TcpListener;
    use tokio::net::TcpStream;
    use tokio_rustls::rustls::pki_types::PrivateKeyDer;
    use tokio_rustls::rustls::server::WebPkiClientVerifier;
    use tokio_rustls::rustls::RootCertStore;
    use tokio_rustls::rustls::ServerConfig;
    use tokio_rustls::TlsAcceptor;
    use wiremock::matchers::any;
    use wiremock::Mock;
    use wiremock::MockServer;
    use wiremock::ResponseTemplate;

    use super::*;
    use crate::services::BackendSyncService;
    use crate::sync::http_server::default_ip_header;
    use crate::sync::http_server::SimpleServer;
    use crate::sync::http_server::SyncServerConfig;

    // The certificates are backdated, because macOS limits server certificates
    // issued after June 2019 to 825 days. The client key is RSA, because native-tls
    // can't load others on macOS.
    const CA: &str = include_str!("../../tests/support/tls/ca.pem");
    const SERVER_CERT: &str = include_str!("../../tests/support/tls/server.pem");
    const SERVER_KEY: &str = include_str!("../../tests/support/tls/server.key");
    const CLIENT_CERT: &str = include_str!("../../tests/support/tls/client.pem");
    const CLIENT_KEY: &str = include_str!("../../tests/support/tls/client.key");

    /// A backend, and a sync server behind a TLS proxy. If the client doesn't
    /// present a certificate, the proxy answers with [StatusCode::BAD_REQUEST].
    struct TestContext {
        backend: Backend,
        endpoint: String,
        _base_folder: TempDir,
    }

    impl TestContext {
        fn new() -> Self {
            let backend = Backend::new(I18n::template_only(), false);
            let base_folder = tempdir().unwrap();
            let endpoint = backend
                .runtime_handle()
                .block_on(start_server(base_folder.path()));
            Self {
                backend,
                endpoint,
                _base_folder: base_folder,
            }
        }

        fn trusting_server() -> Self {
            let ctx = Self::new();
            ctx.backend
                .update_tls_settings(|tls| {
                    tls.root_certificate = Some(Certificate::from_pem(CA.as_bytes()).unwrap())
                })
                .unwrap();
            ctx
        }

        fn login(&self) -> Result<SyncAuth> {
            self.backend.sync_login(SyncLoginRequest {
                username: "user".into(),
                password: "pass".into(),
                endpoint: Some(self.endpoint.clone()),
            })
        }

        fn status(&self, client: Client) -> reqwest::Result<StatusCode> {
            let url = format!("{}health", self.endpoint);
            self.backend
                .runtime_handle()
                .block_on(client.get(url).send())
                .map(|response| response.status())
        }

        fn sync_status(&self) -> reqwest::Result<StatusCode> {
            self.status(self.backend.sync_client())
        }

        fn set_client_certificate(&self, certificate: &str, private_key: &str) -> bool {
            self.backend
                .set_client_certificate(SetClientCertificateRequest {
                    certificate: certificate.into(),
                    private_key: private_key.into(),
                })
                .unwrap()
                .val
        }
    }

    async fn start_server(base_folder: &Path) -> String {
        std::env::set_var("SYNC_USER1", "user:pass");
        let (sync_server_addr, sync_server) = SimpleServer::make_server(SyncServerConfig {
            host: "127.0.0.1".parse().unwrap(),
            port: 0,
            base_folder: base_folder.into(),
            ip_header: default_ip_header(),
        })
        .await
        .unwrap();
        tokio::spawn(sync_server);
        let rejecting_server = MockServer::start().await;
        Mock::given(any())
            .respond_with(ResponseTemplate::new(StatusCode::BAD_REQUEST))
            .mount(&rejecting_server)
            .await;

        let acceptor = tls_acceptor();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let acceptor = acceptor.clone();
                let rejecting_server_addr = *rejecting_server.address();
                tokio::spawn(async move {
                    let mut client = acceptor.accept(stream).await?;
                    let addr = if client.get_ref().1.peer_certificates().is_some() {
                        sync_server_addr
                    } else {
                        rejecting_server_addr
                    };
                    let mut server = TcpStream::connect(addr).await?;
                    copy_bidirectional(&mut client, &mut server).await
                });
            }
        });
        format!("https://{addr}/")
    }

    fn tls_acceptor() -> TlsAcceptor {
        let certs = |pem: &str| {
            rustls_pemfile::certs(&mut pem.as_bytes())
                .collect::<std::result::Result<Vec<_>, _>>()
                .unwrap()
        };
        let key: PrivateKeyDer = rustls_pemfile::private_key(&mut SERVER_KEY.as_bytes())
            .unwrap()
            .unwrap();
        let mut roots = RootCertStore::empty();
        roots.add_parsable_certificates(certs(CA));
        let verifier = WebPkiClientVerifier::builder(Arc::new(roots))
            .allow_unauthenticated()
            .build()
            .unwrap();
        let config = ServerConfig::builder()
            .with_client_cert_verifier(verifier)
            .with_single_cert(certs(SERVER_CERT), key)
            .unwrap();
        TlsAcceptor::from(Arc::new(config))
    }

    #[test]
    fn sync_uses_client_certificate_until_cleared() {
        let ctx = TestContext::trusting_server();
        assert_eq!(ctx.sync_status().unwrap(), StatusCode::BAD_REQUEST);
        assert!(ctx.login().is_err());

        assert!(ctx.set_client_certificate(CLIENT_CERT, CLIENT_KEY));
        assert_eq!(ctx.sync_status().unwrap(), StatusCode::OK);
        assert!(!ctx.login().unwrap().hkey.is_empty());

        assert!(ctx.set_client_certificate("", ""));
        assert_eq!(ctx.sync_status().unwrap(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn client_certificate_is_limited_to_sync() {
        let ctx = TestContext::trusting_server();
        assert!(ctx.set_client_certificate(CLIENT_CERT, CLIENT_KEY));
        assert_eq!(ctx.sync_status().unwrap(), StatusCode::OK);
        assert_eq!(
            ctx.status(ctx.backend.web_client()).unwrap(),
            StatusCode::BAD_REQUEST
        );
    }

    #[test]
    fn invalid_client_certificate_keeps_the_previous_one() {
        let ctx = TestContext::trusting_server();
        assert!(ctx.set_client_certificate(CLIENT_CERT, CLIENT_KEY));

        for (certificate, private_key) in [
            ("invalid", "invalid"),
            (CLIENT_CERT, ""),
            ("", CLIENT_KEY),
            (CLIENT_CERT, "invalid"),
            ("invalid", CLIENT_KEY),
            (CLIENT_CERT, SERVER_KEY),
        ] {
            assert!(!ctx.set_client_certificate(certificate, private_key));
        }
        assert_eq!(ctx.sync_status().unwrap(), StatusCode::OK);
    }

    #[cfg(feature = "rustls")]
    #[test]
    fn client_certificate_and_custom_root_work_together() {
        let set_root = |ctx: &TestContext| {
            let ca = anki_proto::generic::String { val: CA.into() };
            assert!(ctx.backend.set_custom_certificate(ca).unwrap().val);
        };

        let ctx = TestContext::new();
        assert!(ctx.set_client_certificate(CLIENT_CERT, CLIENT_KEY));
        assert!(ctx.sync_status().unwrap_err().is_connect());
        set_root(&ctx);
        assert_eq!(ctx.sync_status().unwrap(), StatusCode::OK);

        let ctx = TestContext::new();
        set_root(&ctx);
        assert_eq!(ctx.sync_status().unwrap(), StatusCode::BAD_REQUEST);
        assert!(ctx.set_client_certificate(CLIENT_CERT, CLIENT_KEY));
        assert_eq!(ctx.sync_status().unwrap(), StatusCode::OK);
    }
}
