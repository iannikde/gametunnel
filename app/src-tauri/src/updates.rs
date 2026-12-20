//! Signierte Updates für die Windows-Installer. Alle Downloadziele und die
//! angebotene Version stammen aus der Prüfung im Rust-Prozess.

use std::time::Duration;

use gametunnel_core::friend::SessionState;
use semver::Version;
use serde::Serialize;
use tauri::utils::{config::BundleType, platform::bundle_type};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};
use ts_rs::TS;

use crate::commands::CommandError;
use crate::state::AppState;
use crate::{events, shutdown_tunnel};

const PUBLIC_KEY: Option<&str> = option_env!("GAMETUNNEL_UPDATER_PUBLIC_KEY");
const RELEASES: &str = "https://github.com/iannikde/gametunnel/releases/download";
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Option<String>,
    pub major: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Installer {
    Nsis,
    Msi,
}

impl Installer {
    fn current() -> Option<Self> {
        if !cfg!(all(windows, target_arch = "x86_64")) {
            return None;
        }
        match bundle_type()? {
            BundleType::Nsis => Some(Self::Nsis),
            BundleType::Msi => Some(Self::Msi),
            _ => None,
        }
    }

    fn target(self) -> &'static str {
        match self {
            Self::Nsis => "windows-x86_64-nsis",
            Self::Msi => "windows-x86_64-msi",
        }
    }

    fn url(self, version: &str) -> String {
        let suffix = match self {
            Self::Nsis => "-setup.exe",
            Self::Msi => "_en-US.msi",
        };
        format!("{RELEASES}/v{version}/GameTunnel_{version}_x64{suffix}")
    }
}

pub fn setup<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    if let Some(key) = PUBLIC_KEY.map(str::trim).filter(|key| !key.is_empty())
        && let Some(installer) = Installer::current()
    {
        app.plugin(
            tauri_plugin_updater::Builder::new()
                .pubkey(key)
                .target(installer.target())
                .build(),
        )?;
        app.manage(installer);
    }
    Ok(())
}

#[tauri::command]
pub fn updates_enabled<R: Runtime>(app: AppHandle<R>) -> bool {
    app.try_state::<Installer>().is_some()
}

fn newer_stable(current: &Version, next: &Version) -> bool {
    next.pre.is_empty() && next.build.is_empty() && next > current
}

fn updater<R: Runtime>(app: &AppHandle<R>) -> Result<Updater, CommandError> {
    if app.try_state::<Installer>().is_none() {
        return Err(CommandError::failed(
            "Für diese Installation sind keine Updates eingerichtet.",
        ));
    }
    let handle = app.clone();
    app.updater_builder()
        .timeout(CHECK_TIMEOUT)
        .version_comparator(|current, release| newer_stable(&current, &release.version))
        .on_before_exit(move || {
            // Der Windows-Installer beendet die App ohne das übliche ExitRequested.
            // install() läuft deshalb auf einem eigenen blockierenden Thread.
            handle.state::<AppState>().begin_quit();
            tauri::async_runtime::block_on(shutdown_tunnel(&handle));
            handle.cleanup_before_exit();
        })
        .build()
        .map_err(|_| CommandError::failed("Die Update-Suche konnte nicht gestartet werden."))
}

fn invalid_update() -> CommandError {
    CommandError::failed(
        "Das Update passt nicht zu dieser Installation. Suche erneut nach Updates.",
    )
}

fn info(installer: Installer, update: &Update) -> Result<UpdateInfo, CommandError> {
    let current = Version::parse(&update.current_version).map_err(|_| invalid_update())?;
    let next = Version::parse(&update.version).map_err(|_| invalid_update())?;
    if !newer_stable(&current, &next)
        || update.download_url.as_str() != installer.url(&update.version)
        || update.signature.trim().is_empty()
    {
        return Err(invalid_update());
    }
    Ok(UpdateInfo {
        version: update.version.clone(),
        notes: update
            .body
            .as_ref()
            .map(|text| text.chars().take(500).collect()),
        major: next.major != current.major,
    })
}

fn busy() -> CommandError {
    CommandError::failed("GameTunnel prüft oder installiert bereits ein Update.")
}

