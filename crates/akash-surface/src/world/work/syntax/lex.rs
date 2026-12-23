//! Read one visible line independently: a review may have neither neighbour.

use std::ops::Range;

use Language::*;
use Tone::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Language {
    Rust,
    Script,
    Python,
    Go,
    Html,
    Css,
    Json,
    Toml,
    Yaml,
    Markdown,
    Shell,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tone {
    Comment,
    String,
    Keyword,
}

impl Language {
    pub fn of(path: &str) -> Option<Self> {
        let name = path.rsplit(['/', '\\']).next()?;
        Some(
            match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
                "rs" => Rust,
                "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" => Script,
                "py" | "pyw" | "pyi" => Python,
                "go" => Go,
                "html" | "htm" => Html,
                "css" => Css,
                "json" => Json,
                "toml" => Toml,
                "yml" | "yaml" => Yaml,
                "md" | "markdown" => Markdown,
                "sh" | "bash" | "zsh" | "bashrc" | "zshrc" | "profile" => Shell,
                _ => return None,
            },
        )
    }

    pub fn colours(self, line: &str) -> Vec<(Tone, Range<usize>)> {
        // Bound the number of browser ranges even for a whole program on one line.
        let line = &line[..line.floor_char_boundary(8_192)];
        let mut tokens = Vec::new();
        let mut at = 0;
        let mut tag = false;
        while at < line.len() && tokens.len() < 256 {
            let rest = &line[at..];
            let first = rest.as_bytes()[0];
            let before = &line[..at];
            let (tone, len) = if matches!(self, Rust | Script | Go) && rest.starts_with("//")
                || first == b'#'
                    && (matches!(self, Python | Toml)
                        || matches!(self, Shell | Yaml)
                            && (at == 0 || before.ends_with(char::is_whitespace)))
            {
                (Comment, rest.len())
            } else if matches!(self, Rust | Script | Go | Css) && rest.starts_with("/*") {
                (Comment, through(rest, 2, "*/"))
            } else if matches!(self, Html | Markdown) && rest.starts_with("<!--") {
                (Comment, through(rest, 4, "-->"))
            } else if self == Markdown
                && first == b'#'
                && before.trim().is_empty()
                && rest.trim_start_matches('#').starts_with(' ')
            {
                (Keyword, rest.len())
            } else if self == Toml && first == b'[' && before.trim().is_empty() {
                (
                    Keyword,
                    through(rest, 1, if rest.starts_with("[[") { "]]" } else { "]" }),
                )
            } else if self == Html && first == b'<' {
                tag = true;
                let name = rest[1..].trim_start_matches(['/', '!']);
                (Keyword, rest.len() - name.len() + identifier(name, true))
            } else if tag && first == b'>' {
                tag = false;
                (Keyword, 1)
            } else if (self != Html || tag) && self.quote(first) {
                if self == Rust && first == b'\'' {
                    // A lifetime such as &'static str is not a character literal.
                    let name = identifier(&rest[1..], false);
                    if name > 0 && !rest[1 + name..].starts_with('\'') {
                        at += 1 + name;
                        continue;
                    }
                }
                (String, quoted(rest, first, self == Markdown))
            } else {
                let len = identifier(rest, matches!(self, Css | Toml | Yaml));
                if len == 0 {
                    at += rest.chars().next().unwrap().len_utf8();
                    continue;
                }
                if !self.keyword(&rest[..len], before, &rest[len..]) {
                    at += len;
                    continue;
                }
                (Keyword, len)
            };
            tokens.push((tone, at..at + len));
            at += len;
        }
        tokens
    }

    fn quote(self, first: u8) -> bool {
        match first {
            b'`' => matches!(self, Script | Go | Shell | Markdown),
            b'"' => self != Markdown,
            b'\'' => !matches!(self, Json | Markdown),
            _ => false,
        }
    }

    fn keyword(self, word: &str, before: &str, after: &str) -> bool {
        let words = match self {
            Rust => {
                "as async await break const continue crate dyn else enum extern false fn for \
                if impl in let loop match mod move mut pub ref return self Self static struct \
                super trait true type unsafe use where while yield"
            }
            Script => {
                "abstract as async await boolean break case catch class const continue \
                debugger declare default delete do else enum export extends false finally for \
                from function if implements import in instanceof interface keyof let new null \
                number of private protected public readonly return static string super switch \
                this throw true try type typeof undefined unknown var void while with yield"
            }
            Python => {
                "and as assert async await break case class continue def del elif else \
                except False finally for from global if import in is lambda match None nonlocal \
                not or pass raise return True try while with yield"
            }
            Go => {
                "break case chan const continue default defer else fallthrough false for func \
                go goto if import interface map nil package range return select struct switch \
                true type var"
            }
            Shell => {
                "case do done elif else esac export fi for function if in local readonly \
                return then until while"
            }
            Json => "false null true",
            Toml if after.trim_start().starts_with('=') => return true,
            Toml => "true false",
            Yaml if after.starts_with(':') => return true,
            Yaml => "true false null yes no",
            Css => return after.trim_start().starts_with(':') || before.ends_with('@'),
            Html | Markdown => return false,
        };
        words.split_ascii_whitespace().any(|w| w == word)
    }
}

fn identifier(s: &str, dashed: bool) -> usize {
    s.find(|c: char| !(c.is_alphanumeric() || c == '_' || dashed && c == '-'))
        .unwrap_or(s.len())
}

fn through(s: &str, from: usize, end: &str) -> usize {
    s[from..]
        .find(end)
        .map_or(s.len(), |at| from + at + end.len())
}

fn quoted(s: &str, quote: u8, markdown: bool) -> usize {
    if markdown {
        let n = s.len() - s.trim_start_matches('`').len();
        return through(s, n, &s[..n]);
    }
    let mut escaped = false;
    for (at, b) in s.bytes().enumerate().skip(1) {
        if !escaped && b == quote {
            return at + 1;
        }
        escaped = !escaped && b == b'\\';
    }
    s.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read<'a>(path: &str, line: &'a str) -> Vec<(Tone, &'a str)> {
        Language::of(path)
            .into_iter()
            .flat_map(|lang| lang.colours(line))
            .map(|(tone, part)| (tone, &line[part]))
            .collect()
    }

    #[test]
    fn quotes_keep_their_own_punctuation_and_lifetimes_stay_plain() {
        assert_eq!(
            read(
                "src/ferry.rs",
                "let item: &'static str = \"a\\\"//\"; // end"
            ),
            [
                (Keyword, "let"),
                (String, "\"a\\\"//\""),
                (Comment, "// end")
            ]
        );
        assert_eq!(
            read("a.PY", "if\u{e9} = '#'; # if"),
            [(String, "'#'"), (Comment, "# if")]
        );
        assert!(read("src.ts/notes", "if true //").is_empty());
    }
}
