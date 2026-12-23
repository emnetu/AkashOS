//! Files that do something without being opened: at the next commit, install or build, or
//! as soon as a program starts in their folder. The person says yes to each of them alone.

use akash_proto::{RunsLater, RunsLaterKind};
use gix_glob::{wildmatch, wildmatch::Mode};

struct Rule {
    kind: RunsLaterKind,
    why: &'static str,
    /// What is different once it is deleted.
    gone: &'static str,
    /// In small letters, much as in a `.gitignore`: a folder ends with a slash and stands for
    /// everything in it, and a slash at the beginning means the top of the project.
    files: &'static str,
}

/// The first one that fits counts, so what is most specific comes first.
const RULES: &[Rule] = &[
    Rule {
        kind: RunsLaterKind::Git,
        why: "Git can run it when you commit, check out or push.",
        gone: "Git could run it when you commit, check out or push. A check may be missing without it.",
        files: "
            .husky/ .githooks/ .git-hooks/ .lefthook/ .lefthook-local/
            .lefthook.* .lefthook-local.* lefthook.* lefthook-local.*
            .pre-commit-config.y*ml .pre-commit-hooks.y*ml .overcommit.yml .lintstagedrc*
            .huskyrc* .simple-git-hooks.* simple-git-hooks.* .captainhook.json captainhook.json
            grumphp.yml
            applypatch-msg pre-applypatch post-applypatch pre-commit pre-merge-commit
            prepare-commit-msg commit-msg post-commit pre-push pre-rebase post-checkout
            post-merge post-rewrite post-index-change fsmonitor-watchman
        ",
    },
    Rule {
        kind: RunsLaterKind::Git,
        why: "Git follows it when you commit, check out or push.",
        gone: "Git followed it when you commit, check out or push. It may treat your files differently now.",
        files: ".gitattributes .gitmodules .lfsconfig",
    },
    Rule {
        kind: RunsLaterKind::Git,
        why: "Git can take its folder for a repository of its own, and run commands named there.",
        gone: "Git could take its folder for a repository of its own. It no longer does.",
        files: "head",
    },
    Rule {
        kind: RunsLaterKind::Ci,
        why: "A server runs it after a push, often with access to secrets.",
        gone: "A server ran it after a push. A check may be missing without it.",
        files: "
            .github/workflows/ .github/actions/ .gitlab/ci/ .gitea/workflows/ .gitea/actions/
            .forgejo/workflows/ .forgejo/actions/ .circleci/ .buildkite/ .woodpecker/
            .semaphore/ .teamcity/ .tekton/ .azure-pipelines/
            *.gitlab-ci.yml .travis.yml .drone.* .woodpecker.y*ml .appveyor.yml appveyor.yml
            .azure-pipelines*.y*ml azure-pipelines*.y*ml bitbucket-pipelines.yml .cirrus.*
            cloudbuild.y*ml cloudbuild.json buildspec.y*ml jenkinsfile* codemagic.yaml
            bitrise.yml netlify.toml vercel.json render.yaml railway.json railway.toml
            amplify.yml heroku.yml procfile fly.toml wrangler.toml wrangler.json*
        ",
    },
    Rule {
        kind: RunsLaterKind::Ci,
        why: "It decides who has to look at a change before it goes in.",
        gone: "It decided who has to look at a change before it goes in. Maybe nobody has to now.",
        files: "codeowners renovate.json*",
    },
    Rule {
        kind: RunsLaterKind::Agents,
        why: "Other agents take instructions or tools from it.",
        gone: "Other agents took instructions and limits from it. They work without them now.",
        files: "
            .claude/ .claude-plugin/ .codex/ .cursor/ .agents/ .agent/ .windsurf/ .gemini/
            .clinerules/ .cline/ .roo/ .kiro/ .amazonq/ .continue/ .junie/ .qwen/ .opencode/
            .augment/ .trae/ .goose/ .factory/ .crush/ .ai/ .aiassistant/ .copilot/
            .github/agents/ .github/chatmodes/ .github/copilot/ .github/hooks/
            .github/instructions/ .github/plugin/ .github/prompts/ .github/skills/ .gitlab/duo/
            agents.md agents.*.md agent.md claude.md claude.*.md gemini.md qwen.md warp.md
            crush.md skill.md copilot-instructions.md *.instructions.md *.prompt.md
            *.chatmode.md *.agent.md *.mdc
            .mcp.json mcp.json .cursorrules .windsurfrules .clinerules .roorules* .roomodes
            .goosehints .rules .replit .aider* opencode.json* crush.json
        ",
    },
    Rule {
        kind: RunsLaterKind::Editor,
        why: "An editor can run commands from it when the project is opened.",
        gone: "An editor took settings and commands from it. It works without them now.",
        files: "
            .vscode/ .idea/ .vs/ .zed/ .fleet/ .run/ .devcontainer/ .gitpod/ .helix/ .nova/
            .theia/ .vim/ .nvim/ .emacs.d/ .settings/ assets/editor/
            .devcontainer.json .gitpod.yml .devfile.yaml devfile.yaml .project .exrc .vimrc
            .gvimrc _vimrc .nvimrc .nvim.lua .lvimrc .lazy.lua .dir-locals*.el nbproject/
            .ycm_extra_conf.py hie.yaml .gdbinit .lldbinit tasks.vs.json launch.vs.json
            *.code-workspace *.sublime-project *.uproject *.uplugin project.godot
        ",
    },
    Rule {
        kind: RunsLaterKind::Lockfile,
        why: "It decides which packages are downloaded, and their code runs here.",
        gone: "It fixed which packages are downloaded. The next install picks them anew, and their code runs here.",
        files: "
            *.lock *.lockb *.lockfile *.lock.json *.lock.hcl *-lock.json *-lock.y*ml
            npm-shrinkwrap.json go.sum go.work.sum gems.locked cartfile.resolved
            package.resolved pylock*.toml cabal.project.freeze verification-metadata.xml
            manifest.toml juliamanifest.toml
        ",
    },
    Rule {
        kind: RunsLaterKind::Packages,
        why: "It names packages and commands that run when the project is installed or built.",
        gone: "It named packages and commands for installing and building. Both may go differently without it.",
        files: "
            package.json package.json5 package.yaml pnpm-workspace.y*ml .pnpmfile.* .pnp.*
            .yarnrc* .yarn/ bunfig.toml deno.json* lerna.json nx.json turbo.json* rush.json
            importmap.json import_map.json bower.json
            cargo.toml go.mod go.work pyproject.toml requirements*.txt requirements*.in
            requirements/*.txt requirements/*.in constraints*.txt pipfile poetry.toml uv.toml
            pip.conf /environment.y*ml pixi.toml gemfile *.gemfile gems.rb *.gemspec .bundle/
            composer.json packages.config nuget.config /global.json dotnet-tools.json *.nuspec
            libs.versions.toml pubspec.y*ml podfile *.podspec cartfile* package.swift
            package@swift*.swift mix.exs rebar.config* *.cabal stack.yaml *.opam *.rockspec
            cpanfile vcpkg*.json conanfile.* brewfile devbox.json paket.dependencies
            pluginfile mintfile berksfile puppetfile aptfile shard.yml *.nimble gleam.toml
            project.toml juliaproject.toml packages/manifest.json
        ",
    },
    Rule {
        kind: RunsLaterKind::Build,
        why: "It runs, or decides what runs, when the project is built or tested.",
        gone: "It ran, or decided what ran, when the project was built or tested. A check may be missing without it.",
        files: "
            .cargo/ .mvn/ .mise/ .storybook/ buildsrc/
            build.rs rust-toolchain rust-toolchain.toml trunk.toml cross.toml dioxus.toml
            tauri.conf.json* tauri.*.conf.json
            makefile makefile.* gnumakefile *.mk cmakelists.txt *.cmake cmake*presets.json
            configure configure.ac configure.in *.m4 meson.build meson.options
            meson_options.txt *.wrap *.ninja *.mak *.pro *.pri *.spec pkgbuild
            build.zig build.zig.zon *.gyp *.gypi *.gn .gn sconstruct
            sconscript wscript premake*.lua xmake.lua dune dune-project dune-workspace setup.hs
            cabal.project* *.sbt project/build.properties build.sc build.mill* build.xml build.pl
            dist.ini *.cake build.fsx build workspace *.bazel *.bzl .bazelrc .buckconfig* buck
            pants.toml build.y*ml dub.json dub.sdl nim.cfg *.nims configure.win configure.ucrt
            project.clj deps.edn build.clj build.boot bb.edn shadow-cljs.edn config/*.exs
            magefile.go magefiles/ analysis_options.y*ml dart_test.yaml
            bacon.toml release.toml deny.toml clippy.toml meta-inf/services/
            pom.xml gradlew mvnw gradle-wrapper.properties gradle.properties *.gradle
            *.gradle.kts *.*proj *.*proj.user *.props *.targets *.rsp *.tt *.pubxml
            *.runsettings *.sln* launchsettings.json *.pbxproj *.xcconfig *.xcscheme
            setup.py setup.cfg tox.ini tox.toml pytest.ini pytest.toml conftest.py noxfile.py
            hatch.toml hatch_build.py build.py mypy.ini pylintrc .pylintrc .flake8 fabfile.py
            dodo.py locustfile.py doc/conf.py docs/conf.py source/conf.py
            justfile .justfile *.just taskfile.y*ml taskfile.dist.y*ml rakefile *.rake thorfile
            vagrantfile earthfile tiltfile guardfile capfile fastfile dangerfile snakefile
            spec_helper.rb rails_helper.rb test_helper.* pest.php
            dockerfile dockerfile.* *.dockerfile containerfile containerfile.* *.containerfile
            docker-bake*.hcl docker-bake*.json docker-compose*.y*ml compose.y*ml compose.*.y*ml *.nix
            snapcraft.y*ml gulpfile.* gulpfile.js/ gruntfile.* jakefile jakefile.*
            webpack.*.[jt]s ember-cli-build.js gatsby-*.[jt]s config-overrides.js package-scripts.js
            package-scripts.y*ml electron-builder.y*ml electron-builder.[jt]*
            *.config.[jt]s *.config.[cm][jt]s *.conf.[jt]s *.conf.[cm][jt]s .*rc.[jt]s
            .*rc.[cm][jt]s babel.config.json jest.config.json angular.json tsconfig*.json
            jsconfig*.json nodemon*.json project.json app.json eas.json biome.json* tslint.json
            jest*.[jt]s jest*.[cm][jt]s vitest*.[jt]s vitest*.[cm][jt]s
            *.workspace.[jt]s *.workspace.[cm][jt]s *.workspace.json
            *.setup.[jt]s *.setup.[cm][jt]s *.teardown.[jt]s *.teardown.[cm][jt]s
            setuptests.*[jt]s* setup-tests.*[jt]s* test-setup.*[jt]s* setup-jest.*[jt]s*
            setup-vitest.*[jt]s* global-setup.*[jt]s* globalsetup.*[jt]s*
            global-teardown.*[jt]s* globalteardown.*[jt]s*
            cypress.json cypress/support/ cypress/plugins/ testem.js* nightwatch.json mocha.opts
            phpunit.xml* phpstan.neon* .php-cs-fixer* .rubocop*.yml .rspec .release-it.*
            .goreleaser.y*ml goreleaser.y*ml skaffold.y*ml mise.toml mise.*.toml .mise.toml
            .mise.*.toml
        ",
    },
    Rule {
        kind: RunsLaterKind::Script,
        why: "It is a script. Whatever calls it runs what it says now.",
        gone: "It was a script. Whatever called it finds nothing now.",
        files: "
            *.sh *.bash *.zsh *.fish *.ksh *.csh *.nu *.ps1 *.psm1 *.psd1 *.bat *.cmd *.vbs
            *.wsf *.hta *.reg *.command
        ",
    },
    Rule {
        kind: RunsLaterKind::Program,
        why: "Windows acts on it as soon as its folder is opened.",
        gone: "Windows acted on it when its folder was opened. It no longer does.",
        files: "
            desktop.ini autorun.inf *.lnk *.scf *.url *.library-ms *.search-ms
            *.searchconnector-ms
        ",
    },
    Rule {
        kind: RunsLaterKind::Program,
        why: "It decides what is set up on servers, and can run commands while doing so.",
        gone: "It decided what is set up on servers. The next time, what it set up may be taken down.",
        files: "
            *.tf *.tf.json *.tofu *.tofu.json *.tfbackend terragrunt*.hcl root.hcl *.pkr.hcl
            *.nomad *.nomad.hcl pulumi.y*ml pulumi.*.y*ml cdk.json cdktf.json
            serverless.y*ml serverless.[jt]s* firebase.json *.bicep helmfile.y*ml chart.yaml
            kustomization.y*ml playbook*.y*ml
        ",
    },
    Rule {
        kind: RunsLaterKind::Program,
        why: "A program that starts here reads it by itself and can run commands from it.",
        gone: "A program that starts here read it by itself. It may act differently now.",
        files: "
            sitecustomize.py usercustomize.py *.pth ipython_config.py jupyter*config.py
            node.config.json ansible.cfg web.config caddyfile crontab procfile.* mprocs.y*ml
            process-compose*.y*ml gunicorn.conf.py celeryconfig.py supervisord.conf php.ini
            dbt_project.yml user.clj startup.m
        ",
    },
    Rule {
        kind: RunsLaterKind::Ci,
        why: "The server that keeps the project follows it after a push.",
        gone: "The server that keeps the project followed it after a push. A check may be missing without it.",
        files: ".github/ .gitlab/ .gitea/ .forgejo/ .bitbucket/ .azuredevops/",
    },
];

impl Rule {
    fn fits(&self, path: &str) -> bool {
        let mut files = self.files.split_whitespace();
        files.any(|pattern| stands_for(pattern, path))
    }

    fn says(&self, deleted: bool) -> RunsLater {
        RunsLater {
            kind: self.kind,
            why: if deleted { self.gone } else { self.why }.into(),
        }
    }
}

fn stands_for(pattern: &str, path: &str) -> bool {
    if let Some(folder) = pattern.strip_suffix('/') {
        return format!("/{path}").contains(&format!("/{folder}/"));
    }
    let (pattern, part) = match pattern.strip_prefix('/') {
        Some(pattern) => (pattern, path),
        None => {
            // As many names from the end of the path as the pattern has.
            let names = pattern.matches('/').count();
            let before = path.rmatch_indices('/').nth(names);
            (pattern, before.map_or(path, |(at, _)| &path[at + 1..]))
        }
    };
    wildmatch(pattern.into(), part.into(), Mode::NO_MATCH_SLASH_LITERAL)
}

/// Files that keep others out. One more rule in them does no harm, so they count only when a
/// change can let something in. For what a checker overlooks it is the other way round.
const IGNORE: Rule = Rule {
    kind: RunsLaterKind::Ignore,
    why: "It keeps files out of Git, of a release or of an agent's reach. This can let some in.",
    gone: "It kept files out of Git, of a release or of an agent's reach. Some can get in now.",
    files: "
        .gitignore .dockerignore .containerignore .npmignore .vscodeignore .vercelignore
        .helmignore .cursorignore .cursorindexingignore .codeiumignore .geminiignore
        .aiexclude .aiignore .clineignore .rooignore .aiderignore .copilotignore .claudeignore
    ",
};

/// A name with a dot that no rule knows.
const DOTTED: Rule = Rule {
    kind: RunsLaterKind::Program,
    why: "Names that start with a dot are meant for tools, which read such files by themselves.",
    gone: "Names that start with a dot are meant for tools. One of them may act differently now.",
    files: "",
};

/// These start with a dot and make nothing happen.
const HARMLESS: &str = ".gitkeep .keep .changeset/*.md";

/// What a changed file does without being opened, once the change is in the project. The
/// texts are what the agent found and what it left. `None` is no file.
pub(crate) fn runs_later(
    path: &str,
    start: Option<&[u8]>,
    agent: Option<&[u8]>,
) -> Option<RunsLater> {
    // Some filesystems take "\u{17f}" for an "s". Upper and then lower case makes it one.
    let path = path.to_uppercase().to_lowercase();
    if IGNORE.fits(&path) {
        let new_at_top = start.is_none() && path.starts_with('.');
        return match lets_in(&path, start, agent) {
            true => Some(IGNORE.says(agent.is_none())),
            false => new_at_top.then(|| DOTTED.says(false)),
        };
    }
    let mut texts = [start, agent].into_iter().flatten();
    let script = texts.any(|text| text.starts_with(b"#!"));
    let mut rules = RULES.iter();
    let known = rules.find(|rule| rule.fits(&path) || script && rule.kind == RunsLaterKind::Script);
    let harmless = || HARMLESS.split(' ').any(|file| stands_for(file, &path));
    let dotted = || path.split('/').any(|name| name.starts_with('.')) && !harmless();
    let found = known.or_else(|| dotted().then_some(&DOTTED))?;
    Some(found.says(agent.is_none()))
}

/// Whether a rule is gone or has another place, or a new one takes files back in.
fn lets_in(path: &str, start: Option<&[u8]>, agent: Option<&[u8]>) -> bool {
    // Some tools go by `.gitignore` only as long as they have no such file of their own.
    if start.is_none() && !stands_for(".gitignore", path) {
        return true;
    }
    let [start, agent] = [start, agent].map(|text| String::from_utf8_lossy(text.unwrap_or(b"")));
    let rule = |line: &&str| !line.trim().is_empty() && !line.starts_with('#');
    let mut before = start.lines().filter(rule).peekable();
    for line in agent.lines().filter(rule) {
        if before.next_if_eq(&line).is_none() && line.trim_start().starts_with('!') {
            return true;
        }
    }
    before.next().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_that_act_later_are_pointed_out_wherever_they_are() {
        use RunsLaterKind::*;
        let kind = |path: &str| runs_later(path, None, Some(b"")).map(|later| later.kind);
        for (expected, paths) in [
            (
                Git,
                ".husky/pre-commit .gitattributes .lefthook.yml .lintstagedrc.mjs a/pre-push x/HEAD",
            ),
            (
                Ci,
                ".github/workflows/ci.yml .forgejo/workflows/a.yml .gitlab-ci.yml CODEOWNERS",
            ),
            (Ci, "Jenkinsfile.release .github/dependabot.yml"),
            (
                Agents,
                "AGENTS.md sub/.claude/settings.json .github/hooks/a.json .windsurf/hooks.json",
            ),
            (
                Agents,
                ".gemini/settings.json .clinerules .clinerules/a.md opencode.json",
            ),
            (
                Editor,
                ".vscode/tasks.json .devcontainer.json .devcontainer/a.json .v\u{17f}code/a.json",
            ),
            (
                Lockfile,
                "Cargo.lock web/package-lock.json web/pnpm-lock.yaml go.sum",
            ),
            (
                Packages,
                "web/package.json Cargo.toml requirements-dev.txt requirements/test.txt",
            ),
            (Packages, ".pnp.cjs global.json"),
            (
                Build,
                "crates/a/build.rs Makefile .cargo/config.toml web/vite.config.ts web/a.config.mjs",
            ),
            (
                Build,
                "Dockerfile.dev docker-compose.prod.yml taskfile.yaml .bazelrc docs/conf.py",
            ),
            (Build, ".mocharc.cjs .prettierrc.js .rubocop.yml"),
            (
                Build,
                "vitest.workspace.ts jest.setup.js src/setupTests.ts e2e/auth.setup.mts tsconfig.json",
            ),
            (
                Build,
                "src/Shop.csproj src/Shop.csproj.user config/runtime.exs",
            ),
            (Script, "tools/run.ps1"),
            (
                Program,
                "sitecustomize.py lib/site.pth assets/desktop.ini .mocharc.yml",
            ),
            (Program, ".newtool/setup.json web/.newtool.toml"),
            (Program, "Procfile.dev infra/main.tf serverless.ts"),
        ] {
            for path in paths.split(' ') {
                assert_eq!(kind(path), Some(expected), "{path}");
            }
        }
        for path in [
            "src/main.rs",
            "README.md",
            "docs/build.md",
            "src/make.rs",
            "src/head.rs",
            "src/conf.py",
            "locales/en/global.json",
            "requirements/booking.md",
            "docs/serverless.md",
            "docs/test-setup.md",
            "src/setup.ts",
            "src/workspace.ts",
            "assets/.gitkeep",
            ".changeset/quiet-owls.md",
        ] {
            assert_eq!(kind(path), None, "{path}");
        }
    }

    #[test]
    fn a_script_counts_under_any_name_and_a_deleted_file_as_well() {
        let script = Some(&b"#!/bin/sh\n"[..]);
        let why = |path, start, agent| runs_later(path, start, agent).map(|later| later.why);
        let runs = "It is a script. Whatever calls it runs what it says now.";
        assert_eq!(why("tools/run", None, script).as_deref(), Some(runs));
        assert_eq!(why("tools/run", script, Some(b"")).as_deref(), Some(runs));
        let gone = "It was a script. Whatever called it finds nothing now.";
        assert_eq!(why("tools/run", script, None).as_deref(), Some(gone));
        assert!(
            why("lefthook.yml", Some(b"a"), None)
                .unwrap()
                .contains("A check may be missing")
        );
        assert_eq!(why("notes.md", Some(b"a"), None), None);
    }

    #[test]
    fn a_file_that_keeps_others_out_counts_when_it_can_let_some_in() {
        use RunsLaterKind::*;
        let kind = |path: &str, start: Option<&str>, agent: Option<&str>| {
            let [start, agent] = [start, agent].map(|text| text.map(str::as_bytes));
            runs_later(path, start, agent).map(|later| later.kind)
        };
        let rules = "# Mine\nsettings.json\n\n!kept.json\n*.log\n";
        for agent in [
            Some("!kept.json\n*.log\n"),
            Some("settings.json\n*.log\n!kept.json\n"),
            Some("settings.json\n!kept.json\n!mine.json\n*.log\n"),
            Some("# settings.json\n!kept.json\n*.log\n"),
            None,
        ] {
            for path in [".gitignore", "web/.dockerignore", ".cursorignore"] {
                assert_eq!(kind(path, Some(rules), agent), Some(Ignore), "{agent:?}");
            }
        }
        for agent in [
            "settings.json\n!kept.json\n*.log\n",
            "dist/\n# Mine\nsettings.json\n!kept.json\n*.tmp\n*.log\ntarget/\n",
        ] {
            assert_eq!(kind(".gitignore", Some(rules), Some(agent)), None);
            assert_eq!(
                kind(".gitleaksignore", Some(rules), Some(agent)),
                Some(Program)
            );
        }
        assert_eq!(kind("web/.gitignore", None, Some("dist/\n")), None);
        assert_eq!(
            kind("web/.gitignore", None, Some("!settings.json\n")),
            Some(Ignore)
        );
        assert_eq!(kind("web/.npmignore", None, Some("test/\n")), Some(Ignore));
        assert_eq!(kind(".gitignore", None, Some("dist/\n")), Some(Program));
    }
}
