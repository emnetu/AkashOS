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
    /// `None` when a launcher has asked Git for the list. Then the person's own files are out of
    /// sight here, and a path means something else than on their computer.
    home: Option<PathBuf>,
    /// In the order in which Git reads them. The last one that names a list counts.
    settings: Vec<PathBuf>,
    /// What counts when none of them names one. Empty when there is none.
    list: PathBuf,
}

impl PersonsGit {
    pub fn at(home: PathBuf) -> Self {
        let config = home.join(".config");
        Self::new(home, &config, None)
    }

    /// `config` has `git/config` and `git/ignore` in it. `shared` is for everyone who uses this
    /// computer.
    fn new(home: PathBuf, config: &Path, shared: Option<PathBuf>) -> Self {
        let own = [config.join("git/config"), home.join(".gitconfig")];
        Self {
            settings: shared.into_iter().chain(own).collect(),
            list: config.join("git/ignore"),
            home: Some(home),
        }
    }

    /// `None` in a container that nobody told, because it isn't the person's computer.
    pub fn find(read: impl Fn(&str) -> Option<OsString>) -> Option<Self> {
        if let Some(list) = read("AKASH_GIT_IGNORE") {
            return Some(Self {
                home: None,
                settings: Vec::new(),
                list: list.into(),
            });
        }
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
        let home = PathBuf::from(home.or_else(|| set("USERPROFILE"))?);
        let config = set("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
        let shared = match set("PROGRAMFILES") {
            Some(programs) => Path::new(&programs).join("Git/etc/gitconfig"),
            None => "/etc/gitconfig".into(),
        };
        Some(Self::new(home, &config, Some(shared)))
    }

    /// The list, empty when there is none. `repository` has settings of its own, which lie in
    /// `folder` and have the last word.
    pub fn excludes(&self, repository: &[u8], folder: &Path, limit: usize) -> io::Result<Vec<u8>> {
        let mut list = self.list.clone();
        for settings in &self.settings {
            if let Some(named) = self.named_in(settings, DEPTH)? {
                list = named;
            }
        }
        if let Some(named) = self.named(repository, folder, DEPTH)? {
            list = named;
        }
        Ok(self.read(&list, limit)?.unwrap_or_default())
    }

    fn read(&self, path: &Path, limit: usize) -> io::Result<Option<Vec<u8>>> {
        let found = read(path, limit)?;
        if found.is_none() && self.home.is_none() && !path.as_os_str().is_empty() {
            return Err(UNCLEAR.into());
        }
        Ok(found)
    }

    fn named_in(&self, settings: &Path, depth: u32) -> io::Result<Option<PathBuf>> {
        let folder = settings.parent().unwrap_or(Path::new(""));
        match self.read(settings, SETTINGS)? {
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
        match (value.strip_prefix("~/"), &self.home) {
            (Some(rest), Some(home)) => Ok(home.join(rest)),
            (_, None) if value.starts_with('/') => Err(UNCLEAR.into()),
            _ if value.starts_with(['~', '%', ':']) => Err(UNCLEAR.into()),
            _ => Ok(folder.join(value)),
        }
    }
}

/// `None` when the value goes on in the next line or isn't one.
pub(crate) fn unquoted(text: &str) -> Option<String> {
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
    if path == Path::new("/dev/null") {
        return Ok(Some(Vec::new()));
    }
    let metadata = match fs::metadata(path) {
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Ok(None);
        }
        metadata => metadata?,
    };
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

    #[test]
    fn a_launcher_says_which_list_counts_inside_a_container() {
        let (home, _) = home();
        let at = |name: &str| home.path().join(name).display().to_string();
        let told = |list: &str, repository: &str| {
            let git = PersonsGit::find(|name| match name {
                "AKASH_GIT_IGNORE" => Some(list.into()),
                "AKASH_VESSEL" => Some("docker".into()),
                "HOME" => Some(home.path().into()),
                _ => None,
            });
            let list = git
                .unwrap()
                .excludes(repository.as_bytes(), home.path(), 100)?;
            io::Result::Ok(String::from_utf8(list).unwrap())
        };
        let mine = at("mine");
        assert_eq!(told("", "").unwrap(), "");
        assert_eq!(told(&mine, "").unwrap(), "mine");
        assert_eq!(told(&mine, "[include]\npath = name\n").unwrap(), "mine");
        assert_eq!(told(&mine, "[core]\nexcludesfile =\n").unwrap(), "");

        assert!(told(&at("gone"), "").is_err());
        for elsewhere in [
            "[core]\nexcludesfile = ~/work/list\n",
            "[core]\nexcludesfile = /etc/hosts\n",
            "[include]\npath = gone\n",
            "[include]\npath = /dev/null\n",
        ] {
            assert!(told(&mine, elsewhere).is_err(), "{elsewhere}");
        }
    }
}
