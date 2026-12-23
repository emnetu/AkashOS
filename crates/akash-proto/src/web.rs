//! A pasted address stays in the surface. A pin names a provider and resource
//! or a loopback host and port. Parsing or restoring it never grants permission
//! to contact the site.

use std::num::NonZeroU16;

use serde::{Deserialize, Serialize};
use url::{Position, Url};

use crate::Live;

const YOUTUBE: &str = "https://www.youtube-nocookie.com";
const VIMEO: &str = "https://player.vimeo.com";
const SPOTIFY: &str = "https://open.spotify.com";

/// Official player origins for `frame-src`. The service does not fetch these URLs.
pub const EMBED_ORIGINS: &[&str] = &[YOUTUBE, VIMEO, SPOTIFY];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DevHost {
    #[serde(rename = "localhost")]
    Localhost,
    #[serde(rename = "127.0.0.1")]
    Ipv4,
}

/// Always the root of an HTTP server on the browser's machine, not the container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DevServer {
    pub host: DevHost,
    pub port: NonZeroU16,
}

impl DevServer {
    fn parse_http(rest: &str) -> Option<Self> {
        // Check the literal host before URL normalization turns e.g. 127.1 into 127.0.0.1.
        let (host, port) = rest.strip_suffix('/').unwrap_or(rest).split_once(':')?;
        let host = match host {
            "127.0.0.1" => DevHost::Ipv4,
            name if name.eq_ignore_ascii_case("localhost") => DevHost::Localhost,
            _ => return None,
        };
        if !port.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(Self {
            host,
            port: port.parse().ok()?,
        })
    }

    pub fn url(self) -> String {
        let host = match self.host {
            DevHost::Localhost => "localhost",
            DevHost::Ipv4 => "127.0.0.1",
        };
        format!("http://{host}:{}/", self.port)
    }

    /// Check the browser's published port, even when the two names differ.
    pub fn can_preview_on(self, surface_origin: &str) -> bool {
        Url::parse(surface_origin).is_ok_and(|surface| {
            matches!(surface.scheme(), "http" | "https")
                && matches!(
                    surface.host_str(),
                    Some("localhost" | "127.0.0.1" | "[::1]")
                )
                && surface
                    .port_or_known_default()
                    .is_some_and(|port| port != self.port.get())
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebPlayer {
    YouTube,
    Vimeo,
    Spotify,
}

impl WebPlayer {
    pub fn origin(self) -> &'static str {
        match self {
            Self::YouTube => YOUTUBE,
            Self::Vimeo => VIMEO,
            Self::Spotify => SPOTIFY,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "provider",
    content = "id",
    rename_all = "lowercase",
    deny_unknown_fields
)]
pub enum Video {
    YouTube(YouTubeId),
    Vimeo(VimeoId),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "provider",
    content = "id",
    rename_all = "lowercase",
    deny_unknown_fields
)]
pub enum WebPage {
    Spotify(SpotifyId),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct YouTubeId(String);

impl TryFrom<String> for YouTubeId {
    type Error = &'static str;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        (id.len() == 11
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
        .then_some(Self(id))
        .ok_or("Invalid YouTube video id")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct VimeoId(String);

impl TryFrom<String> for VimeoId {
    type Error = &'static str;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        (!id.starts_with('0')
            && id.bytes().all(|b| b.is_ascii_digit())
            && id.parse::<u64>().is_ok())
        .then_some(Self(id))
        .ok_or("Invalid Vimeo video id")
    }
}

/// The resource type is part of the identity, e.g. `track:<base62 id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct SpotifyId(String);

impl TryFrom<String> for SpotifyId {
    type Error = &'static str;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        let valid = id.split_once(':').is_some_and(|(kind, key)| {
            matches!(
                kind,
                "track" | "album" | "playlist" | "artist" | "show" | "episode"
            ) && key.len() == 22
                && key.bytes().all(|b| b.is_ascii_alphanumeric())
        });
        valid
            .then_some(Self(id))
            .ok_or("Invalid Spotify resource id")
    }
}

/// Not a wire type. A browser-only address can contain a private query or fragment.
#[derive(Clone)]
pub struct WebAddress {
    url: Url,
    server: Option<DevServer>,
}

