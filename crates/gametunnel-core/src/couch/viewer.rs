//! Eingebetteter Browser-Client. Der bestehende HTTPS-Proxy hat Host und Origin
//! geprüft und die Rolle schon anhand von Vorschau bzw. Einladung festgelegt.
use super::{CouchMode, Pad, Player, Session};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use hyper::{Method, Request, Response, StatusCode, header};
use std::io;
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        handshake::server::create_response_with_body,
        protocol::{Role, WebSocketConfig},
    },
};

pub(crate) fn http_response<B>(request: &Request<B>, ws: bool) -> io::Result<Response<Bytes>> {
    let path = request.uri().path();
    if ws && path == "/pad" {
        return create_response_with_body(request, Bytes::new).map_err(io::Error::other);
    }
    let file = match (request.method(), path) {
        (&Method::GET, "/") => Some(("text/html", include_bytes!("index.html").as_slice())),
        (&Method::GET, "/viewer.js") => {
            Some(("text/javascript", include_bytes!("viewer.js").as_slice()))
        }
        (&Method::GET, "/style.css") => Some(("text/css", include_bytes!("style.css").as_slice())),
        _ => None,
    };
    let Some((kind, bytes)) = file else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Bytes::new())
            .map_err(io::Error::other);
    };
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let policy = format!(
        "default-src 'self'; connect-src wss://{host}; img-src 'self' data:; \
         frame-ancestors 'none'; object-src 'none'; base-uri 'none'"
    );
    Response::builder()
        .header(header::CONTENT_TYPE, format!("{kind}; charset=utf-8"))
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CONTENT_SECURITY_POLICY, policy)
        .body(Bytes::from_static(bytes))
        .map_err(io::Error::other)
}

pub(crate) async fn play<S: AsyncRead + AsyncWrite + Unpin>(io: S, session: Session, local: bool) {
    let config = WebSocketConfig::default()
        .max_message_size(Some(128))
        .max_frame_size(Some(128));
    let mut socket = WebSocketStream::from_raw_socket(io, Role::Server, Some(config)).await;
    let room = &session.0;
    if session.stopped() || room.mode == CouchMode::Split && local != (room.index == 0) {
        return;
    }
    let seat = if local { &room.host } else { &room.guest };
    let Ok(permit) = seat.permit.try_acquire() else {
        let _ = socket.send(Message::text("full")).await;
        return;
    };
    let _player = Player {
        seat,
        private_frame: (room.mode == CouchMode::Split).then_some(&room.picture),
        _permit: permit,
    };
    // subscribe() betrachtet das vorherige Bild als gelesen. Erst ein neuer
    // Frame darf Eingaben von diesem Browser freischalten.
    let mut picture = room.picture.subscribe();
    let pong = room.mode == CouchMode::Pong;
    let role = if local { "host" } else { "guest" };
    let hello = match room.mode {
        CouchMode::Pong => format!("pong:{role}"),
        CouchMode::Window => format!("window:{role}"),
        CouchMode::Split => format!("split:{}:{role}", room.index + 1),
    };
    if socket.send(Message::text(hello)).await.is_err() {
        return;
    }
    let mut status = room.status.subscribe();
    status.mark_changed();
    let mut was_joined = None;
    let mut heartbeat = tokio::time::interval(Duration::from_millis(250));
    let mut received = Instant::now();
    let mut count = 0;
    let mut pending = 0u8;
    let mut delivered = false;
    // Das Empfangsfenster begrenzt die Verzögerung. Bei einem langsamen Gast
    // ersetzt ein frisches Bild alle noch nicht versandten Bilder.
    loop {
        let reply = tokio::select! {
            _ = room.stop.cancelled() => return,
            next = socket.next() => {
                count += 1;
                if count > 96 {
                    return;
                }
                let Some(Ok(msg)) = next else { return };
                match msg {
                    Message::Binary(data) if data.as_ref() == [0] && pending > 0 => {
                        pending -= 1;
                        delivered = true;
                    }
                    Message::Binary(data) => {
                        let Some(pad) = Pad::parse(&data, local && pong) else { return };
                        received = Instant::now();
                        if delivered && (pong || !local) {
                            seat.update(Some(pad));
                        }
                    }
                    Message::Ping(_) | Message::Pong(_) => {},
                    _ => return,
                }
                continue;
            }
            _ = heartbeat.tick() => {
                count = 0;
                if received.elapsed() > Duration::from_secs(8) {
                    return;
                }
                let joined = if local { room.guest.occupied() } else { room.host.occupied() };
                if was_joined == Some(joined) {
                    continue;
                }
                was_joined = Some(joined);
                Message::text(if joined { "joined" } else { "alone" })
            }
            _ = status.changed(), if pong => {
                Message::text(format!("info:{}", status.borrow_and_update().as_str()))
            }
            _ = picture.changed(), if pending < 3 => {
                let bytes = picture.borrow_and_update().clone();
                if bytes.is_empty() {
                    continue;
                }
                pending += 1;
                Message::binary(bytes)
            }
        };
        if !matches!(
            tokio::time::timeout(Duration::from_secs(2), socket.send(reply)).await,
            Ok(Ok(()))
        ) {
            return;
        }
    }
}
