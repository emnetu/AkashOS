//! What a file's name says: that it is private, or that it takes effect by itself later.

use std::collections::BTreeSet;

use akash_kernel::private_project_path;
use akash_proto::{RunsLater, RunsLaterKind};

/// Stricter than the kernel. The person may open such a file after confirming it;
/// an agent never gets it, because what it reads goes to its provider.
pub(crate) fn private(path: &str) -> bool {
    private_project_path(path) || path.split('/').any(private_name)
}

fn private_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let joined: String = name
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .collect();
    name.starts_with(".env")
        || ["privatekey", "apikey", "serviceaccount"]
            .iter()
            .any(|word| joined.contains(word))
        || [
            "_netrc",
            ".pgpass",
            ".my.cnf",
            ".dockercfg",
            ".s3cfg",
            ".boto",
            ".vault-pass",
            ".terraformrc",
        ]
        .contains(&name.as_str())
        || [
            ".keystore",
            ".jceks",
            ".p8",
            ".pkcs12",
            ".gpg",
            ".ovpn",
            ".tfstate",
            ".tfstate.backup",
            ".tfvars",
            ".tfvars.json",
        ]
        .iter()
        .any(|ending| name.ends_with(ending))
}

/// How keys of well-known services begin, and how much has to follow at least.
const TOKENS: &[(&str, usize)] = &[
    ("ghp_", 36),
    ("gho_", 36),
    ("ghu_", 36),
    ("ghs_", 36),
    ("ghr_", 36),
    ("github_pat_", 80),
    ("glpat-", 20),
    ("sk-ant-", 80),
    ("sk-proj-", 40),
    ("sk-svcacct-", 40),
    ("sk-admin-", 40),
    ("sk-", 48),
    ("sk_live_", 24),
    ("rk_live_", 24),
    ("whsec_", 32),
    ("npm_", 36),
    ("pypi-AgEIcHlwaS5vcmc", 50),
    ("xoxa-", 40),
    ("xoxb-", 40),
    ("xoxp-", 40),
    ("xoxs-", 40),
    ("xapp-", 40),
    ("hf_", 34),
    ("dop_v1_", 64),
    ("SG.", 60),
];

/// A private key or an access key under an ordinary name. The person can't overrule this,
/// so only what looks like nothing else counts.
pub(crate) fn holds_a_key(text: &str) -> bool {
    let mut words = text.as_bytes().split(|byte| !in_token(*byte));
    holds_a_private_key(text) || words.any(is_a_token)
}

fn in_token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
}

fn is_a_token(word: &[u8]) -> bool {
    // The shortest of them. Nearly every word ends here.
    if word.len() < 20 {
        return false;
    }
    let word = std::str::from_utf8(word).unwrap_or_default();
    let aws = ["AKIA", "ASIA"].iter().any(|begins| {
        let id = word.strip_prefix(begins).unwrap_or_default().as_bytes();
        id.len() == 16 && id.iter().all(|b| matches!(b, b'A'..=b'Z' | b'2'..=b'7'))
    });
    let service = TOKENS.iter().any(|(begins, least)| {
        let key = word.strip_prefix(begins);
        key.is_some_and(|key| key.len() >= *least && is_mixed(key))
    });
    (aws || service) && !is_made_up(word)
}

/// Tells a key from a long name in code.
fn is_mixed(key: &str) -> bool {
    let kinds: BTreeSet<u8> = key.bytes().collect();
    let of = |class: fn(&u8) -> bool| usize::from(kinds.iter().any(class));
    let classes = of(u8::is_ascii_digit) + of(u8::is_ascii_lowercase) + of(u8::is_ascii_uppercase);
    kinds.len() >= 8 && classes >= 2
}

/// Examples in documentation and tests are no secret.
fn is_made_up(word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    [
        "example", "your", "test", "fake", "dummy", "xxxx", "0000", "1234", "abcd",
    ]
    .iter()
    .any(|sign| word.contains(sign))
}

