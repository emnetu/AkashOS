# Live workspaces

Off by default. Only the person starting `akashd` can grant directories.
Use a trusted **embedded** surface and a numeric loopback `AKASH_ADDR`. A
development folder or a wildcard listener makes startup with grants fail.
`AKASH_PROJECT` grants one absolute path without a terminal. `AKASH_PROJECTS`
is a JSON array of up to 16 disjoint grants, for example:

```json
[{"path":"/projects/river","bridge":"/bridges/river"},{"path":"/projects/lake"}]
```

Keep projects separate from the data, key and sign-in volumes. Use dedicated
local directories, not home directories, system files or checkouts holding
secrets. Nothing identifies secrets embedded in ordinary source text.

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
| `open` | `project_id`, `size: {cols, rows}` | `TerminalSession` |
| `stream` | `session_id`, `after` (default 0) | `application/x-ndjson` |
| `input` | `session_id`, `input` (1-8192 UTF-8 bytes, no added newline) | 204 |
| `resize` | `session_id`, `size` (1-512 cells per axis) | 204 |
| `close` | `session_id` | 204 |

Unknown or expired ID: 410. No worker: 503, **never** a host shell.
Serialize input requests; do not retry ambiguous writes. `open` takes no
initial command. The service drains each PTY even with no listeners.
`stream` emits `resized` (including the initial size), `output`, `gap` or
`ended`, each with `seq`. Reconnect after the last processed sequence or
replay from zero. Base64-decode each `bytes_b64` as bytes and feed the result
to **one persistent** UTF-8/VT parser. Boundaries can split characters and
escape sequences. Reset both on a gap. Treat output as untrusted: no HTML,
automatic input, clipboard actions or link launches. Scrollback is not a
screen snapshot; after a gap a full-screen program may need to redraw.

The service supports 16 terminals and 32 stream readers. Each PTY keeps at
most 1,024 events and 256 KiB of encoded output in memory. Closing a stream
does not close its terminal. Closing the session or service drops the PTY
and its private lease. The worker reaps that shell and its descendants.

## Project files

The same POST guard applies to these routes. All take `project_id` and
`path`, a slash-separated path below the granted root. The editor operates on
the **actual project**, not the terminal's disposable workspace.

| Endpoint under `/api/live/` | Additional fields | Response |
|---|---|---|
| `list` | None; `path: ""` for root | Array of `{name, directory}` |
| `read` | None | `{text, revision}` |
| `save` | `text`, `revision` from `read` | Updated `{text, revision}` |
| `watch` | `revision` from `read` | Changed `{text, revision}`, or 204 after 20 s |

Long-poll while a file is open. Polling reads at one-second intervals; a
change to the bytes counts even if the timestamp and size stay the same.
A deleted file returns 404. A stale save returns 409: do not overwrite the
editor buffer on conflicts. Saves recheck the current bytes after flushing
the draft, then atomically replace the original. An external editor is not
locked out between the final check and the rename.

Only existing regular UTF-8 text files up to 256 KiB can be edited. No NULs,
absolute paths, traversal, links, private filenames, `.git`, alternate data
streams, or hidden paths except `.gitignore` and `.gitattributes`. Linux
also requires `openat2` without symlinks or mount crossings. Limit: 4,096
directory entries, three concurrent blocking jobs and eight file watches.

## Local repository

`POST /api/live/repository` with `{project_id}` returns `branch` (null for a
detached HEAD), `changes` (path, staged and unstaged states), `commits` (up
to ten first-parent IDs and subjects, newest first) and `partial`. Display
everything as text. If `partial` is true, some tracked files could not be
compared; do not label the checkout clean. No repository returns 404.

Only a local `.git` directory in the grant is used. Rust reads Git data via
the kernel, never runs Git, never discovers parents or follows a gitdir
pointer, and does not load config, hooks, alternates, remotes or accounts.
This supports SHA-1 loose and packed objects, normal v2-v4 indexes and
local ignore files. Working bytes are compared literally: no filters or
line-ending conversion. Renames appear as delete/add. Only editor-visible
untracked files are listed. No linked worktrees, split or sparse indexes,
submodule inspection, network requests, issues or pull requests.

One scan at a time. Limits: 16,384 entries each for the tree, index and
worktree, 4 MiB index, 64 packs, 32 MiB compressed objects and pack indexes,
32 MiB decoded objects (2 MiB each), and 64 MiB of working files (8 MiB each).
Over-limit metadata returns 413, malformed or unsupported data 422. Only
the integration test uses a Git executable, to make disposable checkouts.

## Linux worker

