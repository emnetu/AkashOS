# Live workspaces

Off by default. Only the person starting `akashd` can grant directories.
Use a trusted **embedded** surface. A development folder makes startup with
grants fail. The service's usual address policy applies: loopback on the
host or in a VM, and a loopback-published port in Docker.
`AKASH_PROJECT` grants one absolute path without a terminal. `AKASH_PROJECTS`
is a JSON array of up to 16 disjoint grants, for example:

```json
[{"path":"/projects/river","bridge":"/bridges/river"},{"path":"/projects/lake"}]
```

`AKASH_GIT_IGNORE` is the path of the person's own list of what Git leaves out
in every repository (`core.excludesFile`). No agent gets those files. A launcher
that uses a container asks Git for the list, mounts it read-only and names it
here, or sets the variable to an empty value if there is none. Without it a
container can't see the list, and AkashOS says so before an agent starts.
Outside a container AkashOS finds the list itself.

Before enabling a workspace the launcher must say once:

> Tools here can change every file in this folder and reach the internet and
> other programs on this computer, just like programs you run yourself.

Grant a dedicated local checkout, not a home directory or a parent of other
projects. A terminal can read and change **everything in its grant**, including
`.git`, hidden files and any sign-ins you placed there. The editor's file
filters do not apply to commands. Keep credentials, private state, runtime
sockets, hard links to ordinary outside files and nested mounts out of that folder.

Use the same launcher and ticket exchange as the rest of AkashOS. Every live
request needs the `X-Akash-Window` proof and a matching `Origin`, including
reads and stream reconnects. Never send either the ticket or the proof to
the workspace. Do not expose the service through a proxy.

`GET /api/boot` returns the current `live.projects` and `live.terminals`.
IDs are opaque, allocated with kernel randomness, stable through page reloads
and invalid after service restart. A pin references an ID; **never** use a
missing ID as a reason to open something. Show it as ended. No command,
program, project path or terminal bytes are part of a pin or a view plan.

## Terminal transport

Direct same-origin JSON POSTs only. No forwarded host, CORS or navigation.
Only a person's explicit action may start a shell or send input. Never feed
item text, model output, URL parameters, clipboard reads or terminal replies
back into this interface automatically.

| Endpoint under `/api/live/terminal/` | Request | Response |
|---|---|---|
| `open` | `project_id`, `size: {cols, rows}`, optional `without_checkpoint: true` | `TerminalSession` |
| `input` | `session_id`, `input` (1-8192 UTF-8 bytes, no added newline) | 204 |
| `resize` | `session_id`, `size` (1-512 cells per axis) | 204 |
| `close` | `session_id` | 204 |

Unknown or expired ID: 410. No worker: 503, **never** a host shell.
Serialize input requests; do not retry ambiguous writes. The worker stops
a stalled paste after three seconds. HTTP 408 reports `written`, `total`
(UTF-8 bytes) and a message. If the worker's reply is lost, HTTP 503 means
the count is **unknown**, not zero. Discard queued input, not the shell.
`open` takes no initial command. The service drains each PTY even with no
listeners.

A command can change or delete anything in its project, so the whole project is
saved before its first terminal opens, every ten minutes while one shows
something new, and once after each one closed. The first save of a large project
takes a while. `open` answers when it is done, and `{"checkpoints":true}` on the
stream says how far it is. If the project can't be saved, `open` answers 424.
`without_checkpoint: true` opens the terminal at once and saves meanwhile. Until
that is done there is no way back, so ask the person first.

Use **one `POST /api/stream` per window**, with
`{"terminals":[{"session_id":"...","after":0},...]}`. The response is
`application/x-ndjson`. Each terminal line has `source:"terminal"`, `session_id`,
`seq` and `type`. A stale ID gets `ended` (seq 0) without affecting its
neighbors. Cancel and replace the request when the visible set changes.
Pass each terminal's last processed `seq` as `after` independently. Other
sources add a field to `StreamRequest`, a variant to `StreamEvent` and a
boxed reader to `Sources` in `akashd`'s `api/subscribe.rs`.

