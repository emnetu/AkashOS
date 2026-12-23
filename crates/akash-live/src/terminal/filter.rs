//! Bound repeat counts and control strings before the VT parser. Preserve
//! only the queries that the service itself knows how to answer.

#[derive(Default)]
pub(super) struct Filter {
    state: State,
    params: Vec<u8>,
    utf8: Vec<u8>,
    osc: Option<Vec<u8>>,
    graphics: [bool; 2],
    charset: usize,
    pub(super) reset: bool,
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
                        } else {
                            self.osc = None;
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
        // Only exact foreground/background queries survive. Even an
        // unterminated OSC cannot grow the buffer.
        if matches!(self.state, String | StringEscape) {
            let escaped = matches!(self.state, StringEscape);
            if matches!(byte, 0x07 | 0x9c) || (escaped && byte == b'\\') {
                if let Some(osc) = self.osc.take()
                    && matches!(osc.as_slice(), b"10;?" | b"11;?")
                {
                    out.extend_from_slice(b"\x1b]");
                    out.extend_from_slice(&osc);
                    out.push(7);
                }
                self.state = Text;
            } else if matches!(byte, 0x18 | 0x1a) {
                self.osc = None;
                self.state = Text;
            } else if byte == 0x1b {
                self.state = StringEscape;
            } else {
                if let Some(osc) = &mut self.osc {
                    if !escaped && osc.len() < 4 {
                        osc.push(byte);
                    } else {
                        self.osc = None;
                    }
                }
                self.state = String;
            }
            return;
        }
        self.state = match (self.state, byte) {
            (_, 0x1b) => Escape,
            (_, 0x18 | 0x1a) => Text,
            (_, 0x9d) | (Escape, b']') => {
                self.osc = Some(Vec::with_capacity(4));
                String
            }
            (_, 0x90 | 0x98 | 0x9e | 0x9f) | (Escape, b'P' | b'X' | b'^' | b'_' | b'k') => String,
            (_, 0x9b) | (Escape, b'[') => {
                self.params.clear();
                Csi
            }
            (Csi, 0x40..=0x7e) => {
                if byte == b'J' && self.params == b"3" {
                    self.reset = true;
                }
                if matches!(byte, b's' | b'u') && self.params.is_empty() {
                    out.extend_from_slice(if byte == b's' { b"\x1b7" } else { b"\x1b8" });
                } else if byte == b'h' || byte == b'l' {
                    self.modes(byte, out);
                } else if screen_command(&self.params, byte) {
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
                self.graphics[usize::from(set == b')')] = byte == b'0';
                Text
            }
            (Text, 0x0e | 0x0f) => {
                self.charset = usize::from(byte == 0x0e);
                Text
            }
            (Text, b'`'..=b'~') if self.graphics[self.charset] => {
                const DEC: &str = "◆▒␉␌␍␊°±␤␋┘┐┌└┼⎺⎻─⎼⎽├┤┴┬│≤≥π≠£·";
                let ch = DEC.chars().nth(usize::from(byte - b'`')).unwrap();
                out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
                Text
            }
            (Escape, b'c') => {
                self.reset = true;
                self.graphics = [false; 2];
                self.charset = 0;
                out.extend_from_slice(b"\x1b[?1004;2026l\x1bc");
                Text
            }
            (Escape, b'D' | b'E') => {
                if byte == b'E' {
                    out.push(b'\r');
                }
                out.push(b'\n');
                Text
            }
            (Escape, b'7' | b'8' | b'=' | b'>' | b'M' | b'Z') => {
                out.extend_from_slice(&[0x1b, byte]);
                Text
            }
            (Text, 0x08..=0x0d | 0x20..=0x7e | 0xa0..=0xff) => {
                out.push(byte);
                Text
            }
            _ => Text,
        };
    }

    fn modes(&self, command: u8, out: &mut Vec<u8>) {
        let Some(modes) = self.params.strip_prefix(b"?") else {
            return;
        };
        for mode in modes.split(|&b| b == b';') {
            let mode = match mode {
                b"1047" => b"47",
                b"1048" => {
                    out.extend_from_slice(if command == b'h' { b"\x1b7" } else { b"\x1b8" });
                    continue;
                }
                b"1" | b"6" | b"9" | b"25" | b"47" | b"1000" | b"1002" | b"1003" | b"1004"
                | b"1005" | b"1006" | b"1049" | b"2004" | b"2026" => mode,
                _ => continue,
            };
            out.extend_from_slice(b"\x1b[?");
            out.extend_from_slice(mode);
            out.push(command);
        }
    }
}

fn screen_command(params: &[u8], command: u8) -> bool {
    match command {
        b'n' => matches!(params, b"5" | b"6" | b"?6"),
        b'c' => matches!(params, b"" | b"0" | b">" | b">0"),
        b'p' => matches!(params, b"?2026$" | b"?1004$" | b"?2004$"),
        b't' => params == b"18",
        b'q' => matches!(params, [b'0'..=b'6', b' '] | [b' ']),
        // Bound repeats and coordinates, not just the byte length.
        b'@'..=b'M'
        | b'P'
        | b'S'
        | b'T'
        | b'X'
        | b'Z'
        | b'`'..=b'b'
        | b'd'..=b'g'
        | b'm'
        | b'r' => params
            .split(|&b| matches!(b, b';' | b':'))
            .all(|n| n.len() <= 3 && n.iter().all(u8::is_ascii_digit)),
        _ => false,
    }
}