#[tauri::command]
pub async fn check_update<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> Result<Option<UpdateInfo>, CommandError> {
    let mut pending = state.update.try_lock().map_err(|_| busy())?;
    let result = updater(&app)?.check().await.map_err(|_| {
        CommandError::failed("Update-Suche fehlgeschlagen. Prüfe deine Internetverbindung und versuche es später erneut.")
    })?;
    let Some(update) = result else {
        *pending = None;
        return Ok(None);
    };
    let details = info(*app.state::<Installer>(), &update)?;
    *pending = Some(update.raw_json);
    Ok(Some(details))
}

fn active_connections(state: &AppState) -> Result<bool, CommandError> {
    let tunnel = state.tunnel()?;
    Ok(tunnel.host.snapshot().enabled
        || tunnel
            .friend
            .snapshot()
            .hosts
            .iter()
            .any(|peer| peer.state == SessionState::Online))
}

fn confirm(
    major: bool,
    connected: bool,
    confirm_major: bool,
    confirm_connections: bool,
) -> Result<(), CommandError> {
    if major && !confirm_major {
        return Err(CommandError::invalid(
            "Bestätige zuerst den Wechsel der Hauptversion.",
        ));
    }
    if connected && !confirm_connections {
        return Err(CommandError::invalid(
            "Es gibt eine aktive Verbindung. Bestätige das Update erneut, um sie zu trennen.",
        ));
    }
    Ok(())
}

#[tauri::command]
pub async fn install_update<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    version: String,
    confirm_major: bool,
    confirm_connections: bool,
) -> Result<(), CommandError> {
    let pending = state.update.try_lock().map_err(|_| busy())?;
    let manifest = pending.as_ref().ok_or_else(invalid_update)?;
    let mut update = updater(&app)?
        .restore_update(manifest.clone())
        .map_err(|_| invalid_update())?
        .ok_or_else(invalid_update)?;
    let details = info(*app.state::<Installer>(), &update)?;
    if details.version != version {
        return Err(invalid_update());
    }
    let confirmed = || {
        confirm(
            details.major,
            active_connections(&state)?,
            confirm_major,
            confirm_connections,
        )
    };
    confirmed()?;
    let bytes = download(&app, &mut update).await?;
    // Während des Downloads kann eine neue Spielrunde begonnen haben.
    confirmed()?;
    let _ = app.emit(events::UPDATE_PROGRESS, 100u8);
    let env = app.env();
    let result = tauri::async_runtime::spawn_blocking(move || update.install(bytes)).await;
    if state.is_quitting() {
        // ShellExecute kann auch nach dem Aufräumen scheitern. Die alte
        // Version neu starten, damit kein unsichtbarer Prozess übrig bleibt.
        tracing::error!("Der Windows-Installer konnte nicht gestartet werden.");
        tauri::process::restart(&env);
    }
    result
        .map_err(|_| CommandError::failed("Die Installation wurde unterbrochen."))?
        .map_err(|_| CommandError::failed("Der Installer konnte nicht vorbereitet werden."))
}