/// Code that only mentions the header is fine: what gives a key away is the header with a
/// line of the key below it.
fn holds_a_private_key(text: &str) -> bool {
    let mut lines = text.lines().map(str::trim);
    while let Some(line) = lines.next() {
        if line.starts_with("PuTTY-User-Key-File-") {
            return true;
        }
        if line.starts_with("-----BEGIN ") && line.ends_with("PRIVATE KEY-----") {
            // An encrypted key has a few headers and an empty line first.
            let body = lines
                .clone()
                .take(5)
                .any(|line| line.len() >= 40 && line.bytes().all(in_base64));
            if body {
                return true;
            }
        }
    }
    false
}

fn in_base64(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=')
}

/// Characters nobody sees. Some filesystems skip them when they compare names, so a
/// name that contains one could mean another file than the one it shows.
pub(crate) fn hidden(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
        | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}'
        | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// Folders that hold copies of other people's work or build output. A change there would
/// be lost with the next install or build.
pub(crate) fn made_by_tools(path: &str) -> bool {
    path.split('/')
        .any(|name| name.eq_ignore_ascii_case("node_modules"))
}

struct Rule {
    kind: RunsLaterKind,
    why: &'static str,
    names: &'static [&'static str],
    endings: &'static [&'static str],
    folders: &'static [&'static str],
}

/// The first one that fits counts, so what is most specific comes first.
const RULES: &[Rule] = &[
    Rule {
        kind: RunsLaterKind::Git,
        why: "Git can run it when you commit, check out or push.",
        names: &[
            ".gitattributes",
            ".gitmodules",
            ".pre-commit-config.yaml",
            "lefthook.yml",
            "lefthook.yaml",
            ".lintstagedrc",
        ],
        endings: &[],
        folders: &[".husky", ".githooks"],
    },
    Rule {
        kind: RunsLaterKind::Ci,
        why: "The build server runs it after a push, often with access to secrets.",
        names: &[
            ".gitlab-ci.yml",
            ".travis.yml",
            ".drone.yml",
            ".woodpecker.yml",
            "appveyor.yml",
            "azure-pipelines.yml",
            "bitbucket-pipelines.yml",
            "cloudbuild.yaml",
            "jenkinsfile",
        ],
        endings: &[],
        folders: &[
            ".github/workflows",
            ".github/actions",
            ".circleci",
            ".buildkite",
            ".woodpecker",
        ],
    },
    Rule {
        kind: RunsLaterKind::Agents,
        why: "Other agents take instructions or tools from it.",
        names: &[
            "agents.md",
            "claude.md",
            "gemini.md",
            "skill.md",
            ".mcp.json",
            "mcp.json",
            ".cursorrules",
            ".windsurfrules",
            "copilot-instructions.md",
        ],
        endings: &[],
        folders: &[
            ".claude",
            ".codex",
            ".cursor",
            ".agents",
            ".github/instructions",
            ".github/prompts",
            ".github/agents",
        ],
    },
    Rule {
        kind: RunsLaterKind::Editor,
        why: "An editor can run commands from it when the project is opened.",
        names: &[".exrc", ".vimrc", ".nvimrc", ".nvim.lua", ".dir-locals.el"],
        endings: &[".code-workspace", ".sublime-project"],
        folders: &[".vscode", ".idea", ".vs", ".zed", ".fleet", ".devcontainer"],
    },
    Rule {
        kind: RunsLaterKind::Lockfile,
        why: "It decides which packages are downloaded, and their code runs here.",
        names: &[
            "cargo.lock",
            "package-lock.json",
            "npm-shrinkwrap.json",
            "yarn.lock",
            "pnpm-lock.yaml",
            "bun.lock",
            "bun.lockb",
            "deno.lock",
            "poetry.lock",
            "pdm.lock",
            "uv.lock",
            "pipfile.lock",
            "gemfile.lock",
            "composer.lock",
            "packages.lock.json",
            "flake.lock",
            "go.sum",
        ],
        endings: &[],
        folders: &[],
    },
    Rule {
        kind: RunsLaterKind::Packages,
        why: "It names packages and commands that run when the project is installed or built.",
        names: &[
            "package.json",
            "cargo.toml",
            "pyproject.toml",
            "requirements.txt",
            "pipfile",
            "gemfile",
            "composer.json",
            "deno.json",
            "deno.jsonc",
            "bunfig.toml",
            "pnpm-workspace.yaml",
            ".pnpmfile.cjs",
            ".yarnrc.yml",
            "go.mod",
            "packages.config",
        ],
        endings: &[".gemspec"],
        folders: &[".yarn"],
    },
    Rule {
        kind: RunsLaterKind::Build,
        why: "It runs, or decides what runs, when the project is built or tested.",
        names: &[
            "build.rs",
            "rust-toolchain",
            "rust-toolchain.toml",
            "trunk.toml",
            "makefile",
            "gnumakefile",
            "cmakelists.txt",
            "meson.build",
            "build.zig",
            "build.sbt",
            "build",
            "workspace",
            "module.bazel",
            "build.bazel",
            "pom.xml",
            "gradlew",
            "mvnw",
            "gradle-wrapper.properties",
            "setup.py",
            "setup.cfg",
            "tox.ini",
            "conftest.py",
            "noxfile.py",
            "justfile",
            "taskfile.yml",
            "rakefile",
            "vagrantfile",
            "dockerfile",
            "containerfile",
            "gulpfile.js",
            "gruntfile.js",
            "binding.gyp",
            "configure",
            "configure.ac",
            ".babelrc.js",
            ".eslintrc.js",
            ".eslintrc.cjs",
            ".envrc",
            "mise.toml",
            ".mise.toml",
        ],
        endings: &[
            ".mk",
            ".cmake",
            ".gradle",
            ".gradle.kts",
            ".dockerfile",
            ".csproj",
            ".fsproj",
            ".vbproj",
            ".vcxproj",
            ".props",
            ".targets",
            ".bzl",
            ".nix",
            ".config.js",
            ".config.cjs",
            ".config.mjs",
            ".config.ts",
            ".config.mts",
            ".config.cts",
        ],
        folders: &[".cargo", ".mvn"],
    },
    Rule {
        kind: RunsLaterKind::Script,
        why: "It is a script. Whatever calls it runs what it says now.",
        names: &[],
        endings: &[
            ".sh", ".bash", ".zsh", ".fish", ".ps1", ".psm1", ".bat", ".cmd", ".vbs",
        ],
        folders: &[],
    },
];

