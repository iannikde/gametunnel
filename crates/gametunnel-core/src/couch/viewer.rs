//! Eingebetteter Browser-Client. Der bestehende HTTPS-Proxy hat Host und Origin
//! geprüft und die Rolle schon anhand von Vorschau bzw. Einladung festgelegt.
use super::{CouchMode, Pad, Player, Session, StreamFps};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use hyper::{Method, Request, Response, StatusCode, header};
use std::io;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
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
    if ws && matches!(path, "/pad" | "/sound") {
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

const MAX_PENDING: usize = 8;

struct SentFrame {
    start: Instant,
    generation: u64,
}

/// So viele Bilder dürfen ohne Bestätigung unterwegs sein. Vier bei 60 FPS decken
/// dieselbe Laufzeit wie zwei bei 30 FPS ab, rund 67 ms. Ist schon der schnellste
/// Umlauf länger, begrenzt sonst allein der Ping die Bildrate. Er wächst bei
/// Rückstau nicht mit, deshalb sammeln sich dann nicht noch mehr Bilder an.
fn frame_window(fps: StreamFps, fastest: Duration) -> usize {
    let base = match fps {
        StreamFps::Fps15 | StreamFps::Fps30 => 2,
        StreamFps::Auto | StreamFps::Fps60 => MAX_PENDING / 2,
    };
    let needed = (fastest + Duration::from_millis(33)).as_micros();
    let frames = needed.div_ceil(fps.interval().as_micros()) as usize;
    frames.clamp(base, base * 2)
}

// reserve_many wartet auf genügend freie Plätze. Nur einen davon behalten.
async fn frame_permit(
    sent: &mpsc::Sender<SentFrame>,
    window: usize,
) -> Option<mpsc::Permit<'_, SentFrame>> {
    sent.reserve_many(MAX_PENDING - window + 1)
        .await
        .ok()?
        .next()
}

