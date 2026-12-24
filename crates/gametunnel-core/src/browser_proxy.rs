//! Lokales HTTPS auf dem Gast-PC, HTTP zum Spiel auf dem Host-PC.
//! Zwischen den beiden läuft der bereits angemeldete iroh-Kanal.

mod discovery;
mod headers;
mod http;

pub use discovery::{detect, resolve};

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::time::Duration;

use iroh::endpoint::{RecvStream, SendStream};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio::time::timeout;
use tokio_rustls::{TlsAcceptor, rustls::ServerConfig};
use tokio_util::sync::CancellationToken;

use crate::web::{WebAccess, WebLocalAccess};

/// Nur der angemeldete Gast oder der Host des eigenen Spiels kann den
/// passenden Zugriff aus dem laufenden Dienst beziehen.
pub enum BrowserAccess {
    Invited(WebAccess),
    Local(WebLocalAccess),
}

pub(crate) async fn serve_host(
    target: crate::web::WebTarget,
    send: SendStream,
    recv: RecvStream,
    cancel: CancellationToken,
) {
    if !matches!(&target,crate::web::WebTarget::Http(addr) if !addr.ip().is_loopback()) {
        let stop = match &target {
            crate::web::WebTarget::Couch(room) => room.cancellation(),
            crate::web::WebTarget::Http(_) => cancel.child_token(),
        };
        tokio::select! {
            biased;
            _ = stop.cancelled() => {},
            _ = http::serve(tokio::io::join(recv, send), http::Target::Game(target, None), cancel) => {},
        }
    }
}

/// Eine eigene Herkunft pro Einladung, damit Cookies, Speicher und Service
/// Worker verschiedener Spiele nicht dieselbe Adresse wiederverwenden.
pub struct BrowserSession {
    url: String,
    cancel: CancellationToken,
}

impl BrowserSession {
    pub async fn start(
        access: BrowserAccess,
        suffix: &str,
        tls: Arc<ServerConfig>,
    ) -> io::Result<Self> {
        if !valid_suffix(suffix) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let random = crate::web::random_id().map_err(io::Error::other)?;
        let name = format!("spiel-{random}.{suffix}");
        let v4 = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = v4.local_addr()?.port();
        let v6 = TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await.ok();
        let authority = format!("{name}:{port}");
        let mut url = format!("https://{authority}/");
        let (target, cancel) = match access {
            BrowserAccess::Invited(access) => {
                if access.is_relay_test() {
                    url.push_str("#relay-test");
                }
                let cancel = access.cancellation();
                (
                    http::Target::Tunnel {
                        access,
                        authority: authority.into(),
                    },
                    cancel,
                )
            }
            BrowserAccess::Local(game) => (
                http::Target::Game(game.target, Some(authority.into())),
                game.cancel,
            ),
        };
        let limit = Arc::new(Semaphore::new(32));
        for listener in [Some(v4), v6].into_iter().flatten() {
            let acceptor = TlsAcceptor::from(tls.clone());
            let (target, name, limit, stop) =
                (target.clone(), name.clone(), limit.clone(), cancel.clone());
            tokio::spawn(async move {
                loop {
                    let result = tokio::select! {
                        biased;
                        _ = stop.cancelled() => return,
                        result = listener.accept() => result,
                    };
                    let Ok((socket, _)) = result else {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    };
                    let _ = socket.set_nodelay(true);
                    let Ok(permit) = limit.clone().try_acquire_owned() else {
                        continue;
                    };
                    let (acceptor, target, name, stop) =
                        (acceptor.clone(), target.clone(), name.clone(), stop.clone());
                    tokio::spawn(async move {
                        let _permit = permit;
                        let stream = tokio::select! {
                            _ = stop.cancelled() => return,
                            result = timeout(Duration::from_secs(5), acceptor.accept(socket)) => result,
                        };
                        if let Ok(Ok(stream)) = stream
                            && stream.get_ref().1.server_name() == Some(name.as_str())
                        {
                            http::serve(stream, target, stop).await;
                        }
                    });
                }
            });
        }
        Ok(Self { url, cancel })
    }

    pub fn url(&self) -> Option<&str> {
        (!self.cancel.is_cancelled()).then_some(&self.url)
    }
}

impl Drop for BrowserSession {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

fn valid_suffix(suffix: &str) -> bool {
    suffix
        .strip_prefix("gt-")
        .and_then(|s| s.strip_suffix(".localhost"))
        .is_some_and(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()))
}