One isolated worker **per terminal-enabled project**, up to eight sessions
each. The regular scratch image has no shell, container-runtime access or
worker executable. The kernel opens a private Unix socket, checks the peer,
and identifies the granted directory by device and inode. A worker for a
different directory refuses. The worker creates a controlling Linux PTY,
starts a fixed interactive `/bin/sh`, and transfers only the PTY master with
`SCM_RIGHTS`. Resize uses `TIOCSWINSZ`. This needs Linux `openat2`, devpts
and `/proc/thread-self/children` in the supervisor, not in the shell.

The worker sees a **read-only** mount of the project. The unprivileged shell
does not. It sees the immutable BusyBox tools, `/dev/null`, `/dev/tty`, a
temporary home and `/work` on private tmpfs. At worker startup, an optional
`AKASH_WORKSPACE_FILES` JSON list selects exactly which reviewed, non-secret
relative text files to copy into `/work`. Default `[]`. At most 1,024 files,
256 KiB each, 16 MiB total. No `.git`, hidden secrets, links or binary files.
Sessions on the same worker share this scratch copy; changes there **do not
write back** and go away when the worker stops. Restart to refresh the copy.
Do not enter credentials or mount keys, sign-in state, a runtime socket,
the host home, or a writable checkout into the worker.

Example for a Linux Docker host. Use a fresh disposable `PROJECT` readable
by UIDs 65531 and 65532, and a separate empty absolute `BRIDGE` directory
owned by `0:65532` with mode `2750`. Both containers must see the same file
identities and UID mapping. Build from the repository root:

```sh
docker build -f crates/akash-live/Dockerfile -t akash-pty .
docker build -f crates/akash-live/Dockerfile --target smoke -t akash-pty-smoke .
docker run --rm --read-only --network none --cap-drop ALL \
  --cap-add SETUID --cap-add SETGID --cap-add SYS_CHROOT --cap-add KILL \
  --security-opt no-new-privileges --pids-limit 64 --cpus 0.5 --memory 128m \
  --mount "type=bind,src=$BRIDGE,dst=/bridge" \
  --mount "type=bind,src=$PROJECT,dst=/project,readonly,bind-recursive=disabled" \
  --device /dev/null:/jail/dev/null:rw --device /dev/tty:/jail/dev/tty:rw \
  --tmpfs /jail/work:rw,noexec,nosuid,nodev,uid=65531,gid=65531,mode=0700,size=32m \
  --tmpfs /jail/tmp:rw,noexec,nosuid,nodev,uid=65531,gid=65531,mode=0700,size=8m \
  akash-pty
```

In another terminal, once `pty.sock` exists, run the opt-in real-PTY HTTP
test. It checks controlling TTYs, isolation, initial and changed sizes, shell
state, output with nobody attached, reconnection and explicit termination.
Look for **one passed test**, not just a process exit code.

```sh
docker run --rm --read-only --network none --cap-drop ALL \
  --mount "type=bind,src=$BRIDGE,dst=/bridge,readonly" \
  --mount "type=bind,src=$PROJECT,dst=/project,readonly,bind-recursive=disabled" \
  --tmpfs /state:rw,noexec,nosuid,nodev,uid=65532,gid=65532,mode=0700,size=128m \
  akash-pty-smoke
```

For the product, keep its normal private volumes, mount the same project
at its grant path (writable for editor saves) and the bridge read-only.
On a Linux host use host networking **only for the service**, overriding
the product's wildcard address with `AKASH_ADDR=127.0.0.1:7777`. Never
give host networking to the worker. The caps and resource limits above
are deployment requirements, not properties supplied by a chroot.

The VM needs no Docker daemon. Machine can start the same static worker
inside a private mount, PID and empty network namespace per grant with the
same mounts, UID/GID split, capability drops and cgroup ceilings. Reuse
the guest's static BusyBox inside the read-only jail. Never run the worker
in the browser/service namespaces. Until that isolation is provisioned,
omit `bridge`. Budget one worker process per project, a supervisor and
shell per session, plus programs; the limits above are ceilings, not
measured idle use. Only BusyBox applets are included, not an agent CLI,
toolchain, remote access or provider sign-in.

For a bare, non-shipping browser harness, build `akashd` with
`AKASH_EMBED_SURFACE` set to the absolute `crates/akashd/lab/live` folder.
Unset `AKASH_SURFACE`. Open it through the normal launcher: `akashd window-ticket`
supplies the single-use ticket for `/#enter=<ticket>`. Do not log it or the
URL. The page clears the fragment before exchange, attaches only on request
and shows a plain text transcript, not a terminal emulator. This lab is
excluded from the product build context.