pub(crate) async fn play<S: AsyncRead + AsyncWrite + Unpin>(io: S, session: Session, local: bool) {
    let config = WebSocketConfig::default()
        .max_message_size(Some(128))
        .max_frame_size(Some(128));
    let mut socket = WebSocketStream::from_raw_socket(io, Role::Server, Some(config)).await;
    let room = &session.0;
    if session.stopped()
        || (local && room.mode != CouchMode::Pong)
        || (room.mode == CouchMode::Split && room.index == 0)
    {
        return;
    }
    let seat = if local { &room.host } else { &room.guest };
    let Ok(permit) = seat.permit.try_acquire() else {
        let _ = socket.send(Message::text("full")).await;
        return;
    };
    let _player = Player {
        seat,
        sound: (!local && room.mode != CouchMode::Pong).then_some(&room.sound),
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
        CouchMode::Window => "window:guest".to_owned(),
        CouchMode::Split => format!("split:{}:guest", room.index + 1),
    };
    if socket.send(Message::text(hello)).await.is_err() {
        return;
    }
    if !local && !pong {
        room.sound
            .ticket
            .send_replace(super::sound::Ticket::Waiting);
    }
    let mut sound = room.sound.ticket.subscribe();
    sound.mark_changed();
    let mut status = room.status.subscribe();
    status.mark_changed();
    let (mut output, mut input) = socket.split();
    let (telemetry, mut events) = super::telemetry::Telemetry::new(&session);
    // Ein Zeitstempel pro Bild bis zur Bestätigung nach dem Dekodieren. Der
    // Bildversand darf auch bei Rückstau niemals die Eingaben blockieren.
    let (sent, mut pending) = mpsc::channel::<SentFrame>(MAX_PENDING);
    // Schnellster Umlauf dieser Verbindung in Mikrosekunden, 0 heißt unbekannt.
    let fastest = AtomicU64::new(0);
    let read = async {
        let mut received = Instant::now();
        let mut window = Instant::now();
        let mut count = 0;
        let mut delivered = None;
        let mut fast = 0;
        while let Ok(Some(Ok(msg))) =
            tokio::time::timeout(Duration::from_secs(8), input.next()).await
        {
            if window.elapsed() >= Duration::from_millis(250) {
                window = Instant::now();
                count = 0;
            }
            count += 1;
            if count > 96 || received.elapsed() > Duration::from_secs(8) {
                return;
            }
            match msg {
                Message::Text(text) if telemetry.receive(&text) => {}
                Message::Binary(data) if data.as_ref() == [0] => {
                    let Ok(frame) = pending.try_recv() else {
                        return;
                    };
                    // Bestätigungen vor der Pause müssen den Puffer freigeben,
                    // dürfen aber den Controller nicht wieder aktivieren.
                    if session.stream_generation() == Some(frame.generation) {
                        delivered = Some(frame.generation);
                        let elapsed = frame.start.elapsed();
                        let known = fastest.load(Ordering::Relaxed);
                        let micros = elapsed.as_micros() as u64;
                        if known == 0 || micros < known {
                            fastest.store(micros, Ordering::Relaxed);
                        }
                        if !local {
                            adapt(&room.level, &mut fast, elapsed);
                        }
                    }
                }
                Message::Binary(data) => {
                    let Some(pad) = Pad::parse(&data, local && pong) else {
                        return;
                    };
                    received = Instant::now();
                    let state = room.round.playback.borrow();
                    if !state.paused && delivered == Some(state.generation) {
                        seat.update(Some(pad));
                    }
                }
                Message::Ping(_) | Message::Pong(_) => {}
                _ => return,
            }
        }
    };
    let write = async {
        let mut was_joined = None;
        let mut quality = room.round.quality.subscribe();
        let mut playback = room.round.playback.subscribe();
        let mut announced = super::Playback::default();
        let mut heartbeat = tokio::time::interval(Duration::from_millis(250));
        loop {
            let state = *playback.borrow_and_update();
            let reply = if state != announced {
                announced = state;
                Message::text(if state.paused { "paused" } else { "resumed" })
            } else {
                tokio::select! {
                    _ = playback.changed() => continue,
                    _ = quality.changed() => continue,
                    Some(text) = events.next() => Message::text(text),
                    _ = heartbeat.tick() => {
                        let joined = if local { room.guest.occupied() } else { room.host.occupied() };
                        if was_joined == Some(joined) { continue; }
                        was_joined = Some(joined);
                        Message::text(if joined { "joined" } else { "alone" })
                    }
                    _ = status.changed(), if pong => {
                        Message::text(format!("info:{}", status.borrow_and_update().as_str()))
                    }
                    _ = sound.changed(), if !local && !pong => {
                        let super::sound::Ticket::Active(ticket) = sound.borrow_and_update().clone() else { continue };
                        Message::text(format!("audio:{ticket}"))
                    }
                    permit = async {
                        let fastest = Duration::from_micros(fastest.load(Ordering::Relaxed));
                        let window = frame_window(session.effective_fps(), fastest);
                        let permit = frame_permit(&sent, window).await?;
                        picture.changed().await.ok()?;
                        Some(permit)
                    }, if !state.paused => {
                        let Some(permit) = permit else { return };
                        let bytes = picture.borrow_and_update().clone();
                        if bytes.is_empty() || playback.has_changed().unwrap_or(true) { continue; }
                        permit.send(SentFrame { start: Instant::now(), generation: state.generation });
                        Message::binary(bytes)
                    }
                }
            };
            if !matches!(
                tokio::time::timeout(Duration::from_secs(2), output.send(reply)).await,
                Ok(Ok(()))
            ) {
                return;
            }
        }
    };
    tokio::select! {
        _ = room.round.stop.cancelled() => {},
        _ = read => {},
        _ = write => {},
    }
}

