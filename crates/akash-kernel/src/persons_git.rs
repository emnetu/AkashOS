//! What the person's own Git settings leave out in every repository (`core.excludesFile`).

use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, ErrorKind, Read},
    path::{Path, PathBuf},
};

const SETTINGS: usize = 256 << 10;
/// Git follows this many settings files from one to the next.
const DEPTH: u32 = 10;
/// Only Git itself could tell. Whoever asks has to say that the list wasn't seen.
const UNCLEAR: ErrorKind = ErrorKind::InvalidData;

#[derive(Clone)]
pub(crate) struct PersonsGit {
    home: PathBuf,
    /// Has `git/config` and `git/ignore` in it.
    config: PathBuf,
    /// For everyone who uses this computer.
    shared: Option<PathBuf>,
}

impl PersonsGit {
    pub fn at(home: PathBuf) -> Self {
        Self {
            config: home.join(".config"),
            shared: None,
            home,
        }
    }

    /// `None` in a container, which isn't the person's computer.
    pub fn find(read: impl Fn(&str) -> Option<OsString>) -> Option<Self> {
        let set = |name| read(name).filter(|value| !value.is_empty());
        if set("AKASH_VESSEL").is_some_and(|vessel| vessel == "docker") {
            return None;
        }
        let on_a_share = || {
            let mut home = set("HOMEDRIVE")?;
            home.push(set("HOMEPATH")?);
            Path::new(&home).is_dir().then_some(home)
        };
        let home = set("HOME").or_else(on_a_share);
        let mut found = Self::at(home.or_else(|| set("USERPROFILE"))?.into());
        if let Some(config) = set("XDG_CONFIG_HOME") {
            found.config = config.into();
        }
        found.shared = Some(match set("PROGRAMFILES") {
            Some(programs) => Path::new(&programs).join("Git/etc/gitconfig"),
            None => "/etc/gitconfig".into(),
        });
        Some(found)
    }

    /// The list, empty when there is none. `repository` has settings of its own, which lie in
    /// `folder` and have the last word.
    pub fn excludes(&self, repository: &[u8], folder: &Path, limit: usize) -> io::Result<Vec<u8>> {
        let mut list = self.config.join("git/ignore");
        let own = [self.config.join("git/config"), self.home.join(".gitconfig")];
        for settings in self.shared.iter().chain(&own) {
            if let Some(named) = self.named_in(settings, DEPTH)? {
                list = named;
            }
        }
        if let Some(named) = self.named(repository, folder, DEPTH)? {
            list = named;
        }
        Ok(read(&list, limit)?.unwrap_or_default())
    }

    fn named_in(&self, settings: &Path, depth: u32) -> io::Result<Option<PathBuf>> {
        let folder = settings.parent().unwrap_or(Path::new(""));
        match read(settings, SETTINGS)? {
            Some(text) => self.named(&text, folder, depth),
            None => Ok(None),
        }
    }

    /// The list that these settings name, and those they take in from other files.
    fn named(&self, settings: &[u8], folder: &Path, depth: u32) -> io::Result<Option<PathBuf>> {
        let text = String::from_utf8_lossy(settings);
        let (mut section, mut named) = (String::new(), None);
        for line in text.trim_start_matches('\u{feff}').lines() {
            let mut line = line.trim();
            let head = line.strip_prefix('[').and_then(|line| line.split_once(']'));
            if let Some((name, rest)) = head {
                section = name.trim().to_ascii_lowercase();
                line = rest;
            }
            let (key, value) = line.split_once('=').unwrap_or((line, ""));
            let is = |name| key.trim().eq_ignore_ascii_case(name);
            let conditional = section.starts_with("includeif");
            if section == "core" && is("excludesfile") {
                let list = self.path(value, Path::new(""))?;
                // Git would look for it wherever it was started.
                if !list.is_absolute() && !list.as_os_str().is_empty() {
                    return Err(UNCLEAR.into());
                }
                named = Some(list);
            } else if (section == "include" || conditional) && is("path") {
                let depth = depth.checked_sub(1).ok_or(UNCLEAR)?;
                match self.named_in(&self.path(value, folder)?, depth)? {
                    // It only counts in some repositories or on some branches.
                    Some(_) if conditional => return Err(UNCLEAR.into()),
                    Some(list) => named = Some(list),
                    None => {}
                }
            }
        }
        Ok(named)
    }

    fn path(&self, value: &str, folder: &Path) -> io::Result<PathBuf> {
        let value = unquoted(value).ok_or(UNCLEAR)?;
        match value.strip_prefix("~/") {
            Some(rest) => Ok(self.home.join(rest)),
            None if value.starts_with(['~', '%', ':']) => Err(UNCLEAR.into()),
            None => Ok(folder.join(value)),
        }
    }
}

