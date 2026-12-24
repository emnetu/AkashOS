//! Where a repository is fetched from, by its own settings.

use crate::persons_git::unquoted;

/// A name, a password or a token that stands in its address stays in here. Nobody above this
/// crate gets it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRemote {
    pub name: String,
    /// In lower case and without a port.
    pub host: String,
    /// What comes after the host: letters, digits, `-`, `_`, `.` and `/`, without `.git`.
    pub path: String,
    /// `gh-resolved`: the repository the person chose when `gh` asked them. `base` is this one,
    /// anything else has the form of `path`.
    pub chosen: Option<String>,
}

/// In the order in which they stand there. One whose address isn't on another computer, or
/// can't be told apart from a password, is left out.
pub(crate) fn remotes(settings: &[u8]) -> Vec<GitRemote> {
    let text = String::from_utf8_lossy(settings);
    let mut found: Vec<(String, Option<String>, Option<String>)> = Vec::new();
    let mut inside = false;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let mut line = line.trim();
        if let Some((head, rest)) = line.strip_prefix('[').and_then(|l| l.split_once(']')) {
            let name = named(head);
            inside = name.is_some();
            // Git lets the same section begin again further down.
            if let Some(name) = name {
                let at = found.iter().position(|(known, ..)| *known == name);
                let remote = at.map_or((name, None, None), |at| found.remove(at));
                found.push(remote);
            }
            line = rest;
        }
        let (true, Some((_, address, chosen)), Some((key, value))) =
            (inside, found.last_mut(), line.split_once('='))
        else {
            continue;
        };
        let is = |name| key.trim().eq_ignore_ascii_case(name);
        if is("url") && address.is_none() {
            *address = unquoted(value);
        } else if is("gh-resolved") {
            *chosen = unquoted(value).filter(|value| plain(value));
        }
    }
    let place = |(name, address, chosen): (String, Option<String>, Option<String>)| {
        let (host, path) = place(address?.trim())?;
        Some(GitRemote {
            name,
            host,
            path,
            chosen,
        })
    };
    found.into_iter().filter_map(place).collect()
}

/// `remote "origin"`
fn named(head: &str) -> Option<String> {
    let (section, name) = head.trim().split_once(char::is_whitespace)?;
    let name = name.trim().strip_prefix('"')?.strip_suffix('"')?;
    let fits = section.eq_ignore_ascii_case("remote") && !name.contains(['"', '\\']);
    fits.then(|| name.to_owned())
}

fn place(address: &str) -> Option<(String, String)> {
    let (host, path) = match address.split_once("://") {
        Some((scheme, rest)) => {
            let far = ["https", "http", "ssh", "git", "git+ssh"];
            if !far.iter().any(|known| scheme.eq_ignore_ascii_case(known)) {
                return None;
            }
            let (host, path) = rest.split_once('/')?;
            let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
            (host.split_once(':').map_or(host, |(host, _)| host), path)
        }
        // `git@github.com:mara/shop.git`. With one letter it is a drive.
        None => {
            let (host, path) = address.split_once(':').filter(|(host, _)| host.len() > 1)?;
            (host.rsplit_once('@').map_or(host, |(_, host)| host), path)
        }
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let host_is_one = !host.is_empty() && host.bytes().all(|b| in_a_name(b) && b != b'_');
    (host_is_one && plain(path)).then(|| (host.to_ascii_lowercase(), path.to_owned()))
}

/// Nothing that could still be a part of a password: one with a `/` in it would otherwise look
/// like a folder.
fn plain(path: &str) -> bool {
    !path.is_empty() && path.bytes().all(|b| in_a_name(b) || b == b'/')
}

fn in_a_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(settings: &str) -> Vec<(String, String, String, Option<String>)> {
        let all = remotes(settings.as_bytes()).into_iter();
        all.map(|r| (r.name, r.host, r.path, r.chosen)).collect()
    }

    #[test]
    fn every_way_to_write_an_address_names_the_same_place() {
        for address in [
            "https://github.com/mara/shop",
            "https://github.com/mara/shop.git",
            "HTTPS://GitHub.com/mara/shop.git/",
            "https://github.com:443/mara/shop",
            "git@github.com:mara/shop.git",
            "github.com:mara/shop",
            "ssh://git@github.com/mara/shop.git",
            "ssh://git@github.com:22/mara/shop",
            "git://github.com/mara/shop.git",
            "\"https://github.com/mara/shop\" ; ours",
        ] {
            let [(name, host, path, chosen)] =
                &read(&format!("[remote \"origin\"]\n\turl = {address}\n"))[..]
            else {
                panic!("{address}");
            };
            assert_eq!((&name[..], &host[..]), ("origin", "github.com"));
            assert_eq!((&path[..], chosen), ("mara/shop", &None), "{address}");
        }
    }

    #[test]
    fn nothing_from_before_the_host_gets_out() {
        let secret = "river-stone-42";
        for (address, known) in [
            ("https://mara:river-stone-42@github.com/mara/shop", true),
            ("https://river-stone-42@github.com/mara/shop", true),
            ("https://mara:a@river-stone-42@github.com/mara/shop", true),
            ("river-stone-42@github.com:mara/shop", true),
            ("https://mara:a/river-stone-42@github.com/mara/shop", false),
            ("https://github.com/mara/shop?key=river-stone-42", false),
            ("https://github.com/mara/shop#river-stone-42", true),
            ("\"https://github.com/mara/shop#river-stone-42\"", false),
        ] {
            let found = remotes(format!("[remote \"origin\"]\nurl = {address}").as_bytes());
            assert_eq!(!found.is_empty(), known, "{address}");
            assert!(!format!("{found:?}").contains(secret), "{address}");
            assert!(found.iter().all(|r| r.path == "mara/shop"));
        }
    }

    #[test]
    fn only_remotes_on_another_computer_count_and_all_of_them_in_their_order() {
        let settings = r#"
            [core]
                url = https://github.com/not/this
            [remote "backup"]
                url = D:\\copies\\shop
            [Remote "upstream"] URL = https://github.com/kiln/shop.git
                url = https://github.com/kiln/second
                gh-resolved = base
            [remote "old"]
                url = ../shop
            [remote "disk"]
                url = file:///copies/shop
            [branch "main"]
                url = https://github.com/not/this-either
            [remote "origin"]
                fetch = +refs/heads/*:refs/remotes/origin/*
                pushurl = git@github.com:else/where
            [remote "origin"]
                url = git@example.org:mara/shop.git
                gh-resolved = kiln/shop
            [remote]
                url = https://github.com/no/name
        "#;
        let expected = [
            ("upstream", "github.com", "kiln/shop", Some("base")),
            ("origin", "example.org", "mara/shop", Some("kiln/shop")),
        ];
        let expected = expected.map(|(name, host, path, chosen)| {
            (
                name.into(),
                host.into(),
                path.into(),
                chosen.map(str::to_owned),
            )
        });
        assert_eq!(read(settings), expected);
        assert_eq!(read(""), []);
    }
}