Set `"machine": true` on that same request for `source:"machine"` lines.
Each has `current`, `workloads` and `why_slow`. Only the first can include
`history` (up to one hour of machine totals). Missing numbers are unknown,
not zero. An unsupported system sends `scope:"unavailable"` once and ends
only this source. Terminal readings cover the workspace container's session,
not the service container.

`type:"screen"` is a grid, **not terminal bytes**. `after:0` requests the
whole current screen. A lost cursor, a resize or switching to or from the
alternate screen also sends `full:true`. Clear the grid and scrollback on
`full`. Replace the numbered `rows`, append `scrollback` in order and keep
the last `scrollback_len` lines. The service can coalesce several frames:
sequence numbers need not be consecutive. A normal exit sends `type:"ended"`.

Rows and cursor use zero-based terminal cells. Each run has untrusted
`text`, a width in `cells` (not bytes or code points) and a `style`.
`fg`/`bg` are a palette index or `[r,g,b]`; absent means default. The rest
of each row is blank. Use `modes` to encode keys and explicit paste. Only
send mouse and focus events for the terminal itself, not the whole window.
Don't interpret text as markup, links, terminal codes or instructions.

Each terminal publishes output at most 30 times a second. Resize and exit
flush the latest screen immediately. An interrupted synchronized drawing
is shown on the fourth tick. A busy writer can wait on its pipe between
frames; input and resize still go through. Plain scrolling text can skip
lines only when they have passed both the screen and its scrollback.

One service-side VT parser per session answers cursor position, device
status and attributes, character dimensions, default colors and selected
mode queries at their position in the stream. It never forwards queries
to the window, reads a clipboard, sets a title or accepts a program's resize.
Only `input` and those bounded service replies can write to the PTY.

The service supports 16 terminals and 32 simultaneous terminal cursors.
Each terminal retains its current screen and up to 512 scrollback lines,
not a queue per reader. Closing a stream does not close a terminal. Closing
the session or service drops its lease and the worker reaps the shell and
its descendants.

## Project files

The same POST guard applies to these routes. All take `project_id` and
`path`, a slash-separated path below the granted root. The terminal, editor
and local repository all use the same files. There is no export or copy step.

| Endpoint under `/api/live/` | Additional fields | Response |
|---|---|---|
| `list` | None; `path: ""` for root | Array of `{name, directory, private, blocked, link, reason, size, changed}` |
| `read` | `allow_private` (default false) | `{text, revision}` |
| `save` | `text`, `revision` from `read`, optional `keep_final_newline` | Updated `{text, revision}` |
| `undo` | Current `revision` | Restored `{text, revision}` |
| `create` | Optional `text` or `directory: true` | New file, or 204 for a folder |
| `rename` | `to`, plus `revision` or `directory: true` | File with a new revision, or 204 |
| `delete` | `revision` or `directory: true`, optional `recursive: true` for folders | 204 |

Revisions are bound to the grant, path and bytes. No create or rename
replaces an existing entry. File mutations require editable text and its
current revision. All edits to private names require the same explicit
`allow_private: true` as `read`.

Deleting a file keeps its previous bytes. A folder must be empty unless the
person explicitly confirms deleting its contents (`recursive: true`).
That choice first keeps a sealed whole-project checkpoint. Links, blocked
names, private entries without consent, unverified or skipped contents,
more than 1,024 descendants or more than 16 MiB stop the operation. The
editor rechecks the tree after the checkpoint and removes only matching
files and empty folders. An outside writer can still interrupt deletion
partway through; inspect what remains before retrying. The checkpoint
stays available for project recovery. `undo` below is for saves.

Saves preserve the file's LF/CRLF style and execute bits. The editor saves
the final newline exactly as typed. Set `keep_final_newline: true` to retain
the original final-newline convention on a generated rewrite instead.
On 409 `{message, current: {text, revision}, proposed}` keep the editor
buffer and compare it to `current`; never retry automatically. Undo also
checks the current revision. Before a save or undo the previous bytes are
kept in a sealed project checkpoint. A failed checkpoint blocks the save.
Undo survives a restart: read again for the new grant's revision. Use
`Workspace::checkpoints()` to share the same store with other operations.

