//! Beide Seiten prüfen HTTP unabhängig voneinander. Der Gast kennt die genaue
//! lokale Adresse. Auch ein selbst gebauter Client darf auf dem Host weder
//! einen anderen virtuellen Host auswählen noch einen HTTP-Proxy ansprechen.

use super::valid_suffix;
use hyper::header::{HeaderName, HeaderValue};
use hyper::{HeaderMap, Method, Request, header};

fn valid_authority(host: &str) -> bool {
    let Some((name, port)) = host.rsplit_once(':') else {
        return false;
    };
    let Some((label, suffix)) = name.split_once('.') else {
        return false;
    };
    valid_suffix(suffix)
        && label
            .strip_prefix("spiel-")
            .is_some_and(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        && port.bytes().all(|c| c.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|p| p > 0)
}

/// Genau ein Wert, auch bei mehrfach übermittelten Feldern.
fn single(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

pub fn websocket(headers: &HeaderMap) -> bool {
    single(headers, header::UPGRADE).is_some_and(|value| value.eq_ignore_ascii_case("websocket"))
        && single(headers, header::CONNECTION).is_some_and(|values| {
            values
                .split(',')
                .any(|v| v.trim().eq_ignore_ascii_case("upgrade"))
        })
}

/// Liefert bei zulässigen Anfragen, ob ein WebSocket-Upgrade erwartet wird.
pub fn check<B>(request: &Request<B>, expected: Option<&str>) -> Option<bool> {
    let uri = request.uri();
    if uri.scheme().is_some()
        || uri.authority().is_some()
        || !uri.path().starts_with('/')
        || uri.path().starts_with("//")
        || !matches!(
            *request.method(),
            Method::GET
                | Method::HEAD
                | Method::POST
                | Method::PUT
                | Method::PATCH
                | Method::DELETE
                | Method::OPTIONS
        )
    {
        return None;
    }
    let headers = request.headers();
    let host = single(headers, header::HOST)?;
    if !valid_authority(host) || expected.is_some_and(|name| name != host) {
        return None;
    }
    let ws = headers.contains_key(header::UPGRADE);
    if ws
        && (!websocket(headers)
            || request.method() != Method::GET
            || single(headers, header::SEC_WEBSOCKET_KEY).is_none()
            || single(headers, header::SEC_WEBSOCKET_VERSION) != Some("13"))
    {
        return None;
    }
    if headers.contains_key(header::ORIGIN) || ws || !request.method().is_safe() {
        let origin = single(headers, header::ORIGIN)?;
        if origin.strip_prefix("https://") != Some(host) {
            return None;
        }
    }
    if headers.contains_key("sec-fetch-site")
        && !matches!(
            single(headers, HeaderName::from_static("sec-fetch-site")),
            Some("same-origin" | "none")
        )
    {
        return None;
    }
    Some(ws)
}

pub fn normalize(headers: &mut HeaderMap, ws: bool) {
    // Keine vom Peer behaupteten Stellvertreter, Zieladressen oder Hops.
    let mut strip: Vec<HeaderName> = headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|v| HeaderName::from_bytes(v.trim().as_bytes()).ok())
        .filter(|name| {
            !matches!(
                *name,
                header::HOST | header::ORIGIN | header::CONTENT_LENGTH
            )
        })
        .collect();
    strip.extend(
        headers
            .keys()
            .filter(|name| name.as_str().starts_with("x-forwarded-"))
            .cloned(),
    );
    for name in strip {
        headers.remove(name);
    }
    for name in [
        "proxy-authorization",
        "proxy-authenticate",
        "proxy-connection",
        "connection",
        "transfer-encoding",
        "te",
        "trailer",
        "upgrade",
        "keep-alive",
        "forwarded",
        "x-real-ip",
        "x-original-url",
        "x-rewrite-url",
    ] {
        headers.remove(name);
    }
    if ws {
        headers.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
        headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
    }
}

pub fn isolate_response(headers: &mut HeaderMap) {
    // Nur an diese eine Spieladresse gebundene Cookies weitergeben.
    let cookies: Vec<_> = headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter(|cookie| {
            cookie.to_str().is_ok_and(|s| {
                !s.split(';').skip(1).any(|attr| {
                    attr.split_once('=')
                        .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case("domain"))
                })
            })
        })
        .cloned()
        .collect();
    headers.remove(header::SET_COOKIE);
    for cookie in cookies {
        headers.append(header::SET_COOKIE, cookie);
    }
    for name in ["alt-svc", "clear-site-data", "strict-transport-security"] {
        headers.remove(name);
    }
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("SAMEORIGIN"),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    const HOST: &str = "spiel-0123456789abcdef0123456789abcdef.gt-0123456789abcdef0123456789abcdef.localhost:12345";

    #[test]
    fn restrict_host_origin_and_method() {
        let get = || Request::get("/").header("Host", HOST);
        let allowed = get().body(()).unwrap();
        assert_eq!(check(&allowed, Some(HOST)), Some(false));
        assert_eq!(check(&allowed, Some("other")), None);
        for bad in [
            get().header("Host", HOST).body(()).unwrap(),
            get()
                .header("Origin", "https://example.com")
                .body(())
                .unwrap(),
            get()
                .header("Sec-Fetch-Site", "cross-site")
                .body(())
                .unwrap(),
            get().header("Upgrade", "h2c").body(()).unwrap(),
            Request::get("http://example.com/path")
                .header("Host", HOST)
                .body(())
                .unwrap(),
            Request::post("/").header("Host", HOST).body(()).unwrap(),
            Request::get("/")
                .header("Host", "localhost")
                .body(())
                .unwrap(),
        ] {
            assert_eq!(check(&bad, None), None);
        }
    }
}
