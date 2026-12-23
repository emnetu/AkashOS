# AkashOS quality measurements

Run from the checkout root in PowerShell with Node 26. No browser download.
Use an integrated release executable and surface, not the contract-only scaffold.

```powershell
$env:CARGO_TARGET_DIR = 'D:\akash-build\target-quality'
$env:npm_config_cache = 'D:\akash-build\npm-quality'
$env:TEMP = $env:TMP = 'D:\akash-build'
npm ci --prefix e2e --no-audit --no-fund
npm test --prefix e2e
node e2e\run.mjs proof
$exe = 'D:\akash-build\target-quality\release\akashd.exe'
node e2e\run.mjs score $exe
```

Each invocation creates a new directory under `D:\akash-build\quality` for
its report, data and keys. Service runs start only the named executable, bound to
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

## Capture acceptance

`proof` needs only Chrome, ffmpeg and ffprobe. It records `e2e\motion.html`,
**not the product**, at native speed and with Chrome's renderer CPU slowed
4x. This is a CPU sensitivity check, not a laptop GPU simulation. Both use
the installed headless Chrome at 1920x1080, device scale 1. The WebGL2 context
and browser compositor must both report an NVIDIA RTX 3070, not a software
renderer. The report includes the renderer strings and GPU feature status.

The recorder takes every live CDP screencast frame, immediately acknowledges
it, and records its timestamp before encoding off-line. No screenshot loop,
virtual time, resampling, interpolation, extended holds or speed changes.
Require one source frame per 60 Hz slot: no gaps of 1.5 slots or more (also at
the edges), intervals under half a slot, drift of half a slot, or adjacent
identical JPEGs. An idle page that stops submitting frames can fail this
conservative check. Never fill in or silently trim a failed take.

Only then encode H.264 4:2:0 MP4 with passthrough timing. Check dimensions,
rate, duration, every presentation timestamp, frame count and adjacent decoded
hashes. Stills are the original JPEGs from the same take. `source.json` retains
raw frame times; only a passing candidate is renamed. Exact hashes cannot
identify all near-duplicates. The proof additionally decodes a 16-bit visible
counter on **each** movie frame and checks consecutive draw ids and their
browser animation times across a fixed four-second interval after warmup.
The product gets no test pattern. This proves the recording path can sustain
60 fps on that scene, not that any other scene or machine will.
