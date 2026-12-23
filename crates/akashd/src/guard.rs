//! Decides who may talk to the service, and what a browser may do with the answers.
//!
//! There is no password: being on this machine is the proof. That makes every website
//! open in the same browser a possible caller, so each request passes three checks.
//!
//! 1. We were reached by a loopback name. A hostile site can point its own name at
//!    127.0.0.1, but it cannot change the name the browser reports.
//! 2. The page that is calling is our own page.
//! 3. The browser agrees. This also covers requests that carry no origin, such as an
//!    image on someone else's page.
//!
//! Nothing here allows another origin, so cross-origin preflights fail on their own.

use axum::{
    extract::Request,
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header, uri::Authority},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::reply::{Fault, explained};

const FORWARDED_HOST: HeaderName = HeaderName::from_static("x-forwarded-host");
const FETCH_SITE: HeaderName = HeaderName::from_static("sec-fetch-site");
const FETCH_MODE: HeaderName = HeaderName::from_static("sec-fetch-mode");
const FETCH_DEST: HeaderName = HeaderName::from_static("sec-fetch-dest");

/// For answers that are not part of the surface: data, never a page.
const DATA_POLICY: &str = "default-src 'none'; sandbox; frame-ancestors 'none'";

const ALWAYS: [(HeaderName, &str); 5] = [
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (header::X_FRAME_OPTIONS, "DENY"),
    (header::REFERRER_POLICY, "no-referrer"),
    (
        HeaderName::from_static("cross-origin-resource-policy"),
        "same-origin",
    ),
    (
        HeaderName::from_static("cross-origin-opener-policy"),
        "same-origin",
    ),
];

pub async fn guard(request: Request, next: Next) -> Response {
    let (method, path) = (request.method().clone(), request.uri().path().to_owned());
    let mut response = if is_ours(&method, &path, request.headers()) {
        explained(next.run(request).await)
    } else {
        Fault::new(
            StatusCode::FORBIDDEN,
            "AkashOS only answers its own window on this computer.",
        )
        .into_response()
    };
    tracing::debug!(%method, path, status = response.status().as_u16());

    let headers = response.headers_mut();
    for (name, value) in ALWAYS {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(DATA_POLICY));
    // Personal data stays out of the browser's cache unless a handler decided otherwise.
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    response
}

fn is_ours(method: &Method, path: &str, headers: &HeaderMap) -> bool {
    let Some(host) = single(headers, &header::HOST).filter(|host| is_loopback(host)) else {
        return false;
    };
    // `trunk serve` stands between the browser and us, and passes on the name the browser
    // used. A website cannot add this header without a preflight, which we never grant.
    let address = match headers.contains_key(FORWARDED_HOST) {
        true => match single(headers, &FORWARDED_HOST).filter(|host| is_loopback(host)) {
            Some(forwarded) => forwarded,
            None => return false,
        },
        false => host,
    };
    if headers.contains_key(header::ORIGIN)
        && single(headers, &header::ORIGIN).and_then(|origin| origin.strip_prefix("http://"))
            != Some(address)
    {
        return false;
    }
    match headers.get(FETCH_SITE).map(HeaderValue::as_bytes) {
        None | Some(b"same-origin" | b"none") => true,
        // Following a link to AkashOS from another page is fine. Loading its data is not.
        Some(_) => {
            method == Method::GET
                && !path.starts_with("/api/")
                && !path.starts_with("/media/")
                && headers.get(FETCH_MODE).is_some_and(|v| v == "navigate")
                && headers.get(FETCH_DEST).is_some_and(|v| v == "document")
        }
    }
}

/// A repeated header is ambiguous, so it counts as absent.
fn single<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