// Gemessen wird die gesamte Zeit bis zum fertig dekodierten Bild.
// Langsam hochschalten, bei deutlichem Rückstau sofort reduzieren.
fn adapt(quality: &AtomicU8, fast: &mut u8, elapsed: Duration) {
    let level = quality.load(Ordering::Relaxed);
    if elapsed > Duration::from_millis(145) {
        quality.store(level.saturating_sub(1), Ordering::Relaxed);
        *fast = 0;
    } else if elapsed < Duration::from_millis(65) {
        *fast += 1;
        if *fast >= 15 {
            quality.store(
                (level + 1).min((super::HEIGHTS.len() - 1) as u8),
                Ordering::Relaxed,
            );
            *fast = 0;
        }
    } else {
        *fast = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{DuplexStream, duplex},
        time::timeout,
    };
    type Client = WebSocketStream<DuplexStream>;
    const WAIT: Duration = Duration::from_secs(3);

    async fn guest(room: &Session) -> Client {
        let (server, client) = duplex(128);
        tokio::spawn(play(server, room.clone(), false));
        let mut ws = WebSocketStream::from_raw_socket(client, Role::Client, None).await;
        assert!(
            ws.next()
                .await
                .unwrap()
                .unwrap()
                .into_text()
                .unwrap()
                .ends_with(":guest")
        );
        ws
    }

    async fn read(ws: &mut Client) -> Message {
        ws.next().await.unwrap().unwrap()
    }

    async fn until(ws: &mut Client, expected: Message) {
        loop {
            let msg = read(ws).await;
            if msg == expected {
                return;
            }
            assert!(msg.is_text(), "Unerwartetes Bild {msg:?}");
        }
    }

    #[tokio::test]
    async fn pause_clears_inputs_and_requires_a_new_frame_even_after_late_ack() {
        timeout(WAIT, async {
            let room = Session::new(CouchMode::Window);
            let mut ws = guest(&room).await;
            let ack = Message::binary(vec![0]);
            let press = Message::binary(vec![1, 0, 0, 0, 0, 0, 0]);
            room.frame(vec![1]);
            until(&mut ws, Message::binary(vec![1])).await;
            ws.send(ack.clone()).await.unwrap();
            ws.send(press.clone()).await.unwrap();
            while room.input().unwrap().0 != 1 {
                tokio::task::yield_now().await;
            }
            room.frame(vec![2]);
            until(&mut ws, Message::binary(vec![2])).await;
            room.set_paused(true);
            assert_eq!(room.input(), Some(Default::default()));
            assert_eq!(room.stream_height(1), None);
            assert_eq!(room.stream_generation(), None);
            assert!(room.0.picture.borrow().is_empty());
            until(&mut ws, Message::text("paused")).await;
            room.frame(vec![3]);
            room.set_paused(false);
            until(&mut ws, Message::text("resumed")).await;
            ws.send(ack.clone()).await.unwrap(); // Bild 2 kam noch vor der Pause an.
            ws.send(press.clone()).await.unwrap();
            // Die Antwort bestätigt, dass die vorigen Nachrichten verarbeitet sind.
            ws.send(Message::text("stats")).await.unwrap();
            while !read(&mut ws)
                .await
                .into_text()
                .unwrap()
                .starts_with("stats:")
            {}
            assert_eq!(room.input(), Some(Default::default()));
            room.frame(vec![4]);
            until(&mut ws, Message::binary(vec![4])).await;
            assert_eq!(room.input(), Some(Default::default()));
            ws.send(ack).await.unwrap();
            ws.send(press).await.unwrap();
            while room.input().unwrap().0 != 1 {
                tokio::task::yield_now().await;
            }
            room.stop();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn pause_applies_to_new_and_connected_split_guests_without_revoking_sound() {
        timeout(WAIT, async {
            let ids = (0..2)
                .map(|_| iroh::SecretKey::generate().public())
                .collect();
            let room = Session::split(ids).unwrap();
            let a = room.guest_at(1).unwrap();
            let b = room.guest_at(2).unwrap();
            let mut first = guest(a).await;
            room.audio(vec![123; 480]);
            let ticket = key(&mut first).await;
            let mut audio = sound(a, &ticket).await;
            while a.0.sound.permit.available_permits() != 0 {
                tokio::task::yield_now().await;
            }
            let generation = room.stream_generation().unwrap();
            room.set_paused(true);
            let mut second = guest(b).await;
            for ws in [&mut first, &mut second] {
                until(ws, Message::text("paused")).await;
            }
            assert!(a.paused() && b.paused());
            room.audio(vec![1; 480]);
            room.slot_frame(1, vec![1]);
            room.slot_frame(2, vec![2]);
            room.set_paused(false);
            assert_ne!(a.stream_generation(), Some(generation));
            assert_eq!(a.stream_generation(), b.stream_generation());
            for ws in [&mut first, &mut second] {
                until(ws, Message::text("resumed")).await;
            }
            room.audio(vec![2; 480]);
            assert_eq!(read(&mut audio).await, Message::binary([2, 0].repeat(480)));
            room.stop();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn pending_video_stays_bounded_even_when_lowering_the_rate() {
        use futures_util::FutureExt;
        let (sent, mut pending) = mpsc::channel(MAX_PENDING);
        let near = Duration::from_millis(12);
        for n in 0..=4 {
            for fps in [StreamFps::Fps15, StreamFps::Fps30, StreamFps::Fps60] {
                let ready = frame_permit(&sent, frame_window(fps, near))
                    .now_or_never()
                    .flatten()
                    .is_some();
                let max = if fps == StreamFps::Fps60 { 4 } else { 2 };
                assert_eq!(ready, n < max);
            }
            if n < 4 {
                sent.try_send(SentFrame {
                    start: Instant::now(),
                    generation: 0,
                })
                .unwrap();
            }
        }
        for _ in 0..3 {
            pending.try_recv().unwrap();
        }
        assert!(
            frame_permit(&sent, frame_window(StreamFps::Fps30, near))
                .now_or_never()
                .flatten()
                .is_some()
        );
    }

    #[test]
    fn a_long_way_allows_more_frames_in_flight_but_never_more_than_twice() {
        for (ms, slow, half, full) in [
            (0, 2, 2, 4),
            (30, 2, 2, 4),
            (45, 2, 3, 5),
            (90, 2, 4, 8),
            (900, 4, 4, 8),
        ] {
            let fastest = Duration::from_millis(ms);
            assert_eq!(frame_window(StreamFps::Fps15, fastest), slow, "{ms}");
            assert_eq!(frame_window(StreamFps::Fps30, fastest), half, "{ms}");
            assert_eq!(frame_window(StreamFps::Fps60, fastest), full, "{ms}");
            // Volle Bildrate, solange der schnellste Umlauf unter 100 ms liegt.
            if ms <= 90 {
                assert!(full as u64 * 1000 / 60 >= ms);
            }
        }
    }

    #[tokio::test]
    async fn switching_to_sixty_expands_the_frame_window_for_an_active_split_guest() {
        timeout(WAIT, async {
            let id = iroh::SecretKey::generate().public();
            let room = Session::split(vec![id]).unwrap();
            let mut ws = guest(&room.guest_view(&id).unwrap().0).await;
            for n in 1..=4 {
                if n == 3 {
                    // Die ersten beiden Bilder sind noch unbestätigt.
                    room.set_fps(StreamFps::Fps60);
                }
                room.slot_frame(1, vec![n]);
                loop {
                    let msg = read(&mut ws).await;
                    if msg.is_binary() {
                        assert_eq!(msg, Message::binary(vec![n]));
                        break;
                    }
                }
            }
            room.stop();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn blocked_video_does_not_hold_down_an_input() {
        timeout(WAIT, async {
            let room = Session::new(CouchMode::Window);
            assert_eq!(room.stream_height(1), None);
            let mut ws = guest(&room).await;
            assert_eq!(room.stream_height(1), Some(1080));
            room.frame(vec![1]);
            while !read(&mut ws).await.is_binary() {}
            ws.send(Message::binary(vec![0])).await.unwrap();
            ws.send(Message::binary(vec![1, 0, 0, 0, 0, 0, 0]))
                .await
                .unwrap();
            while room.input().unwrap().0 != 1 {
                tokio::task::yield_now().await;
            }
            // Das Bild passt nicht in den 128-Byte-Kanal. Wir lesen es
            // absichtlich nicht zu Ende und wechseln währenddessen die Taste.
            room.frame(vec![7; 128 * 1024]);
            let mut prefix = [0; 32];
            tokio::io::AsyncReadExt::read_exact(ws.get_mut(), &mut prefix)
                .await
                .unwrap();
            ws.send(Message::binary(vec![2, 0, 0, 0, 0, 0, 0]))
                .await
                .unwrap();
            while room.input().unwrap().0 != 2 {
                tokio::task::yield_now().await;
            }
            room.stop();
            while room.0.guest.occupied() {
                tokio::task::yield_now().await;
            }
            assert_eq!(room.stream_height(1), None);
        })
        .await
        .unwrap();
    }

    #[test]
    fn slow_frames_reduce_resolution_per_seat_and_fast_frames_recover_gradually() {
        let ids = vec![
            iroh::SecretKey::generate().public(),
            iroh::SecretKey::generate().public(),
        ];
        let room = Session::split(ids).unwrap();
        let a = room.guest_at(1).unwrap();
        let _picture = a.0.picture.subscribe();
        let quality = &a.0.level;
        let mut fast = 0;
        for _ in 0..5 {
            adapt(quality, &mut fast, Duration::from_millis(170));
        }
        assert_eq!(room.stream_height(1), Some(1080));
        room.set_resolution(super::super::StreamResolution::Auto);
        assert_eq!(room.stream_height(1), Some(180));
        assert_eq!(room.stream_height(2), None);
        let _other = room.guest_at(2).unwrap().0.picture.subscribe();
        assert_eq!(room.stream_height(2), Some(540));
        room.set_fps(StreamFps::Auto);
        assert_eq!(a.resolution(), super::super::StreamResolution::Auto);
        assert_eq!(a.effective_fps(), StreamFps::Fps15);
        assert_eq!(room.guest_at(2).unwrap().effective_fps(), StreamFps::Fps30);
        assert_eq!(room.capture_interval(), StreamFps::Fps30.interval());
        assert_eq!(room.capture_height(1), Some(180));
        assert_eq!(room.capture_height(2), Some(540));
        for _ in 0..14 {
            adapt(quality, &mut fast, Duration::from_millis(22));
        }
        assert_eq!(room.stream_height(1), Some(180));
        for _ in 0..80 {
            adapt(quality, &mut fast, Duration::from_millis(22));
        }
        assert_eq!(room.stream_height(1), Some(1080));
        assert_eq!(a.effective_fps(), StreamFps::Fps60);
        assert_eq!(room.capture_interval(), StreamFps::Fps60.interval());
        room.set_quality(super::super::StreamResolution::P720, StreamFps::Fps15);
        assert_eq!(a.effective_fps(), StreamFps::Fps15);
        assert_eq!(room.capture_interval(), StreamFps::Fps15.interval());
        assert_eq!(room.stream_height(1), Some(720));
        assert_eq!(room.stream_height(2), Some(720));
    }

    async fn key(ws: &mut Client) -> String {
        loop {
            let text = read(ws).await.into_text().unwrap();
            if let Some(key) = text.strip_prefix("audio:") {
                return key.to_owned();
            }
        }
    }

    async fn sound(room: &Session, ticket: &str) -> Client {
        let (server, client) = duplex(2048);
        let mut ws = WebSocketStream::from_raw_socket(client, Role::Client, None).await;
        ws.send(Message::text(ticket.to_owned())).await.unwrap();
        tokio::spawn(super::super::play_sound(server, room.clone()));
        ws
    }

    #[tokio::test]
    async fn sound_requires_the_current_pad_and_ends_on_disconnect() {
        timeout(WAIT, async {
            let ids = vec![
                iroh::SecretKey::generate().public(),
                iroh::SecretKey::generate().public(),
            ];
            let room = Session::split(ids).unwrap();
            let a = room.guest_at(1).unwrap();
            let b = room.guest_at(2).unwrap();
            let mut pad = guest(a).await;
            let mut other = guest(b).await;
            room.audio(vec![123; 480]);
            let ticket = key(&mut pad).await;
            let second = key(&mut other).await;
            assert_ne!(ticket, second);
            let mut wrong = sound(b, &ticket).await;
            assert!(!matches!(wrong.next().await, Some(Ok(Message::Binary(_)))));
            let mut channel = sound(a, &ticket).await;
            while a.0.sound.permit.available_permits() != 0 {
                tokio::task::yield_now().await;
            }
            let mut duplicate = sound(a, &ticket).await;
            assert!(!matches!(
                duplicate.next().await,
                Some(Ok(Message::Binary(_)))
            ));
            room.audio(vec![12; 479]);
            room.audio(vec![-2; 480]);
            assert_eq!(
                read(&mut channel).await,
                Message::binary([254, 255].repeat(480))
            );
            channel.send(Message::binary(vec![0])).await.unwrap();
            drop(pad);
            assert!(!matches!(
                channel.next().await,
                Some(Ok(Message::Binary(_)))
            ));
            let mut again = guest(a).await;
            room.audio(vec![123; 480]);
            assert_ne!(key(&mut again).await, ticket);
            let mut expired = sound(a, &ticket).await;
            assert!(!matches!(
                expired.next().await,
                Some(Ok(Message::Binary(_)))
            ));
            room.stop();
        })
        .await
        .unwrap();
    }
}
