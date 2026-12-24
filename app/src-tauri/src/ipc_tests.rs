//! Prüft die Befehle so, wie die Oberfläche sie aufruft: Name und Argumente
//! als JSON in camelCase, Antworten und Fehler als JSON. Läuft mit Tauris
//! Mock-Laufzeit und einem lokalen Endpoint ohne Internet.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use gametunnel_core::ALPN;
use gametunnel_core::app::GameTunnel;
use gametunnel_core::config::ConfigDir;
use gametunnel_core::endpoint::transport_config;
use gametunnel_core::relays::RelaySettings;
use iroh::endpoint::presets;
use iroh::{Endpoint, RelayMode, SecretKey};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

use crate::invoke_handler;
use crate::state::AppState;

/// Herkunft der eigenen Seiten, je nach System.
const LOCAL_ORIGIN: &str = if cfg!(windows) {
    "http://tauri.localhost"
} else {
    "tauri://localhost"
};

struct TestApp {
    _app: App<MockRuntime>,
    webview: WebviewWindow<MockRuntime>,
    dir: PathBuf,
}

impl TestApp {
    fn start() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "gt-ipc-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::SeqCst)
        ));
        let config = ConfigDir::new(&dir);
        let tunnel = tauri::async_runtime::block_on(async move {
            let endpoint = Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .alpns(vec![ALPN.to_vec()])
                .transport_config(transport_config())
                .bind()
                .await
                .expect("Endpoint bindet");
            GameTunnel::with_endpoint(endpoint, config, RelaySettings::default())
                .expect("GameTunnel startet")
        });
        let app = mock_builder()
            .manage(AppState::new(Ok(tunnel)))
            .invoke_handler(invoke_handler())
            .build(mock_context(noop_assets()))
            .expect("App baut");
        let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("Fenster baut");
        Self {
            _app: app,
            webview,
            dir,
        }
    }

    fn call(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        get_ipc_response(
            &self.webview,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: LOCAL_ORIGIN.parse().expect("URL"),
                body: InvokeBody::Json(args),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|body| body.deserialize::<Value>().expect("JSON"))
    }

    fn ok(&self, cmd: &str, args: Value) -> Value {
        self.call(cmd, args)
            .unwrap_or_else(|e| panic!("{cmd} schlug fehl: {e}"))
    }

    fn err(&self, cmd: &str, args: Value) -> Value {
        match self.call(cmd, args) {
            Ok(v) => panic!("{cmd} sollte fehlschlagen, lieferte {v}"),
            Err(e) => e,
        }
    }
}

impl Drop for TestApp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn web_commands_require_a_local_game_and_an_invitation() {
    let app = TestApp::start();
    let peer = SecretKey::generate().public().to_string();
    assert_eq!(
        app.ok("web_https_status", json!({})),
        if cfg!(windows) {
            "missing"
        } else {
            "unsupported"
        }
    );
    for (command, args) in [
        (
            "web_open",
            json!({"hostId": peer, "inviteId": "https://example.com"}),
        ),
        (
            "web_share",
            json!({"name": "Spiel", "address": "http://192.168.1.2:5173/"}),
        ),
        ("web_stop", json!({"gameId": "unknown"})),
        ("web_open_local", json!({"gameId": "unknown"})),
        ("web_invite", json!({"friendId": peer, "gameId": "unknown"})),
    ] {
        assert_eq!(app.err(command, args)["kind"], "invalid");
    }
}

#[test]
fn factorio_needs_an_active_tunnel() {
    let app = TestApp::start();
    let available = app.ok("factorio_available", json!({}));
    assert!(available.is_boolean());
    if !cfg!(windows) {
        assert_eq!(available, false);
    }
    let host = SecretKey::generate().public().to_string();
    let error = app.err(
        "start_factorio",
        json!({"hostId": host, "serverId": "game"}),
    );
    assert_eq!(error["kind"], "invalid");
}

#[test]
fn app_info_and_profiles() {
    let app = TestApp::start();
    let info = app.ok("app_info", json!({}));
    let id = info["id"].as_str().expect("ID");
    assert_eq!(info["invite_link"], format!("gametunnel://join/{id}"));
    assert_eq!(info["start_error"], Value::Null);
    let profiles = app.ok("profiles", json!({}));
    assert!(
        profiles
            .as_array()
            .expect("Liste")
            .iter()
            .any(|p| p["id"] == "satisfactory")
    );
    assert_eq!(app.ok("take_invite", json!({})), Value::Null);
}

