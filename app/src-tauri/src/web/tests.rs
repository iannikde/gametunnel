//! Echter HTTP-Server, zwei lokale iroh-Endpoints und TLS mit einem allein
//! für diesen Test im Speicher als vertrauenswürdig gesetzten Zertifikat.

use std::{
    net::{Ipv4Addr, SocketAddr},
    time::Duration,
};

use gametunnel_core::{
    ALPN,
    browser_proxy::{self, BrowserAccess, BrowserSession},
    config::ConfigDir,
    endpoint::transport_config,
    friend::{FriendService, SessionState},
    host::HostService,
};
use iroh::{
    Endpoint, EndpointAddr, RelayMode, TransportAddr, address_lookup::MemoryLookup,
    endpoint::presets,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tokio_rustls::{
    TlsConnector,
    client::TlsStream,
    rustls::{ClientConfig, RootCertStore, pki_types::ServerName},
};

use super::{Notifications, web_identity};

async fn endpoint(host: Option<&Endpoint>) -> Endpoint {
    let lookup = MemoryLookup::new();
    if let Some(host) = host {
        let sockets = host
            .bound_sockets()
            .into_iter()
            .filter(|s| s.is_ipv4())
            .map(|s| TransportAddr::Ip(SocketAddr::from((Ipv4Addr::LOCALHOST, s.port()))));
        lookup.add_endpoint_info(EndpointAddr::from_parts(host.id(), sockets));
    }
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .address_lookup(lookup)
        .alpns(vec![ALPN.to_vec()])
        .transport_config(transport_config())
        .bind()
        .await
        .unwrap()
}

async fn headers(stream: &mut (impl AsyncRead + Unpin)) -> String {
    let mut buffer = vec![];
    while !buffer.ends_with(b"\r\n\r\n") {
        assert!(buffer.len() < 8192);
        buffer.push(stream.read_u8().await.unwrap());
    }
    String::from_utf8(buffer).unwrap()
}

async fn game_server() -> SocketAddr {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let request = headers(&mut stream).await;
                if request.starts_with("GET /socket ") {
                    stream.write_all(b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n").await.unwrap();
                    let (mut reader, mut writer) = stream.split();
                    let _ = tokio::io::copy(&mut reader, &mut writer).await;
                } else {
                    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: 5\r\n\r\nSpiel").await.unwrap();
                }
            });
        }
    });
    addr
}

async fn browser(authority: &str, der: &[u8]) -> TlsStream<TcpStream> {
    let (name, port) = authority.split_once(':').unwrap();
    let mut roots = RootCertStore::empty();
    roots.add(der.to_vec().into()).unwrap();
    let config = ClientConfig::builder_with_provider(iroh::tls::default_provider())
        .with_protocol_versions(&[&tokio_rustls::rustls::version::TLS13])
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port.parse::<u16>().unwrap()))
        .await
        .unwrap();
    TlsConnector::from(std::sync::Arc::new(config))
        .connect(ServerName::try_from(name.to_owned()).unwrap(), socket)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn local_http_over_https_with_live_revocation() {
    timeout(Duration::from_secs(30), play())
        .await
        .expect("Zeitüberschreitung beim Browser-Spiel");
}

