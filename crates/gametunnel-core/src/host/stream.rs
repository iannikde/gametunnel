//! Nur die Bildqualität überlebt eine Runde. Freigaben bleiben flüchtig.
use super::{HostService, lock};
use crate::config::{load_toml, save_toml};
use crate::couch::{CouchMode, StreamFps, StreamResolution};
use crate::web::WebError;
use tokio_util::sync::CancellationToken;

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct StreamSettings {
    pub resolution: StreamResolution,
    pub fps: StreamFps,
}

impl HostService {
    pub fn stream_settings(&self) -> Result<StreamSettings, WebError> {
        load_toml(&self.inner.dir.path().join("stream.toml")).map_err(|_| WebError::ReadSettings)
    }

    fn save_stream_settings(&self, settings: StreamSettings) -> Result<(), WebError> {
        save_toml(&self.inner.dir.path().join("stream.toml"), &settings)
            .map_err(|_| WebError::SaveSettings)
    }

    pub fn set_couch_quality(
        &self,
        id: Option<&str>,
        settings: StreamSettings,
    ) -> Result<(), WebError> {
        if let Some(id) = id {
            self.apply_stream_settings(id, settings, None)
        } else {
            let _guard = lock(&self.inner.access);
            self.save_stream_settings(settings)
        }
    }

    pub(super) fn apply_stream_settings(
        &self,
        id: &str,
        settings: StreamSettings,
        test: Option<&CancellationToken>,
    ) -> Result<(), WebError> {
        self.update_couch(id, |room, info| {
            // Der Widerruf des Tests benutzt dieselbe Sperre wie update_couch.
            if test.is_some_and(CancellationToken::is_cancelled) {
                return Err(WebError::Expired);
            }
            let mut settings = settings;
            if room.mode() == CouchMode::Pong && test.is_none() {
                // Im Pong-Dialog ist nur die Bildrate einstellbar.
                settings.resolution = self.stream_settings()?.resolution;
            }
            self.save_stream_settings(settings)?;
            if room.mode() == CouchMode::Pong {
                room.set_fps(settings.fps);
            } else {
                room.set_quality(settings.resolution, settings.fps);
                info.resolution = Some(settings.resolution);
            }
            info.fps = Some(settings.fps);
            Ok(())
        })
    }

    pub fn set_couch_paused(&self, id: &str, paused: bool) -> Result<(), WebError> {
        self.update_couch(id, |room, info| {
            room.set_paused(paused);
            info.paused = Some(paused);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::ConfigDir, couch::Session};
    use iroh::{Endpoint, RelayMode, endpoint::presets};

    async fn local_host(dir: &ConfigDir) -> HostService {
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        HostService::start(endpoint, dir.clone()).unwrap()
    }

    #[tokio::test]
    async fn only_quality_survives_a_restart_and_expired_tests_cannot_change_it() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = ConfigDir::new(tmp.path());
        let host = local_host(&dir).await;
        let settings = StreamSettings {
            resolution: StreamResolution::P540,
            fps: StreamFps::Fps30,
        };
        let room = Session::new(CouchMode::Window);
        host.add_couch(room.clone()).unwrap();
        let id = &host.snapshot().web_games[0].id;
        host.set_couch_quality(Some(id), settings).unwrap();
        host.set_couch_paused(id, true).unwrap();
        let expired = CancellationToken::new();
        expired.cancel();
        assert_eq!(
            host.apply_stream_settings(id, StreamSettings::default(), Some(&expired)),
            Err(WebError::Expired)
        );
        assert_eq!(room.resolution(), settings.resolution);
        assert!(room.paused());
        host.shutdown();
        let restarted = local_host(&dir).await;
        assert!(restarted.snapshot().web_games.is_empty());
        assert_eq!(restarted.stream_settings().unwrap(), settings);
        let text = std::fs::read_to_string(dir.path().join("stream.toml")).unwrap();
        let fields: toml::Table = toml::from_str(&text).unwrap();
        assert_eq!(fields.len(), 2);
        assert_eq!(fields["resolution"].as_str(), Some("p540"));
        assert_eq!(fields["fps"].as_str(), Some("30"));
        restarted.shutdown();
    }
}