/// A file that does something without being opened, once it is in the project.
/// `text` is the version that would be applied.
pub(crate) fn runs_later(path: &str, text: Option<&[u8]>) -> Option<RunsLater> {
    let path = path.to_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    let below = |folder: &&str| {
        path.strip_prefix(*folder)
            .is_some_and(|rest| rest.starts_with('/'))
            || path.contains(&format!("/{folder}/"))
    };
    let composed = name.ends_with(".yml") || name.ends_with(".yaml");
    let found = RULES.iter().find(|rule| {
        rule.names.contains(&name)
            || rule.endings.iter().any(|ending| name.ends_with(ending))
            || rule.folders.iter().any(below)
            || rule.kind == RunsLaterKind::Build
                && (name.starts_with("dockerfile.")
                    || composed
                        && (name.starts_with("docker-compose") || name.starts_with("compose.")))
            || rule.kind == RunsLaterKind::Packages
                && name.starts_with("requirements")
                && name.ends_with(".txt")
            || rule.kind == RunsLaterKind::Script
                && text.is_some_and(|text| text.starts_with(b"#!"))
    })?;
    Some(RunsLater {
        kind: found.kind,
        why: found.why.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_names_are_wider_for_an_agent_than_for_the_person() {
        for path in [
            ".env",
            ".envrc",
            "config/.env.local",
            "deploy/prod.tfstate",
            "deploy/prod.tfvars",
            "android/release.keystore",
            "certs/server.pem",
            "a/.ssh/config",
            "ops/service-account-prod.json",
            "private_key.txt",
            "API-Key.txt",
            ".pgpass",
        ] {
            assert!(private(path), "{path}");
        }
        for path in ["src/main.rs", "docs/environment.md", "src/keyboard.rs"] {
            assert!(!private(path), "{path}");
        }
    }

    #[test]
    fn a_key_is_recognized_by_its_content_and_code_about_keys_is_not() {
        let body = "Abcd0123".repeat(8);
        let header = |kind: &str| format!("-----BEGIN {kind}PRIVATE KEY-----");
        assert!(holds_a_key(&format!("{}\n{body}\n", header(""))));
        assert!(holds_a_key(&format!(
            "note\r\n  {}\r\nProc-Type: 4,ENCRYPTED\r\n\r\n  {body}\r\n",
            header("RSA ")
        )));
        assert!(holds_a_key("PuTTY-User-Key-File-3: ssh-ed25519\n"));
        assert!(!holds_a_key(&format!(
            "if line == \"{}\" {{\n    return true;\n}}\n",
            header("")
        )));
        assert!(!holds_a_key(&format!("{}\n...\n", header(""))));
        assert!(!holds_a_key(&format!(
            "-----BEGIN CERTIFICATE-----\n{body}\n"
        )));
    }

    #[test]
    fn an_access_key_is_recognized_wherever_it_stands_and_an_example_is_not() {
        // Put together here, so that nothing in this file looks like a real one.
        let some = |count: usize| "Q7rK2mZp9LsV4tNc8WbH".chars().cycle().take(count);
        let key = |begins: &str, count| format!("{begins}{}", some(count).collect::<String>());
        let github = key("ghp_", 36);
        for text in [
            format!("token = \"{github}\"\n"),
            format!("git clone https://robot:{github}@example.org/shop.git"),
            format!("a\n\n  key: {}\n", key("sk-ant-api03-", 95)),
            key("sk_live_", 24),
            format!("id={}{}", "AKIA", "QWERTZUIOPASDFGH"),
        ] {
            assert!(holds_a_key(&text), "{text}");
        }
        for text in [
            key("ghp_", 35),
            key("Xghp_", 36),
            format!("ghp_{}", "x1".repeat(18)),
            format!("ghp_example{}", &github[4..]),
            format!("npm_{}", "a_long_name_that_only_looks_like_one"),
            format!("{}{}", "AKIA", "IOSFODNN7EXAMPLE"),
            format!("{}{}", "AKIA", "QWERTZUIOPASDFGHJ"),
        ] {
            assert!(!holds_a_key(&text), "{text}");
        }
    }

    #[test]
    fn files_that_act_later_are_pointed_out_wherever_they_are() {
        use RunsLaterKind::*;
        let kind = |path: &str| runs_later(path, None).map(|later| later.kind);
        for (path, expected) in [
            ("crates/a/build.rs", Build),
            ("Makefile", Build),
            (".cargo/config.toml", Build),
            ("web/vite.config.ts", Build),
            ("Dockerfile.dev", Build),
            ("docker-compose.prod.yml", Build),
            ("web/package.json", Packages),
            ("Cargo.toml", Packages),
            ("requirements-dev.txt", Packages),
            ("Cargo.lock", Lockfile),
            (".github/workflows/ci.yml", Ci),
            (".vscode/tasks.json", Editor),
            (".husky/pre-commit", Git),
            (".gitattributes", Git),
            ("tools/run.ps1", Script),
            ("AGENTS.md", Agents),
            ("sub/.claude/settings.json", Agents),
        ] {
            assert_eq!(kind(path), Some(expected), "{path}");
        }
        for path in ["src/main.rs", "README.md", "docs/build.md", "src/make.rs"] {
            assert_eq!(kind(path), None, "{path}");
        }
        assert_eq!(
            runs_later("tools/run", Some(b"#!/bin/sh\n")).map(|later| later.kind),
            Some(Script)
        );
    }
}
