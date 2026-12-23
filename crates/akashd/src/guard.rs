//! Decides who may talk to the service, and what a browser may do with the answers.
//!
//! The window proves it was opened by the launcher. Separately, the browser must pass
//! three checks, even on routes that do not need the window proof.
//!
//! 1. We were reached by a loopback name. A hostile site can point its own name at
//!    127.0.0.1, but it cannot change the name the browser reports.
//! 2. The page that is calling is our own page.
//! 3. The browser agrees. This also covers requests that carry no origin, such as an
//!    image on someone else's page.
//!
//! Nothing here allows another origin, so cross-origin preflights fail on their own.

use std::{num::NonZeroU16, sync::Arc};

use akash_proto::WINDOW_HEADER;
use axum::{
    extract::{MatchedPath, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header, uri::Authority},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::{
    Window,
    reply::{Fault, explained},
};

pub const CALLBACK: &str = "/auth/callback";
pub const HEALTH: &str = "/api/health";
pub const ENTER: &str = "/api/enter";
pub const STREAM: &str = "/api/stream";
/// What acts on the person's projects or memories.
const DIRECT: [&str; 3] = ["/api/live/", "/api/run/", "/api/memory/"];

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

pub fn reopen() -> Fault {
    Fault::new(
        StatusCode::UNAUTHORIZED,
        "Run AkashOS again to open its window.",
    )
}

pub(crate) fn forbidden() -> Response {
    Fault::new(
        StatusCode::FORBIDDEN,
        "AkashOS only answers its own window on this computer.",
    )
    .into_response()
}

pub async fn guard(
    State(window): State<Arc<Window>>,
    mut request: Request,
    next: Next,
) -> Response {
    let method = request.method().clone();
    let path = request.uri().path();
    let memory = path.starts_with("/api/memory/") || path == "/api/ask";
    let route = request.extensions().get::<MatchedPath>().cloned();
    let protected = (path == "/api" || path.starts_with("/api/") || path.starts_with("/media/"))
        && !(path == HEALTH && matches!(method, Method::GET | Method::HEAD))
        && !(path == ENTER && method == Method::POST);
    let mut response = if !is_ours(&method, path, request.headers()) {
        forbidden()
    } else if protected
        && !single(request.headers(), &HeaderName::from_static(WINDOW_HEADER))
            .is_some_and(|proof| window.admits(proof))
    {
        reopen().into_response()
    } else if (DIRECT.iter().any(|routes| path.starts_with(routes)) || path == STREAM)
        && !direct_post(&method, request.headers())
    {
        forbidden()
    } else {
        request.headers_mut().remove(WINDOW_HEADER);
        explained(next.run(request).await)
    };
    if !memory {
        tracing::debug!(%method, path = route.as_ref().map(MatchedPath::as_str), status = response.status().as_u16());
    }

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

// Live actions must come directly from the authenticated page, never a
// navigation, development proxy, or client which omitted its origin.
pub(crate) fn direct_post(method: &Method, headers: &HeaderMap) -> bool {
    method == Method::POST
        && headers.contains_key(header::ORIGIN)
        && !headers.contains_key(FORWARDED_HOST)
        && (!headers.contains_key(FETCH_SITE)
            || single(headers, &FETCH_SITE) == Some("same-origin"))
        && (!headers.contains_key(FETCH_DEST) || single(headers, &FETCH_DEST) == Some("empty"))
}

fn is_ours(method: &Method, path: &str, headers: &HeaderMap) -> bool {
    let Some(address) = browser_address(headers) else {
        return false;
    };
    if headers.contains_key(header::ORIGIN)
        && single(headers, &header::ORIGIN).and_then(|origin| origin.strip_prefix("http://"))
            != Some(address.as_str())
    {
        return false;
    }
    let navigation = single(headers, &FETCH_MODE) == Some("navigate")
        && single(headers, &FETCH_DEST) == Some("document");
    if path == CALLBACK {
        // Only a top-level return to the exact loopback host in the redirect URI.
        // Browsers without Fetch Metadata still have to present the one-time state.
        let metadata = [FETCH_SITE, FETCH_MODE, FETCH_DEST]
            .iter()
            .any(|name| headers.contains_key(name));
        return method == Method::GET && address.host() == "127.0.0.1" && (!metadata || navigation);
    }
    match headers.get(FETCH_SITE).map(HeaderValue::as_bytes) {
        None | Some(b"same-origin" | b"none") => true,
        // Following a link to AkashOS from another page is fine. Loading its data is not.
        Some(_) => {
            method == Method::GET
                && !path.starts_with("/api/")
                && !path.starts_with("/media/")
                && navigation
        }
    }
}

fn browser_address(headers: &HeaderMap) -> Option<Authority> {
    let host = loopback(single(headers, &header::HOST)?)?;
    // `trunk serve` passes on the name used by the browser. A website cannot
    // add this header without a preflight, which we never grant.
    if headers.contains_key(FORWARDED_HOST) {
        loopback(single(headers, &FORWARDED_HOST)?)
    } else {
        Some(host)
    }
}

/// A container's published port can differ from the port we listen on.
pub fn browser_port(headers: &HeaderMap) -> Option<NonZeroU16> {
    let address = browser_address(headers)?;
    if address.as_str() == address.host() {
        NonZeroU16::new(80)
    } else {
        NonZeroU16::new(address.port_u16()?)
    }
}

/// A repeated header is ambiguous, so it counts as absent.
fn single<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

fn loopback(address: &str) -> Option<Authority> {
    let address = address.parse::<Authority>().ok()?;
    (!address.as_str().contains('@')
        && ["127.0.0.1", "localhost", "[::1]"]
            .iter()
            .any(|name| address.host().eq_ignore_ascii_case(name)))
    .then_some(address)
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
    fn a_browser_return_cannot_be_framed_fetched_or_posted() {
        let link = [
            ("host", "127.0.0.1:7802"),
            ("sec-fetch-site", "cross-site"),
            ("sec-fetch-mode", "navigate"),
            ("sec-fetch-dest", "document"),
        ];
        assert!(asked(Method::GET, CALLBACK, &link));
        for method in [Method::HEAD, Method::POST, Method::OPTIONS] {
            assert!(!asked(method, CALLBACK, &link));
        }
        for (index, value) in [
            (0, "unrelated.example:7802"),
            (0, "localhost:7802"),
            (2, "cors"),
            (3, "iframe"),
        ] {
            let mut headers = link;
            headers[index].1 = value;
            assert!(!asked(Method::GET, CALLBACK, &headers));
        }
        let mut headers = link.to_vec();
        headers.push(("origin", "https://unrelated.example"));
        assert!(!asked(Method::GET, CALLBACK, &headers));
        let frame = [link[0], ("sec-fetch-dest", "iframe")];
        assert!(!asked(Method::GET, CALLBACK, &frame));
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

    #[test]
    fn the_development_proxy_names_exactly_one_address() {
        let ours = ("x-forwarded-host", "127.0.0.1:7780");
        let other = ("x-forwarded-host", "evil.example:7780");
        let host = ("host", "127.0.0.1");
        assert!(asked(Method::GET, "/api/boot", &[host, ours]));
        assert!(!asked(Method::GET, "/api/boot", &[host, ours, other]));
        assert!(!asked(Method::GET, "/api/boot", &[host, other, ours]));
        let joined = ("x-forwarded-host", "127.0.0.1:7780, evil.example:7780");
        assert!(!asked(Method::GET, "/api/boot", &[host, joined]));
    }
}
