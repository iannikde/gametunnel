//! Nur die per App hinzugefügten Relays müssen öffentlich erreichbar sein.
//! Auch nach einem DNS-Wechsel darf iroh sie nicht im lokalen Netz ansprechen.
use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex};

use iroh::RelayUrl;
use iroh::dns::{BoxIter, DNS_TIMEOUT, DnsError, DnsResolver, Resolver, TxtRecordData};
use n0_future::boxed::BoxFuture;

use super::RelayError::{self, InvalidAddress};

pub(super) fn parse(text: &str) -> Result<RelayUrl, RelayError> {
    let text = text.trim();
    let authority = match text.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => rest,
        Some(_) => return Err(InvalidAddress),
        None => text,
    };
    // Vor der URL-Normalisierung prüfen, damit auch leere Zugangsdaten,
    // Backslashes, kodierte Zeichen und Pfade wie /../ abgelehnt werden.
    let authority = authority.strip_suffix('/').unwrap_or(authority);
    if authority.len() > 260
        || authority.ends_with(':')
        || !authority
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b))
    {
        return Err(InvalidAddress);
    }
    let url: RelayUrl = format!("https://{authority}/")
        .parse()
        .map_err(|_| InvalidAddress)?;
    let host = url.host_str().ok_or(InvalidAddress)?;
    if url.port() == Some(0) {
        return Err(InvalidAddress);
    }
    if let Some(domain) = url.domain() {
        let domain = domain.strip_suffix('.').unwrap_or(domain);
        let (_, suffix) = domain.rsplit_once('.').ok_or(InvalidAddress)?;
        if domain.len() > 253
            || suffix.len() < 2
            || matches!(
                suffix,
                "local"
                    | "localhost"
                    | "localdomain"
                    | "lan"
                    | "home"
                    | "internal"
                    | "corp"
                    | "test"
                    | "example"
                    | "invalid"
                    | "onion"
                    | "alt"
                    | "arpa"
            )
            || domain.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
            })
        {
            return Err(InvalidAddress);
        }
    } else {
        let ip = host
            .trim_matches(['[', ']'])
            .parse()
            .map_err(|_| InvalidAddress)?;
        if !public(ip) {
            return Err(InvalidAddress);
        }
    }
    Ok(url)
}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            !v4.is_private()
                && !v4.is_link_local()
                && !v4.is_documentation()
                && !matches!(a, 0 | 127 | 224..=255)
                && !matches!(
                    (a, b, c),
                    (100, 64..=127, _) | (192, 0, 0) | (192, 88, 99) | (198, 18..=19, _)
                )
        }
        IpAddr::V6(v6) => {
            // Nur Global Unicast, ohne Protokoll-, Dokumentations- und 6to4-Netze.
            let [a, b, ..] = v6.segments();
            (0x2000..=0x3fff).contains(&a)
                && !matches!(
                    (a, b),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0xfff)
                )
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct RelayDns {
    names: Arc<Mutex<BTreeSet<String>>>,
    inner: DnsResolver,
}

impl RelayDns {
    pub(crate) fn resolver(&self) -> DnsResolver {
        DnsResolver::custom(self.clone())
    }

    pub(super) async fn check(&self, url: &RelayUrl) -> Result<(), RelayError> {
        let Some(host) = url.domain() else {
            return Ok(());
        };
        let addresses = self
            .inner
            .lookup_ipv4_ipv6(host, DNS_TIMEOUT)
            .await
            .map_err(|_| RelayError::Unreachable)?;
        let mut found = false;
        for ip in addresses {
            if !public(ip) {
                return Err(InvalidAddress);
            }
            found = true;
        }
        if !found {
            return Err(RelayError::Unreachable);
        }
        self.names
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(host.trim_end_matches('.').to_owned());
        Ok(())
    }

    fn guarded(&self, host: &str) -> bool {
        self.names
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&host.trim_end_matches('.').to_ascii_lowercase())
    }
}

impl Resolver for RelayDns {
    fn lookup_ipv4(&self, host: String) -> BoxFuture<Result<BoxIter<Ipv4Addr>, DnsError>> {
        let dns = self.clone();
        Box::pin(async move {
            let ips = dns.inner.lookup_ipv4(host.clone(), DNS_TIMEOUT).await?;
            let guarded = dns.guarded(&host);
            Ok(Box::new(ips.filter_map(move |ip| match ip {
                IpAddr::V4(a) if !guarded || public(ip) => Some(a),
                _ => None,
            })) as BoxIter<_>)
        })
    }