Saves recheck the current bytes and permissions after flushing
the draft, then atomically replace the original. An external editor is not
locked out between the final check and the rename.

Add `files: [{project_id, path, revision, allow_private?}]` to the **same**
`POST /api/stream` as terminals. One reader handles up to 32 open files per
window (eight windows). It compares bytes immediately and every half second,
deferring if all file workers are busy. Each `source: "file"` event has
`project_id`, `path` and `kind`: `changed` with a new `revision`, `missing`,
`unavailable` or `ended`. No text. Read on demand, never replace unsaved
edits automatically. Recreating a missing file also emits `changed`.

`size` counts bytes. `changed` includes staged, unstaged and untracked changes,
also below a folder; null means unknown, **not** clean. Decorations yield to
an active repository request and skip scans over 1,024 entries.
Names, including dotfiles, are untrusted display text. Do not turn them into
markup or commands. `blocked` entries (including `.git` and unsupported names)
cannot be opened. No absolute paths, traversal, links or alternate data
streams. Linux also requires `openat2` without symlinks or mount crossings.
Limit: 32,768 names or 2 MiB of names per directory. A regular file over
256 KiB returns 413; binary (NUL) and non-UTF-8 data return distinct 422s.

Names that stand for secrets, such as `.env.example`, `id_rsa`, `*.pem`,
`credentials.json` or anything below `.ssh`, require an explicit choice **for
that path**. Source code is not private because of its name: `src/token.rs`
opens like any other file, also in a folder called `secrets`. If Git is told
to leave such a file out, `read` and a comparison with the working copy ask
as well. Saving, watching and moving a file go by its name alone, so whoever
has it open when it is added to `.gitignore` loses nothing. What is private
here never reaches an agent, and no editor action sends files to a model. A
name is a hint, not proof that a file contains no secrets.

## Find

`POST /api/live/search` with `{project_id, kind, query, case_sensitive?,
include_ignored?}`. Both switches default to false. `name` matches basenames
and path fragments, allowing a missing or wrong letter or transposition.
Sort by descending `score` across pages; `positions` are zero-based Unicode
scalar offsets in the full path. `text` is literal, `regex` is a
Rust regex, both line by line. `line` and `column` are one-based Unicode
scalar positions. `length` is the full match; `highlight` is a zero-based,
half-open scalar range inside the clipped `snippet`. Only names, never
contents, are searched for private files. No descent into Git metadata or
folders such as `.ssh`, where everything is private. Default ignores include
nested `.gitignore` and the local repository's `info/exclude`. If a rule file
exceeds 64 KiB or a `.gitignore` exceeds the remaining rules budget, search,
status and comparisons continue without that file's rules and report `partial`.
Other rules still apply.

Responses have `{matches, partial, cursor}`. Append pages with
`POST /api/live/search/more {project_id, cursor}` until the cursor is null,
even if a page is empty. No connection stays open. A newer search cancels
the old scan for that grant (409); each cursor is good once. Work yields at
file boundaries after 35 ms (15 ms with hits) or 64 hits. Limits: two search workers, 256
query bytes, 512 hits, 100,000 entries, 128 MiB of editable files, 1 MiB
of ignore rules. `partial` means a limit or inaccessible entry prevented a
complete search, not that another page is available.

## Local repository

Repository status, comparisons, history and branch lists take turns. A request
waits up to two seconds for the current scan without taking a file worker.
If its turn does not come or no worker is free, it returns 429.

For two texts outside a repository, use
`akash_diff::diff_text(before, after) -> Result<Vec<akash_proto::DiffHunk>>`.
`akash-diff` builds for WebAssembly without the service or kernel.
`akash_live::diff_text` keeps the same result with the workspace error type.
Each hunk has three lines of context per side. `old_line` and `new_line`
are one-based; `changed` marks half-open Unicode scalar ranges within a
line's `text`. `ending` records `lf`, `cr_lf` or `none` separately. Limits:
2 MiB and 65,536 lines on either side, and 16,384 output lines and spans
combined for previews. Above 16,384 word tokens in a replacement pair,
both lines still appear in full, with `words_omitted: true` and no spans.
Absent `words_omitted` means false.