/// `None` when the value goes on in the next line or isn't one.
fn unquoted(text: &str) -> Option<String> {
    let (mut value, mut quoted, mut end) = (String::new(), false, 0);
    let mut chars = text.trim_start().chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '#' | ';' if !quoted => break,
            '\\' => value.push(match chars.next()? {
                same @ ('\\' | '"') => same,
                't' => '\t',
                _ => return None,
            }),
            _ => value.push(c),
        }
        if quoted || !c.is_whitespace() {
            end = value.len();
        }
    }
    value.truncate(end);
    (!quoted).then_some(value)
}

/// `None` when there is nothing. Follows links as Git does, because people keep such files in
/// a repository of their own.
fn read(path: &Path, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let metadata = match fs::metadata(path) {
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Ok(None);
        }
        metadata => metadata?,
    };
    if path == Path::new("/dev/null") {
        return Ok(None);
    }
    // Opening a pipe would wait for its other end.
    if !metadata.is_file() {
        return Err(UNCLEAR.into());
    }
    let mut bytes = Vec::new();
    let file = File::open(path)?;
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(ErrorKind::FileTooLarge.into());
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kernel, LinuxKernel};

    fn home() -> (tempfile::TempDir, PersonsGit) {
        let home = tempfile::tempdir().unwrap();
        for (name, text) in [
            (".config/git/ignore", "usual"),
            ("mine", "mine"),
            ("work/list", "work"),
            ("work/settings", "[core]\nexcludesFile = ~/work/list\n"),
            ("name", "[user]\nname = Mara\n"),
        ] {
            let file = home.path().join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        let git = PersonsGit::at(home.path().into());
        (home, git)
    }

    #[test]
    fn it_is_the_list_that_git_would_take() {
        let (home, git) = home();
        let list = |settings: &str| {
            fs::write(home.path().join(".gitconfig"), settings).unwrap();
            let list = git.excludes(b"", Path::new(""), 100)?;
            io::Result::Ok(String::from_utf8(list).unwrap())
        };
        let mine = home.path().join("mine").display().to_string();
        let mine = format!("[core]\nexcludesfile = {}\n", mine.replace('\\', "\\\\"));
        for (settings, expected) in [
            ("", "usual"),
            ("[core]\n\texcludesFile = ~/mine\n", "mine"),
            ("[CORE] EXCLUDESFILE=\"~/mine\" ; the old one", "mine"),
            (&mine, "mine"),
            (
                "[core]\nexcludesfile = ~/mine\nexcludesfile = ~/work/list",
                "work",
            ),
            ("[core]\n# excludesfile = ~/mine\n", "usual"),
            ("[user]\nexcludesfile = ~/mine\n", "usual"),
            ("[core]\nexcludesfile = ~/gone\n", ""),
            ("[core]\nexcludesfile =\n", ""),
            ("\u{feff}[include]\npath = work/settings\n", "work"),
            ("[include]\npath = gone\npath = name\n", "usual"),
            ("[includeIf \"gitdir:~/work/\"]\npath = name\n", "usual"),
        ] {
            assert_eq!(list(settings).unwrap(), expected, "{settings}");
        }
        for unclear in [
            "[includeIf \"gitdir:~/work/\"]\npath = work/settings\n",
            "[include]\npath = .gitconfig\n",
            "[core]\nexcludesfile = ~mara/mine\n",
            "[core]\nexcludesfile = %(prefix)/mine\n",
            "[core]\nexcludesfile = mine\n",
            "[core]\nexcludesfile = ~/mi\\\nne\n",
            "[core]\nexcludesfile = ~/work\n",
        ] {
            assert!(list(unclear).is_err(), "{unclear}");
        }

        list("[core]\nexcludesfile = ~/mine\n").unwrap();
        assert!(git.excludes(b"", Path::new(""), 3).is_err());

        let [data, keys, shop] = ["data", "keys", "work/shop"].map(|at| home.path().join(at));
        fs::create_dir_all(shop.join(".git")).unwrap();
        fs::write(
            shop.join(".git/config"),
            "[include]\npath = ../../settings\n",
        )
        .unwrap();
        let kernel = LinuxKernel::new(data, keys, "127.0.0.1:0").unwrap();
        let kernel = kernel.with_home(home.path()).with_project(shop).unwrap();
        assert_eq!(kernel.projects()[0].git_excludes(100).unwrap(), b"work");
    }

    #[test]
    fn it_is_only_looked_for_on_the_persons_own_computer() {
        let (home, _) = home();
        let at = home.path().as_os_str();
        let find = |settings: &[(&str, &str)]| {
            let git = PersonsGit::find(|name| match name {
                "HOME" | "USERPROFILE" => settings
                    .iter()
                    .any(|(set, _)| *set == name)
                    .then(|| at.into()),
                _ => settings
                    .iter()
                    .find(|(set, _)| *set == name)
                    .map(|(_, value)| value.into()),
            })?;
            Some(git.excludes(b"", Path::new(""), 100).unwrap())
        };
        assert_eq!(find(&[("HOME", "")]).unwrap(), b"usual");
        assert_eq!(find(&[("USERPROFILE", "")]).unwrap(), b"usual");
        assert_eq!(find(&[("HOME", ""), ("AKASH_VESSEL", "docker")]), None);
        assert_eq!(find(&[]), None);
    }
}