/// Any port will do: a container's published port differs from the one we listen on.
fn is_loopback(address: &str) -> bool {
    address.parse::<Authority>().is_ok_and(|address| {
        !address.as_str().contains('@')
            && ["127.0.0.1", "localhost", "[::1]"]
                .iter()
                .any(|name| address.host().eq_ignore_ascii_case(name))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(method: Method, path: &str, headers: &[(&'static str, &'static str)]) -> bool {
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            map.append(*name, HeaderValue::from_static(value));
        }
        is_ours(&method, path, &map)
    }

    #[test]
    fn our_own_window_is_let_in() {
        let own = [
            ("host", "127.0.0.1:7803"),
            ("origin", "http://127.0.0.1:7803"),
            ("sec-fetch-site", "same-origin"),
        ];
        assert!(asked(Method::POST, "/api/ask", &own));
        assert!(asked(Method::GET, "/", &[("host", "LocalHost:7777")]));
        assert!(asked(Method::GET, "/api/boot", &[("host", "[::1]:7777")]));
        let typed = [("host", "localhost:7777"), ("sec-fetch-site", "none")];
        assert!(asked(Method::GET, "/", &typed));
    }

    #[test]
    fn a_name_that_was_pointed_at_this_machine_is_turned_away() {
        for host in [
            "evil.example:7777",
            "127.0.0.1.evil.example",
            "localhost.evil.example:7777",
            "127.0.0.1@evil.example",
            "192.168.1.20:7777",
            "",
        ] {
            assert!(
                !asked(Method::GET, "/api/boot", &[("host", host)]),
                "{host}"
            );
        }
        assert!(!asked(Method::GET, "/api/boot", &[]));
        let twice = [("host", "localhost"), ("host", "evil.example")];
        assert!(!asked(Method::GET, "/api/boot", &twice));
    }

    #[test]
    fn another_page_in_the_same_browser_is_turned_away() {
        for origin in [
            "https://evil.example",
            "http://127.0.0.1:3000",
            "http://localhost:7777",
            "https://127.0.0.1:7777",
            "null",
        ] {
            let headers = [("host", "127.0.0.1:7777"), ("origin", origin)];
            assert!(!asked(Method::PUT, "/api/settings", &headers), "{origin}");
        }
        for site in ["cross-site", "same-site"] {
            let embedded = [
                ("host", "127.0.0.1:7777"),
                ("sec-fetch-site", site),
                ("sec-fetch-mode", "no-cors"),
                ("sec-fetch-dest", "image"),
            ];
            assert!(!asked(Method::GET, "/media/moth.webp", &embedded));
            assert!(!asked(Method::GET, "/api/boot", &embedded));
        }
    }

    #[test]
    fn a_link_may_open_the_surface_but_not_its_data_and_not_in_a_frame() {
        let link = |dest| {
            [
                ("host", "127.0.0.1:7777"),
                ("sec-fetch-site", "cross-site"),
                ("sec-fetch-mode", "navigate"),
                ("sec-fetch-dest", dest),
            ]
        };
        assert!(asked(Method::GET, "/", &link("document")));
        assert!(!asked(Method::GET, "/api/boot", &link("document")));
        assert!(!asked(Method::POST, "/", &link("document")));
        assert!(!asked(Method::GET, "/", &link("iframe")));
    }

    #[test]
    fn the_development_proxy_works_and_cannot_be_impersonated() {
        let proxied = |forwarded| {
            [
                ("host", "127.0.0.1"),
                ("x-forwarded-host", forwarded),
                ("origin", "http://127.0.0.1:7780"),
                ("sec-fetch-site", "same-origin"),
            ]
        };
        assert!(asked(Method::POST, "/api/ask", &proxied("127.0.0.1:7780")));
        assert!(!asked(Method::POST, "/api/ask", &proxied("evil.example")));
        let rebound = [
            ("host", "evil.example:7777"),
            ("x-forwarded-host", "127.0.0.1:7777"),
            ("origin", "http://127.0.0.1:7777"),
        ];
        assert!(!asked(Method::POST, "/api/ask", &rebound));
    }
}