    fn lookup_ipv6(&self, host: String) -> BoxFuture<Result<BoxIter<Ipv6Addr>, DnsError>> {
        let dns = self.clone();
        Box::pin(async move {
            let ips = dns.inner.lookup_ipv6(host.clone(), DNS_TIMEOUT).await?;
            let guarded = dns.guarded(&host);
            Ok(Box::new(ips.filter_map(move |ip| match ip {
                IpAddr::V6(a) if !guarded || public(ip) => Some(a),
                _ => None,
            })) as BoxIter<_>)
        })
    }

    fn lookup_txt(&self, host: String) -> BoxFuture<Result<BoxIter<TxtRecordData>, DnsError>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            let records: Vec<_> = inner.lookup_txt(host, DNS_TIMEOUT).await?.collect();
            Ok(Box::new(records.into_iter()) as BoxIter<_>)
        })
    }

    fn clear_cache(&self) {
        self.inner.clear_cache();
    }

    fn reset(&self) -> Box<dyn Resolver> {
        self.inner.reset();
        Box::new(self.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct LocalDns(Ipv4Addr);

    impl Resolver for LocalDns {
        fn lookup_ipv4(&self, _: String) -> BoxFuture<Result<BoxIter<Ipv4Addr>, DnsError>> {
            let ip = self.0;
            Box::pin(async move { Ok(Box::new(std::iter::once(ip)) as BoxIter<_>) })
        }

        fn lookup_ipv6(&self, host: String) -> BoxFuture<Result<BoxIter<Ipv6Addr>, DnsError>> {
            let ip = host.starts_with("mixed.").then_some(Ipv6Addr::LOCALHOST);
            Box::pin(async move { Ok(Box::new(ip.into_iter()) as BoxIter<_>) })
        }

        fn lookup_txt(&self, _: String) -> BoxFuture<Result<BoxIter<TxtRecordData>, DnsError>> {
            unreachable!()
        }

        fn clear_cache(&self) {}

        fn reset(&self) -> Box<dyn Resolver> {
            Box::new(Self(Ipv4Addr::LOCALHOST))
        }
    }

    #[tokio::test]
    async fn filters_private_dns_answers_at_setup_and_after_network_changes() {
        let dns = RelayDns {
            inner: DnsResolver::custom(LocalDns(Ipv4Addr::new(1, 1, 1, 1))),
            names: Default::default(),
        };
        assert!(matches!(
            dns.check(&parse("mixed.example.org").unwrap()).await,
            Err(InvalidAddress)
        ));
        dns.check(&parse("relay.example.org").unwrap())
            .await
            .unwrap();
        let resolver = dns.resolver();
        resolver.reset();
        let lookup = |host| resolver.lookup_ipv4(host, DNS_TIMEOUT);
        assert_eq!(lookup("Relay.Example.org.").await.unwrap().next(), None);
        assert_eq!(
            lookup("manual.local").await.unwrap().next(),
            Some(IpAddr::V4(Ipv4Addr::LOCALHOST))
        );
    }

    #[test]
    fn normalizes_public_addresses() {
        for (text, expected) in [
            ("  Relay.Example.org  ", "https://relay.example.org/"),
            (
                "HTTPS://relay.example.org:443/",
                "https://relay.example.org/",
            ),
            ("relay.example.org:8443", "https://relay.example.org:8443/"),
            ("1.1.1.1", "https://1.1.1.1/"),
            ("[2606:4700:4700::1111]", "https://[2606:4700:4700::1111]/"),
        ] {
            assert_eq!(parse(text).unwrap().as_str(), expected);
        }
    }

    #[test]
    fn rejects_credentials_paths_local_and_special_addresses() {
        for text in [
            "",
            "http://relay.example.org",
            "https://@relay.org",
            "a:b@relay.org",
            "relay.org/index",
            "relay.org/../",
            "relay.org?token",
            "relay.org#secret",
            "relay.org//",
            "relay.org%2f",
            "relay.org:",
            "relay.org:0",
            "relay.org:65536",
            "local",
            "relay.local.",
            "relay.home.arpa",
            "relay.internal",
            "a..org",
            "0",
            "127.1",
            "2130706433",
            "0x7f000001",
            "10.1.2.3",
            "100.64.1.2",
            "169.254.1.1",
            "172.16.0.1",
            "192.168.0.1",
            "192.0.2.1",
            "198.18.1.1",
            "224.1.2.3",
            "255.255.255.255",
            "[::1]",
            "[::ffff:127.0.0.1]",
            "[fd00::1]",
            "[fe80::1]",
            "[2001:db8::1]",
            "[2002:7f00:1::]",
            "[ff02::1]",
        ] {
            assert!(parse(text).is_err(), "{text:?}");
        }
    }
}