`POST /api/live/diff` takes `{project_id, path?, comparison, allow_private?}`.
`comparison.kind` selects `unstaged` (index to working copy), `staged`
(HEAD to index), `working` (HEAD to working copy), or `commits` with
`from` and `to` (full local commit IDs). No path means the whole project.
Private content requires an exact path and `allow_private: true`.

Each of `files` has `path`, `old_path` for moves, `kind`, executable flags,
`hunks` in the format above and an optional `issue`. The comparison pairs
identical moves by object ID. For at most eight unmatched additions and
eight deletions it also compares word sequences in short text files.
For working files, `kind: "line_endings"` with no hunks means only LF/CRLF
differs. This is a complete comparison, not an `issue`. A missing final
newline is a real edit. Context lines retain the working file's endings.
`partial` comes with `reasons`: do not present omitted lines as unchanged.
The whole-project preview caps hunks at 64 files and about 1 MiB in total;
request a path separately for `file_required`. At most 4,096 changed paths.
An explicit path uses `akash_diff::diff_file`, allowing 40,000 output lines
(a complete replacement of 20,000 lines) and 80,000 spans. A pair whose
marks would exceed the remaining span budget also sets `words_omitted`.

`POST /api/live/repository` with `{project_id}` returns `branch` (null for a
detached HEAD), `changes` (path, staged and unstaged states), `commits` (up
to ten first-parent IDs and subjects, newest first), `skipped` and `partial`.
Display everything as text. No repository returns 404.

Both status and `diff` report how many working files Git was told to leave
out (`assume-unchanged` or `skip-worktree`) as `skipped`, zero if absent.
The count respects a requested path. Staged changes remain visible; comparisons
between stored versions skip nothing. If `skipped` is nonzero or `partial`
is true, do not label the checkout clean.

`POST /api/live/branches {project_id}` lists up to 4,096 local `branches`
as `{name, id}`, plus `current` (null if detached). A new, unborn branch
has a name but not yet a commit. Loose heads take priority over packed refs.

`POST /api/live/history {project_id, start?, path?, line?, allow_private?}`
walks first parents, newest first. `start` is an inclusive full commit ID,
default HEAD. Add a path for file history, and a one-based line for just
the edits to that line. Private paths require the same consent as `read`.
Without `start`, a line number refers to the working file; `uncommitted`
flags a local edit. With `start`, it refers to that commit. History follows
renames as in `diff`, maps unchanged lines across insertions and pairs
replacements by position. It stops at an addition without an earlier line.

`commits` contain `id`, first `parent`, `author` (name only, up to 256
characters), `authored_ms` (Unix time), `message` (up to 1,024 characters)
and the historical `path` and `line` when requested. Each page scans at most
128 commits and returns up to 32. Pass the `start`, `path` and `line` from
`next` to continue, even after an empty page. `shallow` means earlier
history is missing locally, not that the boundary author wrote every line.

Rust reads Git data via the kernel, never runs Git, never discovers parents
or follows a host path in a gitdir pointer, and does not load config, hooks,
alternates, remotes or accounts. A local `.git` directory needs no setup.
For a linked worktree or separately granted submodule the launcher can add
`"git_dir":"/git"` to its `AKASH_PROJECTS` entry. This is a separate,
read-only grant of the common Git directory, never an editor or worker
mount. The launcher must verify the checkout, get consent and mount that
folder read-only. Only `worktrees/<name>` from the end of a `.git` file can
select the linked HEAD and index inside the grant. Without it repository
calls explain the missing grant (422); ordinary editing and search still work.

This supports SHA-1 loose and packed objects, normal v2-v4 indexes and
local ignore files. For `git clone --local` the kernel permits shared
object files only after verifying the loose object ID or the pack and
v2 pack-index checksums against their names. Hard-linked working files,
refs and Git indexes are still refused.