async fn download<R: Runtime>(
    app: &AppHandle<R>,
    update: &mut Update,
) -> Result<Vec<u8>, CommandError> {
    update.timeout = Some(DOWNLOAD_TIMEOUT);
    let mut downloaded = 0u64;
    let mut last = 0;
    let progress = |size: usize, total: Option<u64>| {
        downloaded += size as u64;
        if let Some(length) = total.filter(|n| *n > 0) {
            // 100 % erst nach erfolgreicher Prüfung der Signatur anzeigen.
            let percent = (downloaded.saturating_mul(100) / length).min(99) as u8;
            if percent > last {
                last = percent;
                let _ = app.emit(events::UPDATE_PROGRESS, percent);
            }
        }
    };
    update.download(progress, || {}).await.map_err(|_| {
        CommandError::failed(
            "Download oder Signaturprüfung fehlgeschlagen. Es wurde nichts installiert.",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use tauri::test::{mock_builder, mock_context, noop_assets};

    // Öffentliche Testdaten des Tauri-Updaters 2.14.1 für die vier Bytes „test“.
    const TEST_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEE0OUVGNDc0NkZBNkU2RDcKUldUWDVxWnZkUFNlcERHV2cyYno4bjZBclFuQk13Z1FLMWdlVm9zb3JjYkx6Y3VuRCtLSitjWWU=";
    const TEST_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUWDVxWnZkUFNlcFBGMnpzanZQL0wvVFF0QkxSbldSdmFxKzRvbUsxVUV1Z3RRcC9VU3JHaUkxdjc2MnNEeTNpZDNhb3I3YlJDOUVUeWVvdDZsTUhIcldvWjVoalVNMVFjPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkxNjQ5MDUxCWZpbGU6cGF5bG9hZAl2ZXJzaW9uOjIuMC4wCkREcTJDTE9FbDVjUW1DMmVKUkhsblpQVlZpT1pzdTFDanBQS1FvZWk0QS9YQmZrRHFHTzBCK1FNcmNySGdFUTVxVjNtbmU3NXRkRldoSnBxVVhoOUFBPT0=";

    fn test_updater(installer: Installer) -> Updater {
        let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let mut context = mock_context(noop_assets());
        context.config_mut().plugins = serde_json::from_value(config["plugins"].clone()).unwrap();
        context.package_info_mut().version = Version::new(0, 2, 0);
        let app = mock_builder().build(context).unwrap();
        app.handle()
            .plugin(
                tauri_plugin_updater::Builder::new()
                    .pubkey(TEST_KEY)
                    .target(installer.target())
                    .build(),
            )
            .unwrap();
        app.manage(installer);
        updater(app.handle()).unwrap()
    }

    fn manifest(version: &str) -> Value {
        json!({
            "version": version,
            "notes": "Ein kurzer Test.",
            "platforms": {
                "windows-x86_64-nsis": {
                    "url": format!("https://github.com/iannikde/gametunnel/releases/download/v{version}/GameTunnel_{version}_x64-setup.exe"),
                    "signature": TEST_SIGNATURE,
                },
                "windows-x86_64-msi": {
                    "url": format!("https://github.com/iannikde/gametunnel/releases/download/v{version}/GameTunnel_{version}_x64_en-US.msi"),
                    "signature": TEST_SIGNATURE,
                },
            }
        })
    }

    #[test]
    fn updates_only_to_new_stable_versions() {
        let updater = test_updater(Installer::Nsis);
        for version in ["0.1.9", "0.2.0", "0.3.0-beta.1", "2.0.0+build"] {
            assert!(updater.restore_update(manifest(version)).unwrap().is_none());
        }
        let update = updater.restore_update(manifest("0.2.10")).unwrap().unwrap();
        let details = info(Installer::Nsis, &update).unwrap();
        assert_eq!(details.version, "0.2.10");
        assert!(!details.major);
    }

    #[test]
    fn installer_and_signed_version_must_match() {
        for installer in [Installer::Nsis, Installer::Msi] {
            let updater = test_updater(installer);
            let update = updater.restore_update(manifest("2.0.0")).unwrap().unwrap();
            let details = info(installer, &update).unwrap();
            assert!(details.major);
            assert_eq!(details.notes.as_deref(), Some("Ein kurzer Test."));
            update.verify(b"test").unwrap();
            assert!(update.verify(b"Test").is_err());
            let wrong_version = updater.restore_update(manifest("2.0.1")).unwrap().unwrap();
            assert!(wrong_version.verify(b"test").is_err());
        }
    }

    #[test]
    fn unrelated_urls_and_other_installers_are_rejected() {
        let installer = Installer::Nsis;
        let updater = test_updater(installer);
        let mut update = updater.restore_update(manifest("2.0.0")).unwrap().unwrap();
        assert!(info(Installer::Msi, &update).is_err());
        update.download_url = "https://example.org/setup.exe".parse().unwrap();
        assert!(info(installer, &update).is_err());
        let mut missing = manifest("2.0.0");
        missing["platforms"]
            .as_object_mut()
            .unwrap()
            .remove(installer.target());
        assert!(updater.restore_update(missing).is_err());
    }

    #[test]
    fn major_version_and_active_connections_need_separate_consent() {
        assert!(confirm(false, false, false, false).is_ok());
        assert!(confirm(true, true, true, true).is_ok());
        assert!(confirm(true, false, false, true).is_err());
        assert!(confirm(false, true, true, false).is_err());
        assert!(confirm(true, true, false, true).is_err());
        assert!(confirm(true, true, true, false).is_err());
    }
}
