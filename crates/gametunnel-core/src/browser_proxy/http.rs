//! HTTP/1.1 mit gestreamten Körpern und WebSocket-Upgrade. Ein QUIC-Stream
//! bedient genau eine Anfrage des lokalen Browsers oder einen WebSocket.

use std::{convert::Infallible, io, sync::Arc, time::Duration};

use bytes::Bytes;
use http_body_util::{BodyExt, Full, combinators::UnsyncBoxBody};
use hyper::{
    Request, Response, StatusCode, body::Incoming, header, service::service_fn, upgrade::OnUpgrade,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    sync::mpsc,
    time::timeout,
};
use tokio_util::sync::CancellationToken;

use super::headers;
use crate::couch;
use crate::web::{WebAccess, WebTarget};

type Reply = Response<UnsyncBoxBody<Bytes, hyper::Error>>;
enum Upgrade {
    Bridge(OnUpgrade, OnUpgrade),
    Couch(OnUpgrade, couch::Session, bool),
    Sound(OnUpgrade, couch::Session),
}

#[derive(Clone)]
pub(super) enum Target {
    Game(WebTarget, Option<Arc<str>>),
    Tunnel {
        access: WebAccess,
        authority: Arc<str>,
    },
}

pub(super) async fn serve<I>(stream: I, target: Target, stop: CancellationToken)
where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (upgrade, mut upgrades) = mpsc::channel(1);
    let cancel = stop.clone();
    let service = service_fn(move |request| {
        let target = target.clone();
        let upgrade = upgrade.clone();
        let cancel = cancel.clone();
        async move {
            let reply = timeout(
                Duration::from_secs(30),
                forward(request, target, upgrade, cancel),
            )
            .await;
            Ok::<_, Infallible>(match reply {
                Ok(Ok(reply)) => reply,
                _ => error(
                    StatusCode::BAD_GATEWAY,
                    "Das Spiel antwortet nicht. Bitte den Host bitten, es zu starten.",
                ),
            })
        }
    });
    let transfer = async {
        let result = hyper::server::conn::http1::Builder::new()
            .timer(TokioTimer::new())
            .header_read_timeout(Duration::from_secs(15))
            .max_buf_size(64 * 1024)
            .serve_connection(TokioIo::new(stream), service)
            .with_upgrades()
            .await;
        // Auch nach dem Upgrade bleiben Widerruf und Verbindungslimit aktiv.
        if result.is_err() {
            return;
        }
        match upgrades.try_recv() {
            Ok(Upgrade::Bridge(down, up)) => {
                if let Ok((down, up)) = tokio::try_join!(down, up) {
                    let _ = tokio::io::copy_bidirectional(
                        &mut TokioIo::new(down),
                        &mut TokioIo::new(up),
                    )
                    .await;
                }
            }
            Ok(Upgrade::Couch(down, session, local)) => {
                if let Ok(down) = down.await {
                    couch::play(TokioIo::new(down), session, local).await;
                }
            }
            Ok(Upgrade::Sound(down, session)) => {
                if let Ok(down) = down.await {
                    couch::play_sound(TokioIo::new(down), session).await;
                }
            }
            Err(_) => {}
        }
    };
    tokio::select! {
        _ = stop.cancelled() => {},
        _ = transfer => {},
    }
}

fn error(status: StatusCode, text: &'static str) -> Reply {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CONNECTION, "close")
        .body(
            Full::new(Bytes::from_static(text.as_bytes()))
                .map_err(|e| match e {})
                .boxed_unsync(),
        )
        .expect("statische HTTP-Antwort")
}

async fn forward(
    mut req: Request<Incoming>,
    target: Target,
    upgrade: mpsc::Sender<Upgrade>,
    cancel: CancellationToken,
) -> io::Result<Reply> {
    let expected = match &target {
        Target::Game(_, authority) => authority.as_deref(),
        Target::Tunnel { authority, .. } => Some(authority.as_ref()),
    };
    let Some(ws) = headers::check(&req, expected) else {
        return Ok(error(
            StatusCode::FORBIDDEN,
            "Öffne das Spiel über die Einladung in GameTunnel.",
        ));
    };
    let down = ws.then(|| hyper::upgrade::on(&mut req));
    headers::normalize(req.headers_mut(), ws);
    let mut response = match target {
        Target::Game(WebTarget::Couch(session), authority) => {
            let sound = req.uri().path() == "/sound";
            let reply = couch::http_response(&req, ws && (!sound || authority.is_none()))?;
            if reply.status() == StatusCode::SWITCHING_PROTOCOLS {
                // Nur der interne Vorschaupfad setzt eine lokale Authority.
                // Der Gast kann sich auch mit eigenen Headern nie zum Host machen.
                let down = down.ok_or(io::ErrorKind::InvalidInput)?;
                upgrade
                    .try_send(if sound {
                        Upgrade::Sound(down, session)
                    } else {
                        Upgrade::Couch(down, session, authority.is_some())
                    })
                    .map_err(|_| io::ErrorKind::BrokenPipe)?;
            }
            return Ok(reply.map(|body| Full::new(body).map_err(|e| match e {}).boxed_unsync()));
        }
        Target::Game(WebTarget::Http(addr), _) => {
            req.headers_mut().insert(
                "x-forwarded-proto",
                header::HeaderValue::from_static("https"),
            );
            send(TcpStream::connect(addr).await?, req, cancel).await?
        }
        Target::Tunnel { access, .. } => {
            let (writer, reader) = access.open().await?;
            send(tokio::io::join(reader, writer), req, cancel).await?
        }
    };
    let switching = response.status() == StatusCode::SWITCHING_PROTOCOLS;
    if switching {
        let Some(down) = down.filter(|_| {
            headers::websocket(response.headers())
                && response
                    .headers()
                    .contains_key(header::SEC_WEBSOCKET_ACCEPT)
        }) else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        upgrade
            .try_send(Upgrade::Bridge(down, hyper::upgrade::on(&mut response)))
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
    }
    headers::normalize(response.headers_mut(), switching);
    headers::isolate_response(response.headers_mut());
    Ok(response.map(BodyExt::boxed_unsync))
}

async fn send<I>(
    stream: I,
    req: Request<Incoming>,
    cancel: CancellationToken,
) -> io::Result<Response<Incoming>>
where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut client, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(io::Error::other)?;
    tokio::spawn(async move {
        tokio::select! {
            _ = cancel.cancelled() => {},
            _ = connection.with_upgrades() => {},
        }
    });
    client.send_request(req).await.map_err(io::Error::other)
}
