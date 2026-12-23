//! Files that do something without being opened: at the next commit, install or build, or
//! as soon as a program starts in their folder.

use akash_proto::{RunsLater, RunsLaterKind};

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
