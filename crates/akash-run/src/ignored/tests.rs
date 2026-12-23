//! The same questions to this code and to the real Git, about many made-up projects.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    ops::ControlFlow,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
};

use akash_kernel::Kernel;

use super::is_left_out;
use crate::{
    copy::join,
    lab::Lab,
    walk::{Seen, walk},
};

const PROJECTS: u64 = 40;
const RULES_FOR_EACH: usize = 25;

const NAMES: [&str; 16] = [
    "a", "b", "ab", "abc", "build", "Build", "x.log", "y.LOG", "a b", "[x]", "a.b", "ä", "#x",
    "!x", ".hid", "doc",
];
const PIECES: [&str; 27] = [
    "*",
    "*",
    "*",
    "**",
    "***",
    "?",
    "[ab]",
    "[!a]",
    "[^b]",
    "[a-c]",
    "[[:alpha:]]",
    "\\a",
    "\\#x",
    "\\!x",
    "\\[x]",
    "[",
    "]",
    "\\",
    ".",
    "l",
    "log",
    "LOG",
    "a",
    "b",
    "Ä",
    "{a,b}",
    "..",
];

/// Numbers that look random and are the same every time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((mixed ^ (mixed >> 31)) % sides as u64) as usize
    }

    fn one_in(&mut self, sides: usize) -> bool {
        self.roll(sides) == 0
    }

    fn of(&mut self, all: &[&'static str]) -> &'static str {
        all[self.roll(all.len())]
    }

    fn fill(&mut self, folder: &Path, depth: usize) {
        for _ in 0..3 + self.roll(4) {
            let path = folder.join(self.of(&NAMES));
            if path.exists() {
                continue;
            }
            if depth < 3 && self.one_in(2) {
                fs::create_dir(&path).unwrap();
                self.fill(&path, depth + 1);
            } else {
                fs::write(&path, "x").unwrap();
            }
        }
    }

    fn rule(&mut self) -> String {
        let mut rule = String::new();
        rule.push_str(if self.one_in(4) { "!" } else { "" });
        rule.push_str(if self.one_in(4) { "/" } else { "" });
        for part in 0..[1, 1, 1, 2, 2, 3][self.roll(6)] {
            rule.push_str(if part > 0 { "/" } else { "" });
            match self.roll(5) {
                0 => rule.push_str("**"),
                1 | 2 => (0..=self.roll(3)).for_each(|_| rule.push_str(self.of(&PIECES))),
                _ => rule.push_str(self.of(&NAMES)),
            }
        }
        rule.push_str(if self.one_in(4) { "/" } else { "" });
        rule.push_str(match self.roll(16) {
            0 => " ",
            1 => "  ",
            2 => "\\ ",
            3 => "\t",
            _ => "",
        });
        rule
    }

    fn rules(&mut self) -> String {
        let rules: Vec<String> = (0..=self.roll(6)).map(|_| self.rule()).collect();
        let end = if self.one_in(4) { "\r\n" } else { "\n" };
        let mark = if self.one_in(8) { "\u{feff}" } else { "" };
        let last = if self.one_in(4) { "" } else { end };
        format!("{mark}{}{last}", rules.join(end))
    }
}

/// Every path in the project, and whether it is a folder.
fn all_in(top: &Path, folder: &str, found: &mut Vec<(String, bool)>) {
    for entry in fs::read_dir(top.join(folder)).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if name == ".git" {
            continue;
        }
        let (path, directory) = (join(folder, &name), entry.file_type().unwrap().is_dir());
        if directory {
            all_in(top, &path, found);
        }
        found.push((path, directory));
    }
}

/// What Git prints, with nothing of this computer's own settings.
fn git(lab: &Lab, arguments: &[&str], input: &str) -> BTreeSet<String> {
    let mut git = Command::new("git")
        .args(arguments)
        .current_dir(lab.project())
        .env("HOME", lab.folder.path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("XDG_CONFIG_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = git.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    let output = git.wait_with_output().unwrap();
    // `check-ignore` ends with 1 when it found nothing.
    assert!(matches!(output.status.code(), Some(0 | 1)), "{arguments:?}");
    let printed = String::from_utf8(output.stdout).unwrap();
    let paths = printed.split_terminator('\0').map(Into::into);
    paths.collect()
}

#[test]
#[ignore = "asks the installed Git about a thousand sets of rules"]
fn an_agent_sees_what_git_would_add() {
    let (mut asked, mut left_out, mut wrong) = (0, 0, Vec::new());
    for seed in 0..PROJECTS {
        let mut dice = Dice(seed);
        let lab = Lab::whose_owner_ignores("");
        let top = lab.project();
        dice.fill(&top, 0);
        git(&lab, &["init", "-q", "--template="], "");
        fs::create_dir(top.join(".git/info")).unwrap();
        let project = lab.kernel.projects()[0].clone();

        let mut paths = Vec::new();
        all_in(&top, "", &mut paths);
        let folders = paths.iter().filter(|(_, directory)| *directory);
        let folders: Vec<PathBuf> = folders.map(|(path, _)| top.join(path)).collect();
        for set in 0..RULES_FOR_EACH {
            let mut lists = BTreeMap::from([(top.join(".gitignore"), dice.rules())]);
            for _ in 0..dice.roll(4) {
                let folder = folders.get(dice.roll(folders.len() + 1)).unwrap_or(&top);
                lists.insert(folder.join(".gitignore"), dice.rules());
            }
            for own in [".git/info/exclude", "../.config/git/ignore"] {
                if dice.one_in(3) {
                    lists.insert(top.join(own), dice.rules());
                }
            }
            for (path, rules) in &lists {
                fs::write(path, rules).unwrap();
            }

            let mut paths = Vec::new();
            all_in(&top, "", &mut paths);
            let input: String = paths.iter().map(|(path, _)| format!("{path}\0")).collect();
            let gits = git(
                &lab,
                &["check-ignore", "--stdin", "--no-index", "-z"],
                &input,
            );
            for (path, directory) in &paths {
                let ours = is_left_out(&*project, &[], path, *directory);
                let ours = ours.unwrap_or_else(|_| panic!("{path}"));
                asked += 1;
                left_out += usize::from(ours);
                if ours != gits.contains(path) {
                    wrong.push(format!("{seed}/{set}: {path}, ours {ours}, {lists:?}"));
                }
            }

            let others = ["ls-files", "--others", "--exclude-standard", "-z"];
            let gits = git(&lab, &others, "");
            let mut ours = BTreeSet::new();
            let mut visit = |seen: Seen| {
                if let Seen::File(path) = seen {
                    ours.insert(path.to_owned());
                }
                ControlFlow::Continue(())
            };
            let whole = walk(&*project, &[], "", &AtomicBool::new(false), &mut visit);
            assert!(whole.is_ok_and(|whole| whole));
            for path in ours.symmetric_difference(&gits) {
                wrong.push(format!("{seed}/{set}: walk, {path}, {lists:?}"));
            }
            for path in lists.keys() {
                fs::remove_file(path).unwrap();
            }
        }
    }
    println!("asked {asked}, left out {left_out}, wrong {}", wrong.len());
    wrong.iter().take(12).for_each(|wrong| println!("{wrong}"));
    assert!(wrong.is_empty());
}