#[tokio::test]
async fn local_preview_needs_no_friend_or_active_host() {
    let temp = tempfile::tempdir().unwrap();
    let server = endpoint(None).await;
    let host = HostService::start(server.clone(), ConfigDir::new(temp.path())).unwrap();
    host.add_web_game("Vorschau", game_server().await).unwrap();
    let game_id = host.snapshot().web_games[0].id.clone();
    assert!(!host.snapshot().enabled);
    let (identity, der) = web_identity::for_test();
    let session = BrowserSession::start(
        BrowserAccess::Local(host.local_web_game(&game_id).unwrap()),
        &identity.suffix,
        identity.tls,
    )
    .await
    .unwrap();
    let authority = session
        .url()
        .unwrap()
        .strip_prefix("https://")
        .unwrap()
        .trim_end_matches('/');
    let mut socket = browser(authority, &der).await;
    socket
        .write_all(format!("GET / HTTP/1.1\r\nHost: {authority}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let reply = timeout(Duration::from_secs(5), headers(&mut socket))
        .await
        .unwrap();
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    host.remove_web_game(&game_id).unwrap();
    assert!(session.url().is_none());
    host.shutdown();
    server.close().await;
}

async fn play() {
    let addr = game_server().await;
    let target = browser_proxy::resolve(&format!("http://{addr}/"))
        .await
        .unwrap();
    assert_eq!(target, addr);
    let temp = tempfile::tempdir().unwrap();
    let server = endpoint(None).await;
    let player = endpoint(Some(&server)).await;
    let host =
        HostService::start(server.clone(), ConfigDir::new(temp.path().join("host"))).unwrap();
    host.set_target_ip(Some("192.0.2.1".parse().unwrap()))
        .unwrap();
    host.set_password("Testspiel").unwrap();
    host.add_web_game("Kartenspiel", target).unwrap();
    host.set_enabled(true).unwrap();
    let friend =
        FriendService::start_with_web(player.clone(), ConfigDir::new(temp.path().join("friend")))
            .unwrap();
    friend.add_host(server.id(), Some("Testspiel")).unwrap();
    let mut status = friend.status();
    status
        .wait_for(|s| s.hosts[0].state == SessionState::Online)
        .await
        .unwrap();
    let game_id = host.snapshot().web_games[0].id.clone();
    let mut alerts = Notifications::default();
    assert!(!alerts.received(&friend.snapshot()));
    host.invite_web_game(&player.id(), &game_id).unwrap();
    let invited = status
        .wait_for(|s| !s.hosts[0].web_invites.is_empty())
        .await
        .unwrap()
        .clone();
    assert!(alerts.received(&invited));
    assert!(!alerts.received(&invited));

    let access = friend
        .web_access(&server.id(), &invited.hosts[0].web_invites[0].id)
        .unwrap();
    let cancel = access.cancellation();
    let (identity, der) = web_identity::for_test();
    let session = BrowserSession::start(
        BrowserAccess::Invited(access),
        &identity.suffix,
        identity.tls,
    )
    .await
    .unwrap();
    let authority = session
        .url()
        .unwrap()
        .strip_prefix("https://")
        .unwrap()
        .trim_end_matches('/');
    for invalid in [
        "Host: localhost".to_string(),
        format!("Host: {authority}\r\nOrigin: https://example.com"),
    ] {
        let mut socket = browser(authority, &der).await;
        socket
            .write_all(format!("GET / HTTP/1.1\r\n{invalid}\r\n\r\n").as_bytes())
            .await
            .unwrap();
        assert!(headers(&mut socket).await.starts_with("HTTP/1.1 403"));
    }
    let mut socket = browser(authority, &der).await;
    socket
        .write_all(format!("GET / HTTP/1.1\r\nHost: {authority}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let reply = headers(&mut socket).await;
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    let mut body = [0; 5];
    socket.read_exact(&mut body).await.unwrap();
    assert_eq!(&body, b"Spiel");

    let handshake = format!(
        "GET /socket HTTP/1.1\r\nHost: {authority}\r\nOrigin: https://{authority}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
    );
    socket.write_all(handshake.as_bytes()).await.unwrap();
    let reply = headers(&mut socket).await;
    assert!(reply.starts_with("HTTP/1.1 101"), "{reply}");
    socket.write_all(b"Hallo").await.unwrap();
    socket.read_exact(&mut body).await.unwrap();
    assert_eq!(&body, b"Hallo");
    host.remove_web_game(&game_id).unwrap();
    cancel.cancelled().await;
    assert!(session.url().is_none());
    assert!(socket.read_u8().await.is_err());
    friend.shutdown();
    host.shutdown();
    player.close().await;
    server.close().await;
}
