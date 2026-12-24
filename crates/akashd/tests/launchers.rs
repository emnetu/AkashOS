//! The start scripts, with stand-ins for Docker and the browser.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    thread::sleep,
    time::Duration,
};

const TICKET: &str = "abcDEF0123456789_-abcDEF0123456789_-abcdefg";

struct Outcome {
    said: String,
    /// What the browser was started with, if it was.
    browser: Option<String>,
}

/// A folder to work in, and what Docker says about its Linux.
type Folder<'a> = Option<(&'a Path, &'a str)>;

/// Starts AkashOS for a person whose files are in `home`, as if it already ran.
#[cfg(unix)]
fn start(tools: &Path, home: &Path, folder: Folder) -> Outcome {
    use std::os::unix::fs::PermissionsExt;

    const DOCKER: &str = r#"#!/bin/sh
case "$1 $2 $*" in
  "version --format "*) echo 29.10.2 ;;
  "info --format "*OperatingSystem*) echo Docker Desktop ;;
  "info --format "*) echo "16000000000 8 $LINUX" ;;
  "image inspect "*) echo same ;;
  "container inspect "*Labels*) ;;
  "container inspect "*) echo "true akashos same" ;;
  "port akashos "*) echo 127.0.0.1:7999 ;;
  "exec akashos "*) echo "$TICKET" ;;