#[test]
fn host_adds_profile_and_custom_servers() {
    let app = TestApp::start();
    app.ok("host_add_server", json!({ "profileId": "minecraft" }));
    app.ok(
        "host_add_server",
        json!({ "profileId": "custom", "name": "Mein Spiel", "ports": "tcp:1234, udp:5678" }),
    );
    let status = app.ok("host_status", json!({}));
    let servers = status["servers"].as_array().expect("Server");
    assert_eq!(servers.len(), 2);
    assert_eq!(servers[0]["profile_id"], "minecraft");
    assert_eq!(servers[1]["name"], "Mein Spiel");
    assert_eq!(servers[1]["ports"].as_array().map(Vec::len), Some(2));

    let error = app.err(
        "host_add_server",
        json!({ "profileId": "custom", "ports": "quatsch" }),
    );
    assert_eq!(error["kind"], "invalid");
    let error = app.err("host_add_server", json!({ "profileId": "minecraft" }));
    assert_eq!(error["kind"], "invalid", "Port schon belegt: {error}");
}

#[test]
fn host_password_name_and_target() {
    let app = TestApp::start();
    assert_eq!(
        app.err("host_set_password", json!({ "password": "  " }))["kind"],
        "invalid"
    );
    app.ok("host_set_password", json!({ "password": "Gras-Tisch 42" }));
    app.ok("set_name", json!({ "name": "Alex" }));
    let error = app.err("host_set_target_ip", json!({ "ip": "keine" }));
    assert!(
        error["message"]
            .as_str()
            .unwrap_or("")
            .contains("keine IP-Adresse")
    );
    app.ok("host_set_target_ip", json!({ "ip": "192.168.178.50" }));
    app.ok("host_set_enabled", json!({ "enabled": true }));
    for ip in [
        "127.0.0.1",
        "::1",
        "::ffff:127.0.0.2",
        "0.0.0.0",
        "224.0.0.1",
    ] {
        assert_eq!(
            app.err("host_set_target_ip", json!({ "ip": ip }))["kind"],
            "invalid"
        );
    }

    let status = app.ok("host_status", json!({}));
    assert_eq!(status["has_password"], true);
    assert_eq!(status["enabled"], true);
    assert_eq!(status["name"], "Alex");
    assert_eq!(status["target_ip"], "192.168.178.50");
    assert_eq!(status["target_ip_fixed"], true);
    assert_eq!(app.ok("friend_status", json!({}))["name"], "Alex");

    app.ok("host_set_enabled", json!({ "enabled": false }));
    app.ok("host_set_target_ip", json!({ "ip": null }));
    assert_eq!(app.ok("host_status", json!({}))["target_ip_fixed"], false);
}

#[test]
fn updater_requires_an_installed_build_and_a_previous_check() {
    let app = TestApp::start();
    assert_eq!(app.ok("updates_enabled", json!({})), false);
    assert_eq!(app.ok("experimental_updates", json!({})), false);
    assert!(!app.dir.join("updates.toml").exists());
    app.ok("set_experimental_updates", json!({"enabled":true}));
    assert_eq!(app.ok("experimental_updates", json!({})), true);
    app.ok("set_experimental_updates", json!({"enabled":false}));
    assert_eq!(app.ok("experimental_updates", json!({})), false);
    assert_eq!(app.err("check_update", json!({}))["kind"], "failed");
    let error = app.err(
        "install_update",
        json!({
            "version": "0.2.1",
            "confirmMajor": true,
            "confirmExperimental": true,
            "confirmConnections": true,
        }),
    );
    assert_eq!(error["kind"], "failed");
    assert!(error["message"].as_str().unwrap().contains("erneut"));
}

#[test]
fn friend_adds_host_from_invite_text() {
    let app = TestApp::start();
    let error = app.err(
        "friend_add_host",
        json!({ "text": "hallo", "password": null }),
    );
    assert_eq!(error["kind"], "invalid");

    let own = app.ok("app_info", json!({}))["id"].clone();
    let error = app.err("friend_add_host", json!({ "text": own, "password": null }));
    assert_eq!(error["message"], "Das ist die eigene ID");

    let host = SecretKey::generate().public().to_string();
    let invite = format!("Alex lädt dich ein.\nLink: gametunnel://join/{host}\n");
    let added = app.ok(
        "friend_add_host",
        json!({ "text": invite, "password": "Gras-Tisch 42" }),
    );
    assert_eq!(added, host);
    let status = app.ok("friend_status", json!({}));
    assert_eq!(status["hosts"][0]["id"], host);

    app.ok("friend_remove_host", json!({ "id": host }));
    assert_eq!(app.ok("friend_status", json!({}))["hosts"], json!([]));
    assert_eq!(
        app.err("friend_remove_host", json!({ "id": "kaputt" }))["kind"],
        "invalid"
    );
}

