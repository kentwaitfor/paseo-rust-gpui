//! Encrypted connections. A server has to show a certificate for its name that one of Mozilla's
//! authorities signed, as with Paseo, which runs on Node.

use std::io::{Error, Result};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use tokio::io::{AsyncRead, AsyncWrite};
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::crypto::aws_lc_rs;
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName};
use tokio_rustls::rustls::{ClientConfig, RootCertStore};

/// A file with more authorities to trust. Node reads the same variable.
const MORE: &str = "NODE_EXTRA_CA_CERTS";

#[derive(Clone)]
pub struct Https(Arc<ClientConfig>);

impl Https {
    /// The usual authorities, and those of the user. They are read once.
    pub fn usual() -> Result<Self> {
        static USUAL: OnceLock<Https> = OnceLock::new();
        if let Some(usual) = USUAL.get() {
            return Ok(usual.clone());
        }
        let more = std::env::var_os(MORE).filter(|path| !path.is_empty());
        let made = Self::trusting(more.as_deref().map(Path::new))?;
        Ok(USUAL.get_or_init(|| made).clone())
    }

    fn trusting(more: Option<&Path>) -> Result<Self> {
        let mut trusted = RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        if let Some(path) = more {
            // As in Node, a file that cannot be read does not stop anything.
            match CertificateDer::pem_file_iter(path)
                .and_then(Iterator::collect::<std::result::Result<Vec<_>, _>>)
            {
                Ok(own) => {
                    trusted.add_parsable_certificates(own);
                }
                Err(error) => tracing::warn!(%error, "the certificates in {MORE} are not used"),
            }
        }
        let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(Error::other)?;
        let mut config = config.with_root_certificates(trusted).with_no_client_auth();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Self(Arc::new(config)))
    }

    /// Encrypts a connection. Fails if the certificate is not for `host`.
    pub async fn secure<S>(&self, host: &str, stream: S) -> Result<TlsStream<S>>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let name = ServerName::try_from(host.to_owned()).map_err(Error::other)?;
        let connector = TlsConnector::from(Arc::clone(&self.0));
        connector.connect(name, stream).await
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::{Command, Stdio};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_rustls::TlsAcceptor;
    use tokio_rustls::rustls::ServerConfig;
    use tokio_rustls::rustls::pki_types::PrivateKeyDer;

    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::starting::Start;

    /// A server that says `1`, with a new certificate for `127.0.0.1` that `Https` trusts.
    async fn serve() -> (u16, Https) {
        let folder = TestFolder::new();
        let at = |name: &str| folder.0.join(name);
        let settings = "[req]\nprompt=no\ndistinguished_name=name\nx509_extensions=more\n\
            [name]\nCN=test\n[more]\nsubjectAltName=IP:127.0.0.1\nbasicConstraints=CA:FALSE\n";
        fs::write(at("settings"), settings).unwrap();
        let made = Command::new("openssl")
            .args(["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-sha256"])
            .args(["-days", "2", "-config", "settings"])
            .args(["-keyout", "key", "-out", "certificate"])
            .current_dir(&folder.0)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .start()
            .unwrap()
            .wait_with_output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        let own = CertificateDer::from_pem_file(at("certificate")).unwrap();
        let key = PrivateKeyDer::from_pem_file(at("key")).unwrap();
        let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![own], key)
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let acceptor = TlsAcceptor::from(Arc::new(config));
            while let Ok((stream, _)) = listener.accept().await {
                if let Ok(mut stream) = acceptor.accept(stream).await {
                    let _ = stream.read(&mut [0; 4096]).await;
                    let answer = b"HTTP/1.1 200 OK\r\ncontent-length: 1\r\n\r\n1";
                    let _ = stream.write_all(answer).await;
                    let _ = stream.shutdown().await;
                }
            }
        });
        (port, Https::trusting(Some(&at("certificate"))).unwrap())
    }

    #[tokio::test]
    async fn only_a_trusted_server_with_the_right_name_is_talked_to() {
        use crate::adapters::opencode::http::Api;
        let (port, trusting) = serve().await;
        let at = |host: &str| Api::at(&format!("https://{host}:{port}").parse().unwrap()).unwrap();
        let ask = async |api: Api| api.get::<u8>("/", &[]).await.map_err(|e| e.to_string());

        let mut api = at("127.0.0.1");
        assert!(
            ask(api.clone())
                .await
                .unwrap_err()
                .contains("UnknownIssuer")
        );
        api.trust(trusting.clone());
        assert_eq!(ask(api).await, Ok(1));
        let mut api = at("localhost");
        api.trust(trusting);
        assert!(ask(api).await.unwrap_err().contains("not valid for name"));
    }

    #[test]
    fn a_file_that_is_not_there_does_not_stop_anything() {
        assert!(Https::trusting(Some(Path::new("/top/none"))).is_ok());
    }
}
