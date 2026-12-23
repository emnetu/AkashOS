//! Which files of a project probably hold a sign-in or a key, judged by their names.
//!
//! Real projects are full of ordinary code called `token.rs` or `password_test.go`. In a name like
//! that such a word says nothing by itself. Names that stand for secrets and for nothing else count
//! everywhere, whatever their ending.

use super::split;

/// What the path of a file says about it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Says {
    Ordinary,
    /// Such a word, where it usually means nothing. It counts if Git leaves the file out.
    Perhaps,
    Private,
}

/// Whether a file probably holds a sign-in or a key, by its name and the folders above it. The
/// person is asked before AkashOS opens it, and an agent never gets it.
///
/// [`ProjectReader::is_private`](super::ProjectReader::is_private) also knows what Git leaves out.
pub fn private_project_path(path: &str) -> bool {
    says(path) == Says::Private
}

/// Whether everything in a folder is private. A folder called `secrets` isn't: most of what lies
/// in one is code, so each of its files is judged by itself.
pub fn private_project_folder(path: &str) -> bool {
    folded(path).split('/').any(holds_secrets)
}

pub(super) fn says(path: &str) -> Says {
    let path = folded(path);
    let is_at = |place: &&str| {
        path.strip_suffix(place)
            .is_some_and(|above| above.is_empty() || above.ends_with('/'))
    };
    if path.split('/').any(holds_secrets) || SIGN_INS.iter().any(is_at) {
        return Says::Private;
    }
    let (above, name) = split(&path);
    if above.is_empty() && is_a_list(name) {
        return Says::Private;
    }
    let named = name_says(name);
    let mut said = above.split('/').map(folder_says).fold(named, Says::max);
    if is_code(name) || named != Says::Private && MANIFESTS.contains(&name) {
        said = said.min(Says::Perhaps);
    }
    // Type declarations hold no values, and Next.js writes a next-env.d.ts that Git leaves out.
    // Installed packages are published code, left out for their size.
    let installed = above.split('/').any(|folder| PACKAGES.contains(&folder));
    if said == Says::Perhaps && (installed || name.ends_with(".d.ts")) {
        return Says::Ordinary;
    }
    said
}

/// In lower case, without marks that nobody sees: some file systems take `.ſsh` for `.ssh`, and
/// some compare names without such marks.
pub(super) fn folded(path: &str) -> String {
    if path.is_ascii() {
        return path.to_ascii_lowercase();
    }
    path.chars()
        .filter(|c| !matches!(c, '\u{200c}'..='\u{200f}' | '\u{206a}'..='\u{206f}'))
        .flat_map(char::to_uppercase)
        .flat_map(char::to_lowercase)
        .collect()
}

/// A file or a folder. All names here are folded.
fn holds_secrets(name: &str) -> bool {
    let bare = name.trim_start_matches('.');
    name.starts_with(".env")
        || HOLDERS.contains(&name)
        || HOLDERS_WITHOUT_DOT.contains(&bare)
        || HOLDER_ENDINGS.iter().any(|ending| name.ends_with(ending))
        || KEYS.iter().any(|key| bare.starts_with(key)) && !name.ends_with(".pub") && !is_code(name)
}

/// At the top of a project, `passwords.md` is somebody's list. Anywhere else it's a page about them.
fn is_a_list(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, ending)| {
        matches!(ending, "md" | "markdown" | "rst" | "adoc" | "asciidoc")
            && matches!(
                stem.replace(APART, "").trim_end_matches('s'),
                "password" | "credential" | "secret" | "apikey" | "privatekey"
            )
    })
}

fn name_says(name: &str) -> Says {
    let joined = name.replace(['-', '_', ' '], "");
    let service_account = joined.contains("serviceaccount");
    if name.split(APART).any(|word| WORDS.contains(&word))
        || ["privatekey", "apikey"].iter().any(|word| joined.contains(word))
        || name.trim_start_matches('.') == "keys"
        // Google hands out its keys like this. A Helm chart has a serviceaccount.yaml.
        || service_account && name.ends_with(".json")
    {
        Says::Private
    } else if service_account {
        Says::Perhaps
    } else {
        Says::Ordinary
    }
}

fn folder_says(name: &str) -> Says {
    let name = name.trim_start_matches('.');
    let mut words = name.split(APART);
    let ends = [words.next(), words.next_back()];
    if matches!(name, "env" | "secret" | "credential" | "password" | "keys")
        || ends
            .iter()
            .any(|word| matches!(word, Some("secrets" | "credentials" | "passwords")))
    {
        return Says::Private;
    }
    // `user_api_keys`, `service-accounts-old`, but not `api-key-storage`.
    let spaced = name.replace(APART, " ");
    let is_the_keys = |word: &&str| {
        let mut found = spaced.match_indices(word);
        found.any(|(at, _)| {
            let rest = &spaced[at + word.len()..];
            matches!(rest, "" | "s") || rest.starts_with("s ")
        })
    };
    if KEY_FOLDERS.iter().any(is_the_keys) {
        return Says::Private;
    }
    match name {
        // Where design systems keep their colours and sizes.
        "token" | "tokens" => Says::Perhaps,
        _ => Says::Ordinary,
    }
}