Status, folder marks and working comparisons first compare exact bytes.
For UTF-8 text without NUL, a CRLF checkout matching an LF blob after
conversion also counts as clean. Without Git settings this cannot be
distinguished from manually converting LF to CRLF with `core.autocrlf=false`.
An exact match to a staged blob takes precedence. Working line history and
diffs match lines across LF/CRLF changes. Comparisons between stored Git
objects, binary data and editor revision checks remain byte-exact. No Git
filters run. The compact status reports both paths of a rename
as delete/add; `diff` pairs them. Only editor-visible
untracked files are listed. No split or sparse indexes, recursive submodule
inspection, network requests, issues or pull requests.

One scan at a time. Limits: 16,384 entries each for the tree, index and
worktree, 4 MiB index, 64 packs, 32 MiB compressed objects and pack indexes,
32 MiB decoded objects (2 MiB each), and 64 MiB of working files (8 MiB each).
Packed delta chains share a further 32 MiB work allowance per inspection.
Each resolution counts its base and instructions at their inflated sizes,
plus 32 KiB per delta, including repeated work. Reaching that limit makes
status and comparisons partial (`scan_limit`), not clean.
Over-limit metadata returns 413, malformed or unsupported data 422. Only
the test fixtures and commands explicitly run in the terminal use Git itself.

### Developer round

Build `akashd` with an embedded surface. The ignored loopback test uses
`AKASHD_EXE`, port 17812 (`AKASH_ROUND_PORT` overrides it) and a new data
and keys folder under the Cargo target. Git only prepares an independent
copy. No actual checkout is granted or modified.

```powershell
$env:AKASH_EMBED_SURFACE = (Resolve-Path 'crates\akashd\lab\live').Path
cargo build --release -p akashd
$env:AKASHD_EXE = Join-Path $env:CARGO_TARGET_DIR 'release\akashd.exe'
cargo test -p akash-live --test round -- --ignored --nocapture
```

It times the first matching name and word in the copy and a 20,000-file
fixture, edits a source file, checks both versions of a stale save and the
exact words in the Git diff, undoes the save, and observes six external
changes on a single stream. It also checks a linked worktree, a separately
granted submodule, and a folder with hostile names, links, oversized and
non-text files.

## Linux worker

Build the optional Debian image only when a person enables a workspace.
The normal scratch image still has no shell, Docker access or worker binary.
Each terminal-enabled project gets **its own worker, network, home and socket volume**.
Up to 16 terminals in one project share its files, processes and home.
Bash starts in `/work` with a clean environment. Its `~/.bashrc` and
`~/.bash_history` live in `/home/workspace`, not the checkout or the
person's home. By default Bash appends history at each prompt so concurrent
shells keep their commands even after **End session**. A leading space
keeps a command out of history. The project's `.bashrc` can change these
defaults. Git trusts `/work` in this image only. A C and C++ compiler with
make, pkg-config and OpenSSL's headers, Node with npm, Python 3 with venv,
Git, ripgrep, jq, curl, Vim, less, htop and the SSH client are installed.
Everything else goes into the home: rustup works as it is, `npm install -g`
puts programs into `~/.local/bin`, and `~/.cargo/bin` is on the path too.
Everybody gets the same image; one of a person's own is for later.
When the programs in a project together reach their memory or process limit,
its terminals say so before the next prompt (`limits.bash`).
Keep the home private to this project:
tools and their own sign-ins survive container replacement. Never copy in
the person's home, keys, agent socket or tokens.

Use a fresh, ordinary user-defined Docker bridge for each worker. It has
normal outbound DNS and TCP (including SSH), no required proxy and **no
published ports**. The launcher must keep `akashd` and other containers
off that network; only the launcher can check membership and port mappings.
Reaching the host, including the AkashOS page and health check, is expected.
The window proof, not network isolation, protects the data APIs.

