//! Der Browser misst gezeichnete Bilder und Bilddaten. Nur der Host kennt
//! den aktuell gewählten iroh-Weg sowie dessen tatsächliche Umlaufzeit.
use super::{CouchMode, Session, StreamFps, StreamResolution};
use crate::host::StreamSettings;
use crate::paths::current_path;
use iroh::endpoint::Connection;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::{Instant, Interval, MissedTickBehavior, interval};

#[derive(Clone)]
pub(crate) struct ViewerContext {
    connection: Connection,
    apply: Option<Arc<dyn Fn(StreamSettings) -> bool + Send + Sync>>,
}

impl ViewerContext {
    pub(crate) fn guest(connection: Connection) -> Self {
        Self {
            connection,
            apply: None,
        }
    }

    pub(crate) fn relay_test(
        connection: Connection,
        apply: impl Fn(StreamSettings) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            connection,
            apply: Some(Arc::new(apply)),
        }
    }
}

enum Request {
    Stats,
    Apply(&'static str, StreamSettings),
}

pub(super) struct Telemetry {
    requests: mpsc::Sender<Request>,
    test: bool,
}

pub(super) struct Events<'a> {
    session: &'a Session,
    requests: mpsc::Receiver<Request>,
    subscribed: bool,
    tick: Interval,
    next_apply: Instant,
}

impl Telemetry {
    pub(super) fn new(session: &Session) -> (Self, Events<'_>) {
        let (requests, receiver) = mpsc::channel(2);
        let mut tick = interval(Duration::from_secs(1));
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let test = session
            .1
            .as_ref()
            .is_some_and(|viewer| viewer.apply.is_some());
        (
            Self { requests, test },
            Events {
                session,
                requests: receiver,
                subscribed: false,
                tick,
                next_apply: Instant::now(),
            },
        )
    }

    pub(super) fn receive(&self, text: &str) -> bool {
        if text == "stats" {
            return self.requests.try_send(Request::Stats).is_ok();
        }
        if !self.test {
            return false;
        }
        let (name, resolution, fps) = match text {
            "apply:saver" => ("saver", StreamResolution::P540, StreamFps::Fps30),
            "apply:balanced" => ("balanced", StreamResolution::P720, StreamFps::Fps60),
            "apply:high" => ("high", StreamResolution::P1080, StreamFps::Fps60),
            "apply:auto" => ("auto", StreamResolution::Auto, StreamFps::Auto),
            _ => return false,
        };
        self.requests
            .try_send(Request::Apply(name, StreamSettings { resolution, fps }))
            .is_ok()
    }
}

impl Events<'_> {
    pub(super) async fn next(&mut self) -> Option<String> {
        loop {
            tokio::select! {
                _ = self.tick.tick(), if self.subscribed => return Some(self.stats()),
                request = self.requests.recv() => match request? {
                    Request::Stats => self.subscribed = true,
                    Request::Apply(name, settings) => {
                        let apply = self.session.1.as_ref()?.apply.as_ref()?;
                        if self.subscribed && Instant::now() >= self.next_apply {
                            self.next_apply = Instant::now() + Duration::from_secs(1);
                            if apply(settings) {
                                return Some(format!("applied:{name}"));
                            }
                        }
                        return Some("apply-failed".into());
                    }
                }
            }
        }
    }

    fn stats(&self) -> String {
        let viewer = self.session.1.as_ref();
        let path = viewer.and_then(|viewer| current_path(&viewer.connection));
        let kind = match path.as_ref() {
            Some(path) => serde_json::json!(path.kind),
            None if viewer.is_none() => serde_json::json!("local"),
            None => serde_json::json!("unknown"),
        };
        let (mut resolution, fps) = *self.session.0.round.quality.borrow();
        if self.session.mode() == CouchMode::Pong {
            resolution = StreamResolution::P360;
        }
        // Keine IP-Adresse, Relay-URL oder Spielerkennung an den Browser senden.
        let stats = serde_json::json!({
            "path": kind,
            "ping": path.and_then(|path| path.rtt_ms),
            "test": viewer.is_some_and(|viewer| viewer.apply.is_some()),
            "resolution": resolution,
            "fps": fps,
            "capture": *self.session.timing(),
        });
        format!("stats:{stats}")
    }
}

#[cfg(test)]
mod tests {
    use super::super::CaptureTiming;
    use super::*;

    #[tokio::test]
    async fn local_preview_never_gets_permission_to_apply_a_profile() {
        let room = Session::new(CouchMode::Pong);
        let (telemetry, mut events) = Telemetry::new(&room);
        assert!(!telemetry.receive("apply:balanced"));
        assert!(!telemetry.receive("stats:test"));
        assert!(telemetry.receive("stats"));
        let message = events.next().await.unwrap();
        let data: serde_json::Value =
            serde_json::from_str(message.strip_prefix("stats:").unwrap()).unwrap();
        assert_eq!(
            data,
            serde_json::json!({
                "path":"local", "ping":null, "test":false, "resolution":"p360", "fps":"30",
                "capture":null
            })
        );
        room.set_capture_timing(CaptureTiming {
            fps: 58,
            copy: 3,
            encode: 12,
        });
        assert!(
            events
                .stats()
                .contains(r#""capture":{"copy":3,"encode":12,"fps":58}"#)
        );
    }
}