#[test]
fn chat_commands_require_a_saved_peer_and_only_remove_local_history() {
    let app = TestApp::start();
    let id = SecretKey::generate().public().to_string();
    let peer = json!({"id":id});
    assert_eq!(app.err("chat_status", peer.clone())["kind"], "invalid");
    app.ok("friend_add_host", json!({"text":id,"password":null}));
    assert_eq!(
        app.ok("chat_status", peer.clone()),
        json!({"status":"offline","messages":[]})
    );
    assert_eq!(
        app.err("chat_send", json!({"id":id,"text":" "} ))["kind"],
        "invalid"
    );
    assert_eq!(
        app.err("chat_send", json!({"id":id,"text":"Hallo"} ))["kind"],
        "invalid"
    );
    let path = app.dir.join("chats").join(format!("{id}.gtchat"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    // Ein unverschlüsselter Verlauf unter dem neuen Dateinamen wird nie angezeigt.
    let msg_id = "b".repeat(32);
    let msg = json!({"id":msg_id,"text":"Servus","mine":false,"timestamp":123});
    std::fs::write(&path, msg.to_string()).unwrap();
    assert_eq!(app.err("chat_status", peer.clone())["kind"], "failed");
    app.ok("chat_clear", peer.clone());
    assert!(!path.exists());
    std::fs::write(&path, "kaputt").unwrap();
    app.ok("friend_remove_host", peer);
    assert!(!path.exists());
}

#[test]
fn split_commands_reject_unselected_windows_and_overlapping_views() {
    let app = TestApp::start();
    assert_eq!(
        app.err("couch_preview", json!({"windowId":"0"}))["kind"],
        "invalid"
    );
    let guests: Vec<_> = (0..2)
        .map(|_| SecretKey::generate().public().to_string())
        .collect();
    let mut args = json!({"windowId":"77", "layout":{
        "width": 640, "height":360, "regions":[[0,0,320,360],[319,0,320,360]],"guests":guests
    }});
    assert!(
        app.err("couch_split", args.clone())["message"]
            .as_str()
            .unwrap()
            .contains("überlappen")
    );
    args["layout"]["regions"][1][0] = json!(320);
    assert_eq!(app.err("couch_split", args)["kind"], "invalid");
    assert_eq!(app.ok("host_status", json!({}))["web_games"], json!([]));
}

#[test]
fn peer_versions_are_hidden_by_default_and_saved_per_profile() {
    let app = TestApp::start();
    assert_eq!(app.ok("show_peer_versions", json!({})), false);
    assert!(!app.dir.join("display.toml").exists());
    app.ok("set_show_peer_versions", json!({"enabled":true}));
    assert_eq!(app.ok("show_peer_versions", json!({})), true);
    assert_eq!(TestApp::start().ok("show_peer_versions", json!({})), false);
    app.ok("set_show_peer_versions", json!({"enabled":false}));
    assert_eq!(app.ok("show_peer_versions", json!({})), false);
    std::fs::write(app.dir.join("display.toml"), "show_peer_versions = 1").unwrap();
    assert_eq!(app.err("show_peer_versions", json!({}))["kind"], "failed");
}

#[test]
fn self_invitation_is_opt_in_and_independent_of_pong() {
    let app = TestApp::start();
    assert_eq!(app.ok("self_invite_id", json!({})), Value::Null);
    std::fs::create_dir_all(&app.dir).unwrap();
    std::fs::write(app.dir.join("couch.toml"), "pong = true\n").unwrap();
    assert_eq!(app.ok("self_invite_id", json!({})), Value::Null);
    let enable = json!({"enabled":true});
    let guest = app.ok("set_self_invite_enabled", enable.clone());
    assert!(guest.as_str().unwrap().parse::<iroh::EndpointId>().is_ok());
    assert_ne!(guest, app.ok("app_info", json!({}))["id"]);
    assert_eq!(app.ok("pong_enabled", json!({})), true);
    app.ok("set_pong_enabled", json!({"enabled":false}));
    assert_eq!(app.ok("self_invite_id", json!({})), guest);
    assert_eq!(
        app.ok("set_self_invite_enabled", json!({"enabled":false})),
        Value::Null
    );
    assert_eq!(app.ok("self_invite_id", json!({})), Value::Null);
    let err = app.err(
        "web_open_self",
        json!({"gameId":"invalid","friendId":guest}),
    );
    assert_eq!(err["kind"], "invalid");
    assert_eq!(app.ok("set_self_invite_enabled", enable), guest);
    assert_eq!(app.ok("pong_enabled", json!({})), false);
}

#[test]
fn couch_pong_requires_no_address_and_stops_with_its_grant() {
    let app = TestApp::start();
    let start = json!({"windowId":null});
    assert_eq!(app.ok("pong_enabled", json!({})), false);
    assert_eq!(app.err("couch_start", start.clone())["kind"], "invalid");
    app.ok("set_pong_enabled", json!({"enabled":true}));
    assert_eq!(app.ok("pong_enabled", json!({})), true);
    assert_eq!(app.call("couch_start", start.clone()).unwrap(), Value::Null);
    let status = app.call("host_status", json!({})).unwrap();
    let game = &status["web_games"][0];
    assert_eq!(game["couch"], "pong");
    assert_eq!(game["fps"], "30");
    app.ok(
        "couch_quality",
        json!({"gameId":game["id"], "resolution":"p1080", "fps":"60"}),
    );
    assert_eq!(
        app.ok("host_status", json!({}))["web_games"][0]["fps"],
        "60"
    );
    let id = json!({"gameId":game["id"]});
    assert!(app.call("couch_status", id.clone()).unwrap().is_string());
    assert!(app.call("couch_start", start).is_err());
    app.call("web_stop", id.clone()).unwrap();
    assert!(app.call("couch_status", id).is_err());
    app.ok("set_pong_enabled", json!({"enabled":false}));
    assert_eq!(app.ok("pong_enabled", json!({})), false);
    assert_eq!(
        app.err("couch_start", json!({"windowId":null}))["kind"],
        "invalid"
    );
}

#[test]
fn stream_settings_and_pause_are_scoped_to_the_host() {
    let app = TestApp::start();
    let defaults = json!({"resolution":"p1080","fps":"30"});
    assert_eq!(app.ok("stream_settings", json!({})), defaults);
    let custom = json!({"resolution":"p720","fps":"60"});
    app.ok(
        "couch_quality",
        json!({"gameId":null,"resolution":"p720","fps":"60"}),
    );
    assert_eq!(app.ok("stream_settings", json!({})), custom);
    app.ok("set_pong_enabled", json!({"enabled":true}));
    app.ok("couch_start", json!({"windowId":null}));
    let game = &app.ok("host_status", json!({}))["web_games"][0];
    assert_eq!(game["fps"], "60");
    assert_eq!(game["paused"], false);
    for paused in [true, false] {
        app.ok("couch_pause", json!({"gameId":game["id"], "paused":paused}));
        assert_eq!(
            app.ok("host_status", json!({}))["web_games"][0]["paused"],
            paused
        );
    }
    app.err(
        "couch_quality",
        json!({"gameId":game["id"],"resolution":"p720","fps":"120"}),
    );
    app.err(
        "couch_quality",
        json!({"gameId":"expired","resolution":"p360","fps":"15"}),
    );
    assert_eq!(app.ok("stream_settings", json!({})), custom);
    app.ok(
        "couch_quality",
        json!({"gameId":game["id"],"resolution":"auto","fps":"auto"}),
    );
    assert_eq!(
        app.ok("host_status", json!({}))["web_games"][0]["fps"],
        "auto"
    );
    app.ok("web_stop", json!({"gameId":game["id"]}));
    app.err("couch_pause", json!({"gameId":game["id"],"paused":true}));
    assert_eq!(
        app.ok("stream_settings", json!({})),
        json!({"resolution":"p720","fps":"auto"})
    );
}

#[test]
fn driver_installation_does_not_run_during_an_app_update() {
    use tauri::Manager;
    let app = TestApp::start();
    let state = app._app.state::<AppState>();
    let _guard = state.update.try_lock().unwrap();
    let error = app.err("couch_install_driver", json!({}));
    assert!(error["message"].as_str().unwrap().contains("Update"));
}

#[test]
#[cfg(not(windows))]
fn unsupported_platform_never_downloads_drivers() {
    let app = TestApp::start();
    assert_eq!(
        app.err("couch_install_driver", json!({}))["kind"],
        "invalid"
    );
    assert_eq!(
        app.ok("couch_options", json!({})),
        json!({
            "supported": false, "driver": false, "restart_required":false, "windows":[], "minimized":[]
        })
    );
}
