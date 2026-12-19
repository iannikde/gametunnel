//! Netzwerk-Helfer: LAN-Adresse des Hosts und Loopback-Adressen beim Freund.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};

/// Ermittelt die LAN-Adresse dieses Rechners.
///
/// Der Host verbindet sich über diese Adresse mit dem Spielserver, nicht über
/// 127.0.0.1. Sonst bekämen Freunde am Server lokale Sonderrechte
/// (Satisfactory: `AllowInsecureLocalAccess`).
///
/// Ein UDP-`connect` sendet nichts, er fragt nur die Routing-Tabelle.
pub fn lan_ip() -> io::Result<IpAddr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    // TEST-NET-1 (RFC 5737): wird über das Standard-Gateway geroutet, nie erreicht.
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
    let ip = socket.local_addr()?.ip();
    if ip.is_unspecified() || ip.is_loopback() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "keine LAN-Adresse gefunden (kein Netzwerk?)",
        ));
    }
    Ok(ip)
}

/// Loopback-Adresse für den N-ten Host beim Freund (N ab 2).
pub fn friend_loopback(index: u8) -> Ipv4Addr {
    Ipv4Addr::new(127, 0, 0, index.max(2))
}

/// Prüft, ob sich auf `ip` lauschen lässt. macOS kennt ohne Alias nur 127.0.0.1.
pub fn loopback_usable(ip: Ipv4Addr) -> bool {
    std::net::UdpSocket::bind((ip, 0)).is_ok()
}

/// Wählt die Loopback-Adresse für einen Host: die gewünschte, wenn das
/// System sie kennt, sonst 127.0.0.1.
pub fn choose_loopback(preferred: Ipv4Addr) -> (Ipv4Addr, bool) {
    if loopback_usable(preferred) {
        (preferred, false)
    } else {
        (Ipv4Addr::LOCALHOST, true)
    }
}

/// Ergebnis der Prüfung einer Loopback-Adresse (Prüfpunkt 2).
#[derive(Debug, Clone)]
pub struct LoopbackCheck {
    pub ip: Ipv4Addr,
    pub tcp: Result<(), String>,
    pub udp: Result<(), String>,
}

/// Prüft für 127.0.0.2 bis 127.0.0.`last`, ob TCP und UDP ohne Einrichtung gehen.
pub async fn check_loopback_range(last: u8) -> Vec<LoopbackCheck> {
    let mut results = Vec::new();
    for n in 2..=last.max(2) {
        let ip = Ipv4Addr::new(127, 0, 0, n);
        results.push(LoopbackCheck {
            ip,
            tcp: check_tcp(ip).await.map_err(|e| e.to_string()),
            udp: check_udp(ip).await.map_err(|e| e.to_string()),
        });
    }
    results
}

async fn check_tcp(ip: Ipv4Addr) -> io::Result<()> {
    let listener = TcpListener::bind((ip, 0)).await?;
    let addr = listener.local_addr()?;
    let accept = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await?;
        let mut buf = [0u8; 4];
        stream.read_exact(&mut buf).await?;
        stream.write_all(&buf).await?;
        io::Result::Ok(())
    });
    let mut client = with_timeout(TcpStream::connect(addr)).await?;
    client.write_all(b"ping").await?;
    let mut buf = [0u8; 4];
    with_timeout(client.read_exact(&mut buf)).await?;
    accept.await.map_err(io::Error::other)??;
    expect_echo(&buf)
}

async fn check_udp(ip: Ipv4Addr) -> io::Result<()> {
    let server = UdpSocket::bind((ip, 0)).await?;
    let server_addr = server.local_addr()?;
    let client = UdpSocket::bind((ip, 0)).await?;
    client.send_to(b"ping", server_addr).await?;
    let mut buf = [0u8; 16];
    let (n, from) = with_timeout(server.recv_from(&mut buf)).await?;
    server.send_to(&buf[..n], from).await?;
    let (n, _) = with_timeout(client.recv_from(&mut buf)).await?;
    expect_echo(&buf[..n])
}

fn expect_echo(buf: &[u8]) -> io::Result<()> {
    if buf == b"ping" {
        Ok(())
    } else {
        Err(io::Error::other("falsche Antwort"))
    }
}

async fn with_timeout<T>(fut: impl Future<Output = io::Result<T>>) -> io::Result<T> {
    tokio::time::timeout(Duration::from_secs(2), fut)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "Zeitüberschreitung"))?
}

/// Prüft, ob auf `addr` ein TCP-Dienst lauscht.
pub async fn tcp_port_open(addr: SocketAddr, timeout: Duration) -> bool {
    matches!(
        tokio::time::timeout(timeout, TcpStream::connect(addr)).await,
        Ok(Ok(_))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friend_loopback_starts_at_two() {
        assert_eq!(friend_loopback(0), Ipv4Addr::new(127, 0, 0, 2));
        assert_eq!(friend_loopback(5), Ipv4Addr::new(127, 0, 0, 5));
    }

    #[test]
    fn localhost_is_always_usable() {
        assert!(loopback_usable(Ipv4Addr::LOCALHOST));
        assert_eq!(
            choose_loopback(Ipv4Addr::LOCALHOST),
            (Ipv4Addr::LOCALHOST, false)
        );
    }

    #[tokio::test]
    async fn tcp_port_open_detects_listener() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        assert!(tcp_port_open(addr, Duration::from_secs(1)).await);
        drop(listener);
        assert!(!tcp_port_open(addr, Duration::from_millis(300)).await);
    }
}
