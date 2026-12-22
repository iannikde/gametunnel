//! Nur der Host sucht auf eigenen Wunsch nach lokalen HTTP-Spielen.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::Empty;
use hyper::{Request, client::conn::http1, header};
use hyper_util::rt::TokioIo;
use tokio::{net::TcpStream, task::JoinSet, time::timeout};

const PORTS: [u16; 9] = [5173, 5174, 5175, 4173, 3000, 3001, 8000, 8080, 8081];
const V4: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const V6: IpAddr = IpAddr::V6(Ipv6Addr::LOCALHOST);

/// Nur Vorschläge. Der Nutzer wählt das Spiel selbst aus.
pub async fn detect() -> Vec<u16> {
    let mut tasks = JoinSet::new();
    for port in PORTS {
        tasks.spawn(async move { probe(&port.to_string()).await.map(|addr| addr.port()) });
    }
    let mut found = vec![];
    while let Some(result) = tasks.join_next().await {
        if let Ok(Some(port)) = result {
            found.push(port);
        }
    }
    found.sort_unstable();
    found
}

pub async fn resolve(input: &str) -> Result<SocketAddr, &'static str> {
    addresses(input).ok_or(
        "Bitte die lokale HTTP-Adresse deines Spiels einfügen, z. B. http://localhost:5173/",
    )?;
    probe(input)
        .await
        .ok_or("Kein Browser-Spiel gefunden. Starte dein Spiel und prüfe die lokale HTTP-Adresse.")
}

fn addresses(input: &str) -> Option<(&'static [IpAddr], u16)> {
    let input = input.trim();
    let input = input.strip_prefix("http://").unwrap_or(input);
    let input = input.strip_suffix('/').unwrap_or(input);
    let (ips, port): (&[IpAddr], _) = match input.rsplit_once(':') {
        Some(("localhost", port)) => (&[V6, V4], port),
        Some(("127.0.0.1", port)) => (&[V4], port),
        Some(("[::1]", port)) => (&[V6], port),
        None => (&[V6, V4], input),
        _ => return None,
    };
    let number = port.parse::<u16>().ok()?;
    (number != 0 && port.bytes().all(|c| c.is_ascii_digit())).then_some((ips, number))
}

async fn probe(input: &str) -> Option<SocketAddr> {
    let (ips, port) = addresses(input)?;
    for ip in ips {
        let target = SocketAddr::new(*ip, port);
        if matches!(
            timeout(Duration::from_secs(2), serves_html(target)).await,
            Ok(Some(true))
        ) {
            return Some(target);
        }
    }
    None
}

// Keine Weiterleitungen verfolgen, keine Antwortinhalte speichern.
async fn serves_html(target: SocketAddr) -> Option<bool> {
    let socket = TcpStream::connect(target).await.ok()?;
    let (mut client, connection) = http1::handshake(TokioIo::new(socket)).await.ok()?;
    let request = Request::get("/")
        .header(header::HOST, format!("localhost:{}", target.port()))
        .header(header::ACCEPT, "text/html")
        .body(Empty::<Bytes>::new())
        .ok()?;
    tokio::spawn(connection);
    let response = client.send_request(request).await.ok()?;
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)?
        .to_str()
        .ok()?;
    Some(
        response.status().is_success()
            && mime
                .split(';')
                .next()?
                .trim()
                .eq_ignore_ascii_case("text/html"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_roots() {
        for input in [
            "5173",
            " localhost:5173 ",
            "http://localhost:5173/",
            "127.0.0.1:5173",
            "http://[::1]:5173",
        ] {
            assert_eq!(addresses(input).unwrap().1, 5173);
        }
        for input in [
            "localhost:0",
            "127.0.0.2:5173",
            "127.0.0.1:3000/api",
            "[::]:80",
            "http://localhost@evil.test:80",
            "localhost:42#x",
            "https://localhost:80",
            "localhost:65536",
            "example.com:3000",
            "192.168.0.1:5173",
            "//localhost:5173",
        ] {
            assert_eq!(addresses(input), None, "{input}");
        }
    }
}
