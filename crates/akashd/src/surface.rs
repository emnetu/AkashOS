//! Serves the surface's own files, and tells the browser what the surface may do.

use std::{
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use akash_proto::EMBED_ORIGINS;
use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    response::{Html, IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use sha2::{Digest, Sha256};

use crate::reply::{Fault, file};

const ENTRY: &str = "index.html";
const DEV_SERVERS: &str = "http://localhost:* http://127.0.0.1:*";

const POLICY: &str = "default-src 'none'; \
    style-src 'self' 'unsafe-inline'; \
    img-src 'self' data: blob:; \
    font-src 'self'; \
    media-src 'self'; \
    worker-src 'self' blob:; \
    base-uri 'none'; \
    form-action 'none'; \
    frame-ancestors 'none'; \
    script-src 'self' 'wasm-unsafe-eval'";

const NOT_BUILT: &str = "<!doctype html><meta charset=utf-8><title>AkashOS</title>\
    <p>AkashOS is running, but its surface has not been built yet. In \
    <code>crates/akash-surface</code>, run <code>trunk build --release</code>, then reload.";

pub enum Surface {
    /// Built into the program. This is how AkashOS ships.
    Bundled(&'static [(&'static str, &'static [u8])]),
    /// For development: read again for every request, so a rebuild shows on reload.
    Folder(PathBuf),
}

impl Surface {
    fn read(&self, name: &str) -> Option<Bytes> {
        match self {
            Self::Bundled(files) => files
                .iter()
                .find(|(known, _)| *known == name)
                .map(|(_, bytes)| Bytes::from_static(bytes)),
            Self::Folder(folder) => {
                let name = Path::new(name);
                let stays_inside = name
                    .components()
                    .all(|part| matches!(part, Component::Normal(_)));
                stays_inside
                    .then(|| std::fs::read(folder.join(name)).ok())
                    .flatten()
                    .map(Bytes::from)
            }
        }
    }
}

pub fn router(surface: Surface) -> Router {
    Router::new().fallback(serve).with_state(Arc::new(surface))
}

async fn serve(
    State(surface): State<Arc<Surface>>,
    method: Method,
    uri: Uri,
    asked: HeaderMap,
) -> Response {
    let name = uri.path().trim_start_matches('/');
    if name.starts_with("api/") || name.starts_with("media/") {
        return Fault::missing().into_response();
    }
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    // A name without an extension is a place inside the surface rather than a file.
    let name = if name.contains('.') { name } else { ENTRY };
    let Some(body) = surface.read(name) else {
        return match name {
            ENTRY => (StatusCode::SERVICE_UNAVAILABLE, Html(NOT_BUILT)).into_response(),
            _ => Fault::missing().into_response(),
        };
    };
    let cache = match is_hashed(name) {
        true => "public, max-age=31536000, immutable",
        false => "no-cache",
    };
    let policy = policy(name, &body);
    let mut response = file(&asked, mime(name), cache, body);
    response
        .headers_mut()
        .insert(header::CONTENT_SECURITY_POLICY, policy);
    response
}

/// Only scripts from this service run, plus the few lines Trunk writes into the page to
/// start the surface, recognised by their hash.
fn policy(name: &str, body: &[u8]) -> HeaderValue {
    let mut policy = POLICY.to_owned();
    if name.ends_with(".html") {
        for script in inline_scripts(&String::from_utf8_lossy(body)) {
            // Browsers hash the text after parsing, which turns every line ending into \n.
            let hash = Sha256::digest(script.replace("\r\n", "\n"));
            policy.push_str(" 'sha256-");
            BASE64.encode_string(hash, &mut policy);
            policy.push('\'');
        }
    }
    policy.push_str("; connect-src 'self'");
    if name == ENTRY {
        // The browser checks the chosen local server. Its page runs its own
        // WebSocket client; the surface doesn't need a WebSocket permission.
        policy.push(' ');
        policy.push_str(DEV_SERVERS);
        policy.push_str("; frame-src ");
        policy.push_str(&EMBED_ORIGINS.join(" "));
        policy.push(' ');
        policy.push_str(DEV_SERVERS);
    }
    HeaderValue::try_from(policy).unwrap_or(HeaderValue::from_static(POLICY))
}

fn inline_scripts(html: &str) -> impl Iterator<Item = &str> {
    html.split("<script").skip(1).filter_map(|rest| {
        let (attributes, rest) = rest.split_once('>')?;
        let (script, _) = rest.split_once("</script>")?;
        (!attributes.contains("src=")).then_some(script)
    })
}

/// Trunk names what it generates after its content, so such a file never changes.
fn is_hashed(name: &str) -> bool {
    name.split(['-', '_', '.', '/'])
        .any(|part| (12..=16).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn mime(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_scripts_in_the_page_itself_are_allowed_inline() {
        let page = "<script src=\"/a.js\"></script>\r\n<script type=\"module\">\r\n\
            import init from '/akash-surface-1f2e3d4c5b6a7988.js';\r\ninit();\r\n</script>";
        let policy = policy("index.html", page.as_bytes());
        let scripts = policy
            .to_str()
            .unwrap()
            .split("; ")
            .find_map(|part| part.strip_prefix("script-src"))
            .unwrap();
        assert_eq!(
            scripts,
            " 'self' 'wasm-unsafe-eval' 'sha256-wN9nxLyi8VoA6DVSQRqD2x0hSXhWXBQh6BXDnC8XneI='"
        );
    }

    #[test]
    fn a_folder_never_gives_out_what_is_next_to_it() {
        let root = std::env::temp_dir().join(format!("akash-surface-{}", std::process::id()));
        std::fs::create_dir_all(root.join("dist/snippets")).unwrap();
        std::fs::write(root.join("secret.txt"), "private").unwrap();
        std::fs::write(root.join("dist/snippets/a.js"), "a").unwrap();
        let surface = Surface::Folder(root.join("dist"));
        assert_eq!(surface.read("snippets/a.js").as_deref(), Some(&b"a"[..]));
        let absolute = root.join("secret.txt");
        for name in [
            "../secret.txt",
            "snippets/../../secret.txt",
            "/../secret.txt",
            absolute.to_str().unwrap(),
        ] {
            assert_eq!(surface.read(name), None, "{name}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_names_that_carry_a_content_hash_are_kept_forever() {
        assert!(is_hashed("akash-surface-1f2e3d4c5b6a7988_bg.wasm"));
        // Trunk drops leading zeros.
        assert!(is_hashed("tokens-f2e3d4c5b6a7988.css"));
        for name in ["index.html", "favicon.svg", "fonts/inter-variable.woff2"] {
            assert!(!is_hashed(name), "{name}");
        }
    }
}
