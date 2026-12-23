# AkashOS quality measurements

Run from the checkout root in PowerShell with Node 26. No browser download.
Use an integrated release executable and surface, not the contract-only scaffold.

```powershell
$env:CARGO_TARGET_DIR = 'D:\akash-build\target-quality'
$env:npm_config_cache = 'D:\akash-build\npm-quality'
$env:TEMP = $env:TMP = 'D:\akash-build'
npm ci --prefix e2e --no-audit --no-fund
npm test --prefix e2e
$exe = 'D:\akash-build\target-quality\release\akashd.exe'
node e2e\run.mjs score $exe
```

Each invocation creates a new directory under `D:\akash-build\quality` for
its report, data and keys. It starts only the named executable, bound to
`127.0.0.1:7805`, and stops that child by PID. Leave that port free. Runs
fail on protocol/infrastructure errors and return nonzero on missed gates.
Do not publish stores, provider exchanges or raw request logs.

## Request accuracy

`score` forces local composition on a freshly planted world. The public cases
are in `e2e\requests.mjs`; the oracle is `SAMPLE_WORLD.md` and `akash-proto`.
The independent held-out set is Quality-only: **share only aggregate pass
rates and failure categories**. Do not use those prompts to tune the agent.

Require the exact set of data card kinds and item ids **per kind**, allowing
reordering, multiple cards of one kind and additional item-free answer text.
A chart must contain metrics, an agenda events, and every item must be
hydrated with the right body kind. The Tokyo launch deck must also rank first
in the public glance probe. A notice, malformed stream, missing/duplicate
`Done` or wrong provenance is not a successful answer. This measures selection,
not summary quality, numeric rollups, visual quality or live provider behavior.