fn is_code(name: &str) -> bool {
    let Some((stem, ending)) = name.trim_start_matches('.').rsplit_once('.') else {
        return false;
    };
    // `secrets.sh` only sets them. `rotate-secrets.sh` does something with them.
    let only_sets_them = || stem.split(APART).all(|word| WORDS.contains(&word));
    CODE.contains(&ending) || SHELL.contains(&ending) && !only_sets_them()
}

const APART: [char; 4] = ['.', '-', '_', ' '];

const WORDS: &[&str] = &[
    "env",
    "secret",
    "secrets",
    "credential",
    "credentials",
    "password",
    "passwords",
    "token",
    "tokens",
];

const KEY_FOLDERS: &[&str] = &[
    "private key",
    "privatekey",
    "api key",
    "apikey",
    "service account",
    "serviceaccount",
];

/// With a dot these belong to the person. A project's own `docker/` is ordinary.
const HOLDERS: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".kube",
    ".docker",
    ".pgpass",
    ".my.cnf",
    ".dockercfg",
    ".s3cfg",
    ".boto",
    ".vault-pass",
    ".terraformrc",
];

const HOLDERS_WITHOUT_DOT: &[&str] = &[
    "netrc",
    "_netrc",
    "npmrc",
    "pypirc",
    "git-credentials",
    "gitconfig",
    "htpasswd",
];

const HOLDER_ENDINGS: &[&str] = &[
    ".key",
    ".pem",
    ".p8",
    ".p12",
    ".pkcs12",
    ".pfx",
    ".akv",
    ".kdbx",
    ".jks",
    ".jceks",
    ".keystore",
    ".ppk",
    ".gpg",
    ".ovpn",
    ".tfstate",
    ".tfstate.backup",
    ".tfvars",
    ".tfvars.json",
];

const KEYS: &[&str] = &["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];

/// Where a sign-in lies under an ordinary name.
const SIGN_INS: &[&str] = &[
    "docker/config.json",
    "kube/config",
    "tokens/storedcredential",
];

/// What a package needs wherever it lies.
const MANIFESTS: &[&str] = &[
    "cargo.toml",
    "package.json",
    "tsconfig.json",
    "go.mod",
    "go.sum",
    "pyproject.toml",
    "pom.xml",
    "composer.json",
    "cmakelists.txt",
    "makefile",
    "dockerfile",
    "build",
    "readme",
    ".gitignore",
    ".gitattributes",
    ".dockerignore",
];

const PACKAGES: &[&str] = &["node_modules", "site-packages", "vendor"];

const SHELL: &[&str] = &[
    "sh", "bash", "zsh", "fish", "ksh", "ps1", "psm1", "bat", "cmd",
];

/// Everything people write as source, documentation included.
const CODE: &[&str] = &[
    "rs", "go", "py", "pyi", "pyx", "ipynb", "rb", "rake", "erb", "haml", "slim", "php", "phtml",
    "java", "kt", "kts", "scala", "sc", "groovy", "gradle", "clj", "cljs", "cljc", "c", "h", "cc",
    "cpp", "cxx", "hh", "hpp", "hxx", "ino", "m", "mm", "swift", "cs", "fs", "fsi", "fsx", "vb",
    "cshtml", "razor", "vbhtml", "csproj", "fsproj", "vbproj", "sln", "zig", "nim", "cr", "d", "v",
    "sv", "vhd", "vhdl", "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "gjs", "gts", "vue",
    "svelte", "astro", "html", "htm", "xhtml", "css", "scss", "sass", "less", "styl", "svg", "hbs",
    "mustache", "ejs", "pug", "jade", "twig", "liquid", "njk", "jinja", "jinja2", "j2", "tmpl",
    "gotmpl", "jsp", "aspx", "ftl", "tt", "jelly", "dart", "ex", "exs", "eex", "heex", "leex",
    "erl", "hrl", "hs", "lhs", "ml", "mli", "elm", "purs", "lean", "lua", "luau", "pl", "pm", "t",
    "r", "rmd", "jl", "f90", "f95", "pas", "asm", "s", "sql", "psql", "plsql", "graphql", "gql",
    "proto", "thrift", "prisma", "avdl", "fbs", "capnp", "cue", "rego", "tf", "hcl2", "nix", "bzl",
    "bazel", "build", "cmake", "mk", "ninja", "sol", "vy", "move", "cairo", "gd", "wgsl", "glsl",
    "hlsl", "frag", "vert", "metal", "cu", "cl", "wat", "el", "lisp", "scm", "rkt", "vim",
    "coffee", "tcl", "awk", "sed", "md", "mdx", "markdown", "rst", "adoc", "asciidoc", "tex",
    "textile", "pod", "bats", "snap", "feature", "robot",
];
