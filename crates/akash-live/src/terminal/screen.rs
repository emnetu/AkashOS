//! Keep screen drawing, not terminal requests. One filter per PTY, before
//! replay: a client may join at any event, even in the middle of an OSC.

#[derive(Default)]
pub(super) struct Filter {
    state: State,
    params: Vec<u8>,
    utf8: Vec<u8>,
}

#[derive(Clone, Copy, Default)]
enum State {
    #[default]
    Text,
    Escape,
    Charset(u8),
    Csi,
    SkipCsi,
    String,
    StringEscape,
}

impl Filter {
    pub(super) fn push(&mut self, bytes: &[u8], out: &mut Vec<u8>) {
        for &byte in bytes {
            // C1 controls can be raw or UTF-8 encoded. A continuation byte
            // in an ordinary character is neither, even across PTY reads.
            if !self.utf8.is_empty() {
                self.utf8.push(byte);
                match str::from_utf8(&self.utf8) {
                    Ok(_) => {
                        if self.utf8[0] == 0xc2 && byte < 0xa0 {
                            self.byte(byte, out);
                        } else if matches!(self.state, State::Text) {
                            out.extend_from_slice(&self.utf8);
                        }
                        self.utf8.clear();
                        continue;
                    }
                    Err(e) if e.error_len().is_none() => continue,
                    Err(_) => {
                        self.utf8.pop();
                        if matches!(self.state, State::Text) {
                            out.extend_from_slice(&self.utf8);
                        }
                        self.utf8.clear();
                    }
                }
            }
            if (0xc2..=0xf4).contains(&byte) {
                self.utf8.push(byte);
            } else {
                self.byte(byte, out);
            }
        }
    }

    fn byte(&mut self, byte: u8, out: &mut Vec<u8>) {
        use State::*;
        // Never accumulate a control string. This covers OSC (including
        // links, title and clipboard), DCS, SOS, PM, APC and screen titles.
        if matches!(self.state, String | StringEscape) {
            self.state = match byte {
                0x07 | 0x18 | 0x1a | 0x9c => Text,
                b'\\' if matches!(self.state, StringEscape) => Text,
                0x1b => StringEscape,
                _ => String,
            };
            return;
        }
        self.state = match (self.state, byte) {
            (_, 0x1b) => Escape,
            (_, 0x18 | 0x1a) => Text,
            (_, 0x90 | 0x98 | 0x9d..=0x9f) | (Escape, b'P' | b'X' | b']' | b'^' | b'_' | b'k') => {
                String
            }
            (_, 0x9b) | (Escape, b'[') => {
                self.params.clear();
                Csi
            }
            (Csi, 0x40..=0x7e) => {
                if screen_command(&self.params, byte) {
                    out.extend_from_slice(b"\x1b[");
                    out.extend_from_slice(&self.params);
                    out.push(byte);
                }
                Text
            }
            (Csi, 0x20..=0x3f) if self.params.len() < 96 => {
                self.params.push(byte);
                Csi
            }
            (SkipCsi, 0x40..=0x7e) => Text,
            (Csi | SkipCsi, _) => SkipCsi,
            (Escape, b'(' | b')') => Charset(byte),
            (Charset(set), b'0' | b'B' | b'A') => {
                out.extend_from_slice(&[0x1b, set, byte]);
                Text
            }
            (Escape, b'7' | b'8' | b'=' | b'>' | b'D' | b'E' | b'H' | b'M' | b'c') => {
                out.extend_from_slice(&[0x1b, byte]);
                Text
            }
            (Text, 0x08..=0x0f | 0x20..=0x7e | 0xa0..=0xff) => {
                out.push(byte);
                Text
            }
            _ => Text,
        };
    }
}

fn screen_command(params: &[u8], command: u8) -> bool {
    match command {
        // Insert, cursor, wrapping, alternate screen and bracketed paste.
        b'h' | b'l' => match params.strip_prefix(b"?") {
            Some(modes) => modes.split(|&b| b == b';').all(|mode| {
                matches!(
                    mode,
                    b"1" | b"6"
                        | b"7"
                        | b"12"
                        | b"25"
                        | b"47"
                        | b"1047"
                        | b"1048"
                        | b"1049"
                        | b"2004"
                )
            }),
            None => matches!(params, b"4" | b"20"),
        },
        b'q' => matches!(params, [b'0'..=b'6', b' '] | [b' ']),
        // Bound repeats and coordinates, not just the byte length. Do not
        // pass window operations, status queries or device reports.
        b'@'..=b'M'
        | b'P'
        | b'S'
        | b'T'
        | b'X'
        | b'Z'
        | b'`'..=b'b'
        | b'd'..=b'g'
        | b'm'
        | b'r'
        | b's'
        | b'u' => params
            .split(|&b| matches!(b, b';' | b':'))
            .all(|n| n.len() <= 3 && n.iter().all(u8::is_ascii_digit)),
        _ => false,
    }
}
