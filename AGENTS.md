# Working on AkashOS

Read `docs/ARCHITECTURE.md` first, then `crates/akash-proto`: it is the contract.

## Ownership
| Area | Paths |
| --- | --- |
| Core | `crates/akash-kernel`, `crates/akash-fs` |
| Agent | `crates/akash-cards`, `crates/akash-agent` |
| System | `crates/akashd`, `Dockerfile`, `akash`, `akash.ps1`, `vm/` |
| Design | `crates/akash-surface`, `design/` |
| Quality | `e2e/`, `docs/METRICS.md` |
| Lead | `crates/akash-proto`, root `Cargo.toml`, `README.md`, `docs/ARCHITECTURE.md`, merges to `main` |

Stay inside your paths. If you need a change elsewhere, ask the lead with the exact
change you want. Adding a dependency to the root `Cargo.toml` is fine.

## Build
C: is nearly full, so build output lives on D:.

```powershell
$env:CARGO_TARGET_DIR = 'D:\akash-build\target-<area>'   # one per area
$env:PATH = "D:\akash-build\tools;$env:PATH"             # trunk
cargo run -p akashd                                      # http://127.0.0.1:7777
cd crates\akash-surface; trunk build --release
```

Use your own port (`AKASH_ADDR`) and data folder (`AKASH_DATA`, `AKASH_KEYS`), so
two agents never share a store. Stop processes by PID, never by name.

## Rules
- Rust for everything that ships. Test and capture scripts under `e2e/` may use Node.
- Nothing above `akash-kernel` touches files, the clock or entropy directly.
- Never log, print or commit a credential. Never put one in a test fixture.
- Sample data is fictional. No real people, companies, addresses or artwork.
- Never present local output as a model's answer.
- Say what you observed. If something was not run, say it was not run.
- `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass before a commit.
- Small commits that each work. Commit on your own branch; the lead merges.