The service connects to `pty.sock` on its **read-only** bridge mount. The
peers check Linux credentials and require separate PID namespaces. The
worker matches the project device and inode before starting Bash on a
controlling PTY. The worker keeps the master. The service passes **only
the write ends** of two new pipes to the worker (`SCM_RIGHTS`): terminal
output and fixed-size usage reports. The service assigns the session ID.
It never receives a file descriptor or shares its own read flags. The socket
serves as a lease, carrying input and resize requests and their replies.
The worker acknowledges only bytes the PTY accepted, not bytes buffered
by the socket. Resize uses `TIOCSWINSZ`. Rebuild both images together:
protocol v3 does not accept earlier handoffs.

Use Linux with cgroup v2, devpts, `openat2` and `/proc/thread-self/children`.
The worker must be PID 1, with a read-only root, one virtual network link,
no capabilities and finite memory and process limits. Never use `--init`,
`--privileged`, shared PID or host networking, a Docker socket, extra mounts,
`--volumes-from` or `akashd`'s environment. The only shared storage is the
granted project and its socket volume. No service data, keys or scratch
volume goes to the worker. Where these protections aren't available, omit
`bridge` for a files-only grant. Do not run the worker directly on a host.

### Docker check

Build with Docker BuildKit from the repository root. The worker reuses
its release build when only other crates' source changes. The smoke and
lab images share a separate debug cache and don't build the release worker.

Use **fresh, disposable** names for this network
and these volumes. Never use a person's project or home for the test.
Start the worker first: Docker initializes the volumes from the image with
the required ownership. The smoke image contains tests, not the product.

```sh
docker build -f crates/akash-live/Dockerfile --target worker -t akash-pty .
docker build -f crates/akash-live/Dockerfile --target smoke -t akash-pty-smoke .
docker network create --driver bridge live-check-net
docker run -d --name live-check --read-only --network live-check-net --cap-drop ALL \
  --security-opt no-new-privileges --pids-limit 2048 --cpus 2 --memory 1g --memory-swap 1g \
  --mount type=volume,src=live-check-bridge,dst=/bridge \
  --mount type=volume,src=live-check-home,dst=/home/workspace \
  --mount type=volume,src=live-check-project,dst=/work \
  --tmpfs /tmp:rw,exec,nosuid,nodev,mode=1777,size=512m \
  akash-pty
docker exec live-check test -S /bridge/pty.sock
docker network inspect -f '{{len .Containers}}' live-check-net
docker port live-check
```

Wait for `test -S` to succeed. Expect one container and no port mappings.
The test service runs on a different network. It opens the same project
and gets the socket volume read-only.

```sh
docker run --rm --read-only --cap-drop ALL \
  --security-opt no-new-privileges \
  --mount type=volume,src=live-check-bridge,dst=/bridge,readonly \
  --mount type=volume,src=live-check-project,dst=/project \
  --tmpfs /state:rw,noexec,nosuid,nodev,uid=65532,gid=65532,mode=0700,size=128m \
  akash-pty-smoke
```

Require **one passed test**, not just exit code zero. It exchanges a ticket,
starts Bash through the real router, checks isolation, `git status`, editor
filters, bidirectional edits and styled terminal output. It checks that a
new shell reads the project's `.bashrc` and the preceding shell's commands
even after closing its lease instead of typing `exit`. It opens 12 shells
on one window stream and requires a launcher answer in under 100 ms. It leaves Vim
with an unsaved edit, htop and `python3 -m http.server` running, disconnects
every reader, resizes, boots again and reattaches. It then saves from Vim,
stops htop, suspends and resumes Python, reads the edit over workspace
loopback and interrupts the server. It checks replay after 100,000 lines,
close and child cleanup. Finally it runs `ssh -T git@github.com` with no
identity or agent. An SSH `Permission denied (publickey)` is success; a
network timeout is not. This requires outgoing DNS and TCP port 22.

Recreate the worker with the same home and project volumes and a new bridge:
`cat /work/shared.txt` should say `done` and `cat /home/workspace/smoke`
should say `kept`. Remove only these test containers, volumes and the
test network afterwards.

