# Working on AkashOS

Read `docs/ARCHITECTURE.md` first, then `crates/akash-proto`: it is the contract.

## Ownership
| Area | Paths |
| --- | --- |
| Core | `crates/akash-kernel`, `crates/akash-fs` except `seed/world` and `seed/media` |
| World | `crates/akash-fs/seed/world`, `crates/akash-fs/tests/world.rs` |
| Artwork | `crates/akash-fs/seed/media`, `design/artwork` |
| Agent | `crates/akash-cards`, and `crates/akash-agent` except the files below: providers, credentials, prompts |
| Understanding | `intent.rs`, `gather.rs`, `compose.rs` and their tests in `crates/akash-agent` |
| System | `crates/akashd`, `Dockerfile`, `akash`, `akash.ps1` |
| Machine | `vm/` |
| Design | The look: `crates/akash-surface/style`, and the rest of `design/` |
| Surface | `crates/akash-surface`: the frame of the world, except the folders below |
| Work | `world/work` in `crates/akash-surface`: code, differences, terminal, the person's own page |
| Crew | `world/agents` in `crates/akash-surface`: following, answering and reviewing agents |
| Answers | `world/answers*` in `crates/akash-surface`: the interface that appears when someone asks |
| Figures | `crates/akash-figures`: readings, scales and shapes for metric, chart and agenda cards. No styling. Also `world/system` in `crates/akash-surface`: settings, undo and history |
| Space | `crates/akash-space`, owned by the lead. Its own documentation says what it does |
| Checkpoints | `crates/akash-checkpoints`: earlier versions of project files. Core owns it |
| History | `history.rs` in `akash-fs` and `akash-proto`: undo and the bin. Figures owns it |
| Code | `files.rs`, `repository*` and search in `crates/akash-live`: finding, reading, editing and comparing files |
| Runs | `crates/akash-run`: agents that work on a copy of a project |
| Quality | `e2e/`, `docs/METRICS.md` |
| Safety | Reviews everything, owns nothing. Findings go to the lead |
| Lead | `crates/akash-proto`, root `Cargo.toml`, `README.md`, `docs/ARCHITECTURE.md`, merges to `main` |
Stay inside your paths. If you need a change elsewhere, ask the lead with the exact
change you want. Adding a dependency to the root `Cargo.toml` is fine.

## Build
Build output lives on D:, one folder per area. Set `CARGO_INCREMENTAL=0`: with this many
checkouts, incremental builds fill the disk.

```powershell
$env:CARGO_TARGET_DIR = 'D:\akash-build\target-<area>'   # one per area
$env:PATH = "D:\akash-build\tools;$env:PATH"             # trunk
cargo run -p akashd                                      # http://127.0.0.1:7777/#enter=<ticket>
cargo run -q -p akashd window-ticket                     # prints a ticket: works once, for a minute or two
cd crates\akash-surface; trunk build --release
```

Many agents share 24 threads and 32 GB of memory, so also set
`CARGO_BUILD_JOBS=4`.

Use your own port (`AKASH_ADDR`) and data folder (`AKASH_DATA`, `AKASH_KEYS`), so
two agents never share a store. Stop processes by PID, never by name.
Closing the shell that started `akashd` can leave it running on Windows. Before you trust a
restart or a measurement, check that the process on your port is new:
`Get-NetTCPConnection -LocalPort <port> -State Listen`.

## Rules
- Rust for everything that ships. Test and capture scripts under `e2e/` may use Node.
- Nothing above `akash-kernel` touches files, the clock or entropy directly.
- Never log, print or commit a credential. Never put one in a test fixture.
- Sample data is fictional. No real people, companies, addresses or artwork.
- Never present local output as a model's answer.
- Say what you observed. If something was not run, say it was not run.
- `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass before a commit.
- Small commits that each work. Commit on your own branch; the lead merges.
- A branch is ready when current `main` is merged into it and all checks pass. Whoever owns the
  branch resolves its conflicts.
- New contract types go into a file of your own in `crates/akash-proto/src`. The lead reviews them at the merge.
- What changes by itself (a terminal, a run, a reading) reaches the window over the one shared stream. Chrome allows six connections per address, so nothing else may hold one open.
- Do not leave work in `git stash`. All checkouts share it. Commit before you merge `main`.

## Sample world format
Files in `crates/akash-fs/seed/world/`, one per kind: `emails.json`, `metrics.json`,
`media.json`, `todos.json`, `files.json`, `notes.json`, `events.json`. Each is a list of
items shaped like `akash_proto::Item`, with three differences:
- A time field drops `_ms` and becomes local and relative: `"sent": { "day": -1, "time": "09:12" }`.
- A metric has `"daily"`, 90 numbers ending on day 0, in place of `points` and `step_ms`.
- Media leaves out `width`, `height` and `palette`. They are read from the image.

World writes these files. Core loads them.