esac
"#;
    const BROWSER: &str =
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >\"$OPENED.part\"\nmv \"$OPENED.part\" \"$OPENED\"\n";
    let stand_ins = [
        ("docker", DOCKER),
        ("curl", "#!/bin/sh\n"),
        ("google-chrome", BROWSER),
        ("open", BROWSER),
    ];
    for (name, script) in stand_ins {
        fs::write(tools.join(name), script).unwrap();
        fs::set_permissions(tools.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut command = Command::new("sh");
    command
        .arg("akash")
        .env("HOME", home)
        .env("DISPLAY", ":0")
        .env_remove("XDG_DATA_HOME");
    run(command, tools, folder)
}

/// Starts AkashOS for a person whose files are in `home`, as if it already ran.
#[cfg(windows)]
fn start(tools: &Path, home: &Path, folder: Folder) -> Outcome {
    const DOCKER: &str = "@echo off
if \"%1\"==\"version\" echo linux
if \"%1\"==\"info\" echo 16000000000 8 %LINUX%
if \"%1 %2\"==\"image inspect\" echo same
if \"%1 %2\"==\"port akashos\" echo 127.0.0.1:7999
if \"%1 %2\"==\"container inspect\" echo %* | findstr /C:Labels >nul || echo true akashos same
if \"%1 %2\"==\"exec akashos\" echo %TICKET%
exit /b 0
";
    // Functions come first in PowerShell, so no window appears.
    const DRIVER: &str = "function global:curl.exe { $global:LASTEXITCODE = 0 }
function global:Start-Process([string]$Program, [string[]]$ArgumentList) {
    [IO.File]::WriteAllLines($env:OPENED, [string[]](@($Program) + $ArgumentList))
}
& .\\akash.ps1 @args *>&1 | Out-String
";
    fs::write(tools.join("docker.cmd"), DOCKER.replace('\n', "\r\n")).unwrap();
    fs::write(tools.join("start.ps1"), DRIVER).unwrap();
    let mut command = Command::new("powershell");
    command
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(tools.join("start.ps1"))
        .env("LOCALAPPDATA", home);
    run(command, tools, folder)
}

fn run(mut command: Command, tools: &Path, folder: Folder) -> Outcome {
    let source = std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo names this folder");
    let opened = tools.join("opened");
    let mut path = tools.as_os_str().to_owned();
    path.push(if cfg!(windows) { ";" } else { ":" });
    path.push(std::env::var_os("PATH").unwrap_or_default());
    if let Some((folder, linux)) = folder {
        command
            .arg(folder)
            .env("AKASH_FOLDERS", "1")
            .env("LINUX", linux);
    }
    let output = command
        .current_dir(Path::new(&source).join("../.."))
        .env("PATH", path)
        .env("OPENED", &opened)
        .env("TICKET", TICKET)
        .env_remove("AKASH_NO_WINDOW")
        .env_remove("AKASH_PORT")
        .output()
        .unwrap();
    let said = [output.stdout, output.stderr]
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .concat();
    // The script doesn't wait for the browser.
    let mut patience = if said.contains("AkashOS is open") {
        100
    } else {
        1
    };
    while !opened.exists() && patience > 0 {
        patience -= 1;
        sleep(Duration::from_millis(100));
    }
    Outcome {
        said,
        browser: fs::read_to_string(opened).ok(),
    }
}

/// The file behind a `file://` address.
fn file(address: &str) -> PathBuf {
    let mut bytes = Vec::new();
    let mut rest = address
        .strip_prefix(if cfg!(windows) { "file:///" } else { "file://" })
        .unwrap()
        .bytes();
    while let Some(byte) = rest.next() {
        bytes.push(if byte == b'%' {
            let digits = [rest.next().unwrap(), rest.next().unwrap()];
            u8::from_str_radix(std::str::from_utf8(&digits).unwrap(), 16).unwrap()
        } else {
            byte
        });
    }
    PathBuf::from(String::from_utf8(bytes).unwrap())
}

#[test]
fn a_private_page_brings_the_ticket_to_the_browser() {
    let tools = tempfile::tempdir().unwrap();
    let home = tools.path().join("J\u{f6}rg's files #1");
    fs::create_dir(&home).unwrap();
    let outcome = start(tools.path(), &home, None);
    let browser = outcome
        .browser
        .unwrap_or_else(|| panic!("no window: {}", outcome.said));
    assert!(
        !browser.contains(TICKET),
        "other accounts can read this: {browser}"
    );
    assert!(!outcome.said.contains(TICKET), "{}", outcome.said);

    let address = browser.lines().find_map(|line| {
        line.strip_prefix("--app=")
            .or(line.strip_prefix("file://").map(|_| line))
    });
    let page = file(address.unwrap_or_else(|| panic!("no page: {browser}")));
    assert!(page.starts_with(&home), "{}", page.display());
    let written = fs::read_to_string(&page).unwrap();
    let to = written.split('"').nth(1).unwrap();
    assert!(to.starts_with("http://127.0.0.1:7999/"), "{to}");
    assert!(to.ends_with(&format!("#enter={TICKET}")), "{to}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&page).unwrap().permissions().mode() & 0o777,
            0o600
        );
        // One that others may read is replaced, not filled again.
        fs::set_permissions(&page, fs::Permissions::from_mode(0o644)).unwrap();
        start(tools.path(), &home, None);
        assert_eq!(
            fs::metadata(&page).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
fn no_window_opens_when_its_page_cannot_be_saved() {
    let tools = tempfile::tempdir().unwrap();
    let home = tools.path().join("a file, not a folder");
    fs::write(&home, "").unwrap();
    let outcome = start(tools.path(), &home, None);
    assert_eq!(outcome.browser, None);
    assert!(
        outcome.said.contains("it couldn't be saved"),
        "{}",
        outcome.said
    );
    assert!(!outcome.said.contains(TICKET), "{}", outcome.said);
}

#[test]
fn a_folder_needs_a_linux_that_can_keep_programs_in_it() {
    let tools = tempfile::tempdir().unwrap();
    let project = tools.path().join("project");
    let home = tools.path().join("home");
    fs::create_dir(&project).unwrap();
    fs::create_dir(&home).unwrap();
    for (linux, new_enough) in [
        ("2 4.18.0-553.el8.x86_64", false),
        ("2 5.5.19", false),
        ("1 5.15.167.4-microsoft-standard-WSL2", false),
        ("2 5.6.0", true),
        ("2 5.15.167.4-microsoft-standard-WSL2", true),
        ("2 10.1.0", true),
    ] {
        let said = start(tools.path(), &home, Some((&project, linux))).said;
        // A new one gets as far as the question, which nobody answers here.
        assert_eq!(said.contains("Nothing was changed."), new_enough, "{said}");
        let refused = said.contains("AkashOS needs Linux 5.6 or newer with cgroup v2");
        assert_eq!(refused, !new_enough, "{said}");
    }
}