impl WebAddress {
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        const INVALID: &str = "Enter a full http or https address without sign-in details.";
        let text = text.trim();
        let (scheme, rest) = text.split_once("://").ok_or(INVALID)?;
        let authority = rest.split(['/', '?', '#']).next().ok_or(INVALID)?;
        if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
            || authority.is_empty()
            || authority.contains('@')
            || text.chars().any(|c| c == '\\' || c.is_control())
        {
            return Err(INVALID);
        }
        let url = Url::parse(text).map_err(|_| INVALID)?;
        if !url.has_host() || !url.username().is_empty() || url.password().is_some() {
            return Err(INVALID);
        }
        let server = if url.scheme() == "http" {
            DevServer::parse_http(rest)
        } else {
            None
        };
        Ok(Self { url, server })
    }

    pub fn site(&self) -> &str {
        &self.url[Position::BeforeHost..Position::AfterPort]
    }

    pub fn href(&self) -> &str {
        self.url.as_str()
    }

    /// `None` means offer a link, not a speculative request to see if framing works.
    pub fn live(&self) -> Option<Live> {
        if let Some(server) = self.server {
            return Some(Live::DevServer(server));
        }
        let url = &self.url;
        if url.scheme() != "https" || url.port().is_some() {
            return None;
        }
        let path = url.path().strip_suffix('/').unwrap_or(url.path());
        let parts: Vec<_> = path.split('/').skip(1).collect();
        let youtube = |id: &str| Some(Live::Video(Video::YouTube(id.to_owned().try_into().ok()?)));
        match (url.host_str()?, parts.as_slice()) {
            ("youtube.com" | "www.youtube.com" | "m.youtube.com", ["watch"]) => {
                let mut ids = url.query_pairs().filter(|(key, _)| key == "v");
                let (_, id) = ids.next()?;
                if ids.next().is_some() {
                    return None;
                }
                youtube(&id)
            }
            (
                "youtube.com" | "www.youtube.com" | "m.youtube.com",
                ["shorts" | "live" | "embed", id],
            )
            | ("www.youtube-nocookie.com", ["embed", id])
            | ("youtu.be", [id]) => youtube(id),
            ("vimeo.com" | "www.vimeo.com", [id]) | ("player.vimeo.com", ["video", id]) => {
                Some(Live::Video(Video::Vimeo((*id).to_owned().try_into().ok()?)))
            }
            ("open.spotify.com", [kind, id] | ["embed", kind, id]) => {
                let id = format!("{kind}:{id}").try_into().ok()?;
                Some(Live::WebPage(WebPage::Spotify(id)))
            }
            _ => None,
        }
    }
}

/// Derived locally from a reference, never deserialized or supplied by a model.
#[derive(Clone)]
pub struct WebFrame {
    pub player: WebPlayer,
    pub title: &'static str,
    pub src: String,
    pub sandbox: &'static str,
    pub referrer_policy: &'static str,
}

impl Live {
    /// Only mount after a person opens this placement. A restored reference is inert.
    pub fn web_frame(&self) -> Option<WebFrame> {
        // An opaque origin breaks video loading and makes Spotify's Pause
        // restart playback. Player URLs always use the remote origins above.
        const PLAYER_SANDBOX: &str = "allow-scripts allow-same-origin";
        Some(match self {
            Self::Video(Video::YouTube(id)) => WebFrame {
                player: WebPlayer::YouTube,
                title: "YouTube video",
                src: format!("{YOUTUBE}/embed/{}", id.0),
                sandbox: PLAYER_SANDBOX,
                // YouTube requires the embedding origin, never our path or query.
                referrer_policy: "strict-origin",
            },
            Self::Video(Video::Vimeo(id)) => WebFrame {
                player: WebPlayer::Vimeo,
                title: "Vimeo video",
                src: format!("{VIMEO}/video/{}?dnt=1", id.0),
                sandbox: PLAYER_SANDBOX,
                referrer_policy: "no-referrer",
            },
            Self::WebPage(WebPage::Spotify(id)) => WebFrame {
                player: WebPlayer::Spotify,
                title: "Spotify player",
                src: format!("{SPOTIFY}/embed/{}", id.0.replace(':', "/")),
                sandbox: PLAYER_SANDBOX,
                referrer_policy: "no-referrer",
            },
            _ => return None,
        })
    }
}
