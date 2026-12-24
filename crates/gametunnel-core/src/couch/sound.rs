//! Eigener, kurz gepufferter Tonkanal. Das zufällige Ticket gilt nur für die
//! aktive Controller-Verbindung. Eine Vorschau erhält weder Ticket noch Ton.
use super::{CouchMode, Session};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::{Semaphore, broadcast, watch},
    time::timeout,
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        protocol::{Role, WebSocketConfig},
    },
};

#[derive(Clone)]
pub(super) enum Ticket {
    Closed,
    Waiting,
    Active(String),
}

pub(super) struct Sound {
    pub ticket: watch::Sender<Ticket>,
    chunks: broadcast::Sender<(u64, Bytes)>,
    pub(super) permit: Semaphore,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            ticket: watch::channel(Ticket::Closed).0,
            chunks: broadcast::channel(4).0,
            permit: Semaphore::new(1),
        }
    }
}

impl Sound {
    pub fn revoke(&self) {
        self.ticket.send_replace(Ticket::Closed);
    }

    fn send(&self, generation: u64, bytes: &Bytes) {
        // Ohne aktiven Browser erzeugt der Adapter weder Berechtigungen
        // noch eine Aufzeichnung. Nur das erste Paket meldet den Ton an.
        if self.ticket.receiver_count() == 0 {
            return;
        }
        self.ticket.send_if_modified(|ticket| {
            if !matches!(ticket, Ticket::Waiting) {
                return false;
            }
            let Ok(key) = crate::web::random_id() else {
                return false;
            };
            *ticket = Ticket::Active(key);
            true
        });
        let _ = self.chunks.send((generation, bytes.clone()));
    }
}

impl Session {
    /// 20 ms PCM vom ausgewählten Spiel. Alle Plätze hören denselben Mix.
    pub fn audio(&self, samples: Vec<i16>) {
        if samples.len() != 480 || self.stopped() || self.mode() == CouchMode::Pong {
            return;
        }
        let Some(generation) = self.stream_generation() else {
            return;
        };
        let bytes: Bytes = samples.into_iter().flat_map(i16::to_le_bytes).collect();
        if self.mode() == CouchMode::Window {
            self.0.sound.send(generation, &bytes);
        }
        for (_, guest) in &self.0.guests {
            guest.0.sound.send(generation, &bytes);
        }
    }
}

pub(crate) async fn play_sound<S: AsyncRead + AsyncWrite + Unpin>(io: S, session: Session) {
    let room = &session.0;
    let sound = &room.sound;
    if session.stopped() || !room.guest.occupied() {
        return;
    }
    let mut ticket = sound.ticket.subscribe();
    let Ticket::Active(expected) = ticket.borrow_and_update().clone() else {
        return;
    };
    let config = WebSocketConfig::default()
        .max_message_size(Some(32))
        .max_frame_size(Some(32));
    let mut socket = WebSocketStream::from_raw_socket(io, Role::Server, Some(config)).await;
    let Ok(Some(Ok(Message::Text(key)))) = timeout(Duration::from_secs(2), socket.next()).await
    else {
        return;
    };
    if key.as_str() != expected {
        return;
    }
    let Ok(_permit) = sound.permit.try_acquire() else {
        return;
    };
    let mut chunks = sound.chunks.subscribe();
    let stream = async {
        let mut pending = 0;
        let mut last_ack = tokio::time::Instant::now();
        loop {
            tokio::select! {
                _ = tokio::time::sleep_until(last_ack + Duration::from_secs(2)), if pending > 0 => return,
                packet = chunks.recv() => {
                    let Ok((generation, bytes)) = packet else { continue };
                    // Bei Rückstau verwerfen wir alte Töne, statt sie nachzuspielen.
                    if pending >= 6 || session.stream_generation() != Some(generation) { continue; }
                    if !matches!(timeout(Duration::from_millis(250),socket.send(Message::binary(bytes))).await,Ok(Ok(()))) { return; }
                    if pending == 0 { last_ack = tokio::time::Instant::now(); }
                    pending += 1;
                }
                next = socket.next() => {
                    let Some(Ok(Message::Binary(data))) = next else { return };
                    if data.as_ref() != [0] || pending == 0 { return; }
                    last_ack = tokio::time::Instant::now();
                    pending -= 1;
                }
            }
        }
    };
    tokio::select! {
        biased;
        _ = room.round.stop.cancelled() => {},
        _ = ticket.changed() => {},
        _ = stream => {},
    }
}