Repeat with one protection missing at a time: drop `--read-only`,
`--security-opt`, `--pids-limit` or both memory limits, disconnect the network,
add a capability, omit a required mount, mount `/work` read-only or add an
unrelated empty mount at `/keys`. The worker must exit before accepting a
lease. A writable bridge in the service must fail startup. Wiring a different
project to the same bridge must fail `open`, never open the wrong project.

### A folder on Linux

Use the owner's numbers, not broader permissions. Root-owned folders,
group 0, rootless Docker and Docker user remapping are not supported yet.
The launcher checks this **before** starting either container. It assigns
only AkashOS's private data and key volumes to the owner and mounts its
private scratch directory with the same numbers. Never `chown` or `chmod`
the grant. Each project has a private home (0700) and a fresh bridge
(0750), owned by the worker and its group. Do not share a PID namespace.

Repeat the Docker check with a fresh, empty 0755 folder belonging to a
regular user. Use fresh volumes and a separate network as above. Build
the worker with the folder's owner and group; the image gives that user
a `workspace` passwd entry for Bash, Git and SSH.

```sh
uid=$(stat -c %u "$PROJECT")
gid=$(stat -c %g "$PROJECT")
docker build -f crates/akash-live/Dockerfile --target worker \
  --build-arg WORKSPACE_UID="$uid" --build-arg WORKSPACE_GID="$gid" -t akash-pty .
```

Add these arguments to **both** `docker run` commands:

```sh
--user "$uid:$gid" --env "AKASH_SERVICE_UID=$uid" --env "AKASH_WORKER_UID=$uid" \
  --env "AKASH_WORKSPACE_GID=$gid"
```

Replace the project volume in both commands with
`--mount "type=bind,src=$PROJECT,dst=...,bind-recursive=disabled"` using the
same absolute host path, at `/work` in the worker and `/project` in the
test service. Use `uid=$uid,gid=$gid` for `/state`. Check `stat -c '%u:%g %a'`
on the host: the folder is still 0755 and new files, including the editor
save, belong to its owner. A wrong owner, image user, group or passwd entry
must fail before use. No launcher settings are inherited by Bash.

Docker Desktop can report a synthetic folder owner. Its defaults, also
used by the disposable volume check, are service UID 65532, worker UID
65531 and shared GID 65532. Both users need read and write access. In
either configuration the socket peers must have the expected user and
group **and** be invisible in each other's PID namespace.

### Browser lab

For a manual window reload, keep the disposable worker above and use this
test service **instead of** the smoke container. Only this target embeds
the lab page and its plain-text renderer. There is no terminal parser in
the page, CDN or project-supplied script. Use an available loopback port for the lab service;
the worker still has no published port.

```sh
docker build -f crates/akash-live/Dockerfile --target lab \
  --build-context live-page=crates/akashd/lab/live -t akash-pty-lab .
docker run -d --name live-window --read-only --cap-drop ALL \
  --security-opt no-new-privileges -p 127.0.0.1:17777:7777 \
  --mount type=volume,src=live-check-bridge,dst=/bridge,readonly \
  --mount type=volume,src=live-check-project,dst=/project \
  --tmpfs /state:rw,noexec,nosuid,nodev,uid=65532,gid=65532,mode=0700,size=128m \
  akash-pty-lab
```

Capture `docker exec live-window /akashd window-ticket` in the launcher
and open `http://127.0.0.1:17777/#enter=<ticket>`. Do not print or log the
ticket or URL. The page removes the fragment before exchange. Start a shell,
accept the warning once and run `git status`. In separate sessions start
Vim with an unsaved edit, htop and `python3 -m http.server 8000 --bind 127.0.0.1`.
Resize, detach, reload and explicitly **Attach** to each original ID. Check
the edit, live counters, `Ctrl+Z`, `fg`, `Ctrl+C` and `q`. Use `curl` inside
the workspace to check the server, not the browser. Reloading or switching
sessions never creates a new shell. **Attach** keeps earlier sessions on
the same subscription while displaying the selected one. **Detach** stops
following that session; only **End session** closes it.
