//! The pictures that ship inside the binary.

pub(crate) struct Picture {
    pub name: &'static str,
    pub width: u32,
    pub height: u32,
    /// `#rrggbb`, the colour covering most of the picture first.
    pub palette: &'static [&'static str],
    pub bytes: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/pictures.rs"));

pub(crate) const MIME: &str = "image/webp";

pub(crate) fn picture(name: &str) -> Option<&'static Picture> {
    PICTURES.iter().find(|picture| picture.name == name)
}
