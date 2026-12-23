# AkashOS quality measurements

Run from the checkout root in PowerShell with Node 26. No browser download.
`score`, `learn`, `daily` and `lookup` use only the service; they need no compiled surface.
`npm test --prefix e2e` runs the isolated tests in `e2e\test`. The day runner's
browser checks (`node --test e2e\world\day.test.mjs`) need Chrome. The rest of
`e2e\world` needs its own live service and store.

```powershell
$env:CARGO_TARGET_DIR = 'D:\akash-build\target-quality'
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_INCREMENTAL = '0'
$env:npm_config_cache = 'D:\akash-build\npm-quality'
$env:TEMP = $env:TMP = 'D:\akash-build'
npm ci --prefix e2e --no-audit --no-fund
npm test --prefix e2e
New-Item -ItemType Directory -Force 'D:\akash-build\quality' | Out-Null
$exe = 'D:\akash-build\quality\akashd-release.exe'
cargo build --locked --release -p akashd
Copy-Item "$env:CARGO_TARGET_DIR\release\akashd.exe" $exe
node e2e\run.mjs score $exe
node e2e\run.mjs lookup $exe

# Build the surface at the same revision as the service.
$env:PATH = "D:\akash-build\tools;$env:PATH"
$env:AKASH_SURFACE = 'D:\akash-build\quality\surface'
Push-Location crates\akash-surface
trunk build --release --locked --dist $env:AKASH_SURFACE
Pop-Location
node e2e\run.mjs proof
node e2e\run.mjs measure $exe
node e2e\run.mjs persistence $exe
node e2e\run.mjs demo $exe

# Separate test build for hostile (see below for the embedded step 12 build).
$testExe = 'D:\akash-build\quality\akashd-hooks.exe'
cargo build --locked --release -p akashd --features test-hooks
Copy-Item "$env:CARGO_TARGET_DIR\release\akashd.exe" $testExe
node e2e\run.mjs hostile $testExe
```

Each invocation creates a new directory under `D:\akash-build\quality` for
its report, data and keys. Service runs start only the named executable, bound to
`127.0.0.1:7805`, and stop that child by PID. Leave that port free. The runner
waits for the public `/api/health` and verifies the listening PID with
`Get-NetTCPConnection` before requesting a ticket, including after a restart.
Each startup check has a 30-second limit.

Use a ticket-aware service and matching surface (`b5b3042` or later).
`enterWindow` gets a fresh single-use ticket from the named executable's
`window-ticket` command with that run's `AKASH_KEYS`. The runner exchanges
its ticket at `POST /api/enter` and sends `X-Akash-Window` on protected API
calls. Each new page gets its own ticket in `/#enter=...`; the surface
exchanges it and clears the fragment. Keep tickets, proofs and protocol
debug logs out of reports. The standalone `proof` animation needs no service.

`score`, `learn`, `daily`, `lookup`, `measure`, `measure-next`, `persistence`, `demo` and `day`
require a shipping build: the test item route must return 404. Only `hostile`
and the separate step 12 service use `test-hooks`. Runs fail on protocol
or infrastructure errors and return nonzero on missed gates.
Do not publish stores, provider exchanges or raw request logs.

`measure`, `measure-next`, `persistence` and `demo` also write `load.json`. One `nvidia-smi`
process samples GPU 0 (the RTX 3070) every 500 ms; CPU usage is the busy share
of elapsed OS CPU ticks across all logical cores. Free physical memory is
sampled in bytes at the same time. These are system-wide readings, not
attributions to Chrome. The report includes samples before Chrome launches,
during its lifetime and after exit. Match Unix millisecond timestamps to trial
or recording intervals. Repeat contested runs in full rather than removing
individual bad frames or substituting the best trial.

## Developer day

After a merge, point `day` at a **shipping executable with its surface embedded**
(`AKASH_EMBED_SURFACE` set to the finished surface directory at build time).
Live projects cannot use an external `AKASH_SURFACE` directory.

```powershell
node e2e\run.mjs day 'D:\akash-build\target-main\release\akashd.exe'
```

For **step 12** as well, supply a second executable built at the same
revision with the matching embedded surface and `--features test-hooks`:

```powershell
node e2e\run.mjs day $shippingExe --project-agent $testHooksExe
```

Only this second invocation gets `AKASH_TEST_PROJECT_AGENT=1`. It runs
in a separate store and browser, with a fresh copy of the same commit.
It must identify only the local Copilot stand-in, without an account.
The report records the two hashes separately. Without `--project-agent`
the shipping run covers steps 1–11 only, not a connected answer.

Run the whole Windows day three times, in order: **1440 x 900 dark**,
**1920 x 1080 light**, **3440 x 1440 dark**. Each size gets a fresh Chrome
window on `#next`, not `#next/fixture`, using that system colour preference,
and its own results directory. These are native-size pictures, not resizes.
The runner copies the executable, shallow-clones local `main` without hard
links (using `git clone --revision`), removes the remote and
calls the clean branch `day`. Later sizes use the first copy's exact commit
and must match the first executable's SHA-256. Only the copy is granted. The
clone, executable, keys and store are removed after the run. Keep `day.html`,
the PNGs and `report.json` together. The revision identifies the project copy;
the SHA-256 identifies the executable, not a claim about its source revision.

Steps 1–4 check the place against repository status, compare file and word
searches with Git, then edit a real line. A clean project's overview can
say **All committed on day** in its own **What changed** region. Require
the full standing when opened. Check the text itself: controls can occupy
the rest of that row. Keep the `file ` and `find `
prefixes supplied by the named controls. Wait for the expected line count
and any partial-scan warning before reading the matches on every page.
Use **Next** in the matches, not **Next file** in the editor.
The runner plays the other writer while a second edit is
unsaved. The window must warn without dropping the draft, the competing
version must survive on disk, and the comparison must show the original
and replacement lines with their respective numbers and minus/plus signs.
Scroll to photograph any clipped ends. Without an editor, a separate
service check requires a stale save to return both versions and HTTP 409.

On Windows, step 5 checks **the explanation**, not a working shell. The
window has to say why the terminal is unavailable. The unbridged project
must refuse a terminal with the specific HTTP 503 message and leave no
session. No command is sent. System checks typing, a full-screen program
and reattachment on reload in Docker; this day does not claim those results.

Step 6 adds `day-preview.html` to the disposable copy. A loopback server on
an ephemeral port serves just that file, with a one-second refresh and no
cache. Use **Show a page** when offered, **Local address or port**
and **Open page**, or ask `open page`
with the port. Once the camera stops, the heading on the real page and
its full source line in the named editor must be in sight side by side
both before and after the edit. An empty edge of the editor does not count.
If a refresh interrupts the heading check, recheck that same heading once
without repeating the edit. The project service must read back the new
source. A link, a screenshot or a saved file alone does not count.

Step 7 starts **practice only**, not a provider. Pick **Start a practice
agent** in Ask even if a different suggestion is selected, then enter
the task and start it. The reply must be read and used. Open the review
from its receipt, the visible flag or the project,
never from a control outside the camera. Enter on **each** sentence row
must focus its lines without deciding anything. Read and photograph both
changes, including the ends of long lines. The warning and the unchecked
choice must name `practice-run.unmentioned.md`.

Use **Put in what you asked for**. Require `practice-run.md` **Put in**,
the extra file **Left out** and only the requested note on disk. Undo,
then **Review again** and explicitly include the extra file by name. Only
now may **Put it all into AkashOS-day** be available. Require both files
**Put in** this time. Check the actual file contents against the review
and **Taken out** for exactly the files removed by each undo. No practice
file may exist before either apply or after either undo. A summary
listing the files is not a review or a pass, even for the service. A picture
of a missing interaction is taken before a service-only check can change
the screen.

Step 8 takes place **during** step 7, once the practice agent visibly
starts. Switch back to the timetable by its file name when visible. Leave
an unsaved edit midway through a scrolled line, open the real question flag,
then press **Back to your line**. Check focus, the whole draft, selection and
both scroll offsets without touching the editor again. Count logical lines,
not wrapped rows, including text outside the viewport. The saved file must
not change, the same question must remain open and neither addition may have
reached the project. Step 7's elapsed time includes this interruption.

Step 9 asks for the opposite appearance, uses **Undo** (not **Undo save**
in the editor), then opens a sample note and reads its first line.
Use Delete on the note or ask to delete it. Use **Put it back** at the
note when it is in sight, otherwise the general **Undo**. Require the
recovery notice to name this note, not just any earlier "Undone". In
each settled picture, fail if a blank vertical band in sight takes more
than half a panel's height while another panel in the same column has
content outside the camera. Text, media and input areas count as occupied.
An explicit refusal must leave the note intact; it is not a successful
deletion. History must link each undo to the right change. The note
must really be gone, appear in the bin, and come back intact. The service
probe changes appearance directly; it does **not** prove the request was
understood. Step 10 asks why the computer is slow and looks for the actual
explanation from a dated reading, including when no cause is known. Neither
an editor showing the test code nor a search hit is a system explanation.

Step 11 starts with the project name in sight in its heading or **Where
you are**, leaves the document, restarts the same binary on the same store
and re-enters with new tickets. Check the new listener PID, a fresh grant
for the same place, its spot and viewpoint, the saved file, settings,
history, note and practice runs with their questions. The window must
return to the project and show its heading and current standing without picking the
project again. Check the whole sentence even when a button ends before
the final period. This does not assert that unsaved text survived a restart.
Press Esc and return to Everything. Reload the saved overview to clear
the project selection, ask **What needs a reply?** and reload with the
answer still open. Wait for the service to save each viewpoint. Check
that the service has no kept answers and the temporary answer disappears.
After every reload and Esc, at least one thing or place must be in sight
without moving the camera again. A breadcrumb, clock, Ask field or an
off-screen panel is not evidence of that.

Step 12 asks what hours the timetable shows even when nothing is planned.
Require the selected **Ask about AkashOS-day** offer and its read-only
effect. Enter must not start anything. Read the sharing notice, choose
**Ask Copilot** and require exactly one read-only run of the **local test
stand-in (no model)**. Check the visible answer (09:00 to 17:00), source
label, finding and quoted declaration against the actual `timetable.rs`.
Follow the citation to the visible line and caret. Esc must return to
the answer. Require one read of that file and no changes in the run,
review, saved file or Git copy. This tests the interface, not a model.

Only visible results reached by clicks and keys **and** confirmed by the
service count as **works**. A successful probe without a working window is
**service only**. A missing feature is **not built yet**; a broken response,
interaction or unadvertised shortcut as the only way forward **fails**.
Neither the sample studio nor the workspace lab counts as a project.
A dash means not run, not a zero-time success.

Times include the check and pictures; steps 1 and 12 include service and browser
startup. Service times measure just the probes. Exit 0 requires every step to
work through the interface, 1 signals a failure and 2 an incomplete day.

### Linux day in System's lab

Only after System hands over a freshly prepared lab, run
`node e2e\run.mjs day-lab <full-commit-of-the-day-copy>`. This uses System's
`D:\akash-build\scratch\day\ssh_config` and the forwarded window on port
7803. The runner does not prepare or reset the lab. It checks the ordinary
user, clean shallow clone without a remote, container binds, fresh store
and absence of accounts, terminals and runs before starting. It **edits
that disposable copy and restarts both containers**. The report identifies
the images. Emulated Linux is not a speed measurement.

Instead of a Windows refusal, type in the project terminal, open the real
timetable in `less`, reload, quit and check a shell variable. The window
and the service's current terminal rows must agree throughout, with the
same session and the alternate screen still active on reload. The preview
server runs beside AkashOS on the lab computer, forwarded to port 7807,
not inside the terminal container, which publishes no port.

## `#next`

```powershell
node e2e\run.mjs measure-next 'D:\akash-build\target-main\release\akashd.exe'
```

Use the same embedded shipping executable and disposable project as `day`.
The service stays up for ten fresh Chrome processes at native speed, then
ten at 4x renderer CPU slowdown. No GPU or service throttling. A separate
process samples for build tools every 250 ms, including during browser
startup and exit. Any overlap makes the **whole run** diagnostic only:
`builds.clean` and `pass` are false, and `builds` lists the tools and
number of affected samples. Never remove individual slow trials. A lost
monitor invalidates the measurement. Each trial in `report.json` retains
`minFreeBytes` from its own interval in `load.json`, alongside the
whole-series minimum.

| Reading | Start and end |
| --- | --- |
| First content | Navigation to `#next` through Chrome's first contentful paint. The single-use ticket has already been exchanged in the same tab. Navigate away, clear Chrome's cache and require a new Wasm transfer. This excludes launching Chrome, the service and ticket entry. |
| Open Ask | Ctrl+K (shown in Keys) to the first presented frame with the field focused and expanded and a visible nonempty option. The collapsed field is already on screen. |
| First words | Enter to the first presented, nonempty email item, alternating the reply digest and headcount questions from `measure`. Require the matching local `/api/ask` result. A project file or refusal is **not an answer**: `firstWordsMs` stays null, and the command exits nonzero. |
| Longest zoom frame | Only this part uses `#next/fixture`: **50 sample projects**, not 50 live grants. Count projects in both lists, excluding Desk. Press 1 to enter Harbor and 0 to return. Take the largest gap between presentations within either move, through the frame showing its settled state. Exclude the motionless pause between keys. |

`trace-{rate}x-{trial}-ask.json` and `-zoom.json` use the same Chrome
presentation feedback as the default window. Require Ask to be presented
before typing; the pause before typing is not part of either latency.
`firstGapMs` records the wait from a zoom key to the first presentation
separately. A missing motion marker, presentation or return to the overview
invalidates the trial.

### `c83d48a`, 2026-12-23 (diagnostic: builds overlapped)

Neither complete series was build-free. The first (`measure-next-cr3NmE`)
saw build tools in 591/591 checks, CPU p95 of 100% and only 3.23 GiB free at
the low point. Below is the **entire quieter repeat** (`measure-next-ATtpyv`,
07:17:46–07:20:04 local), not the fastest trials across both. Cargo, rustc,
Clippy or Trunk appeared in 496/496 checks. System reported its lab paused.
Host CPU p50/p95 was 17.0/24.5%, GPU 7/26%, minimum free memory 11.90 GiB.
Chrome 159.0.8154.113, RTX 3070, 1920 × 1080. Not an idle-machine baseline.

| Renderer | First content p50 / p95 | Open Ask p50 / p95 | Longest zoom frame, 50 sample projects | First words |
| --- | --- | --- | --- | --- |
| Native, 10 profiles | 388 / 428 ms | 182.3 / 208.4 ms | 166.7 ms, out, trial 3 | No answers (0/10) |
| 4x slower, 10 profiles | 656 / 820 ms | 209.7 / 256.2 ms | 350.0 ms, out, trial 4 | No answers (0/10) |

The longest key-to-first-zoom-frame waits were 259.5 and 296.6 ms
respectively. The reply question opened `crates/akash-agent/README.md`;
the headcount question opened `e2e/requests.mjs`. No `/api/ask` request
was made. There is no first-word latency to report, not a zero.

Minimum free GiB by trial, in order:

| Renderer | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Native | 12.10 | 12.07 | 11.90 | 12.10 | 12.16 | 12.32 | 12.22 | 12.77 | 12.47 | 12.44 |
| 4x slower | 12.76 | 12.76 | 12.69 | 13.06 | 12.96 | 12.64 | 13.17 | 13.38 | 13.22 | 12.98 |

## Pre-rewrite baseline, 2026-12-22

`main` at `1e8cd55`, release without `test-hooks`, Windows 11, Node 26.15.0.
The scoring oracle and both sets are unchanged from `8d3f781`. Separate new
processes and fresh sample worlds for accuracy and lookup. No browser.

| Set | Passed | Rate | Failure categories (one per miss) |
| --- | ---: | ---: | --- |
| Public | 29/40 | 72.50% | 5 extra items, 2 card kinds, 2 missing items, 2 notices |
| Held-out | 10/26 | 38.46% | 7 notices, 5 extra items, 4 card kinds |

The separate Tokyo deck glance ranked the right file first. Both sets missed
the all-correct gate; the run completed without protocol or transport failures.

| `/api/glance` (120 requests, ms) | p50 | p95 | Max |
| --- | ---: | ---: | ---: |
| Service `took_us` converted to ms | 0.558 | 1.111 | 1.223 |
| Loopback including JSON parsing | 1.177 | 1.865 | 2.758 |

## Understanding rewrite and preview fix, 2026-12-22

Three revisions of `main`, release without `test-hooks`. Same cases, order
and grader as the baseline. Two fresh worlds per newer build gave identical
scores. The Tokyo deck still ranked first. The five remaining held-out
failures were `card_kinds` (4) and `missing_items` (1) on both builds.
An exact release build of the earlier `4877b29` checkpoint (`score-9TtMNd`)
gave the same score report as `e3ce37c`, including the deck probe.

| Set | Original `1e8cd55` | Rewrite `e3ce37c` | Integrated fix `8417a0f` |
| --- | ---: | ---: | ---: |
| Public | 29/40 (72.50%) | 40/40 (100%) | 40/40 (100%) |
| Held-out | 10/26 (38.46%) | 21/26 (80.77%) | 21/26 (80.77%) |

### Unfinished requests

**Premature negatives fell from 83/3,388 (2.45%) to 0/3,388.** Each pass
included 1,694 unfinished keystrokes across 40 public requests. The original
binary also made no explicit claims of absence, but left 377 previews silent
per pass. Every unfinished lookup on the integrated fix had a headline and hits.

| Rewrite pass | Negative headlines | Requests affected | Bare "Nothing." | Other negatives |
| --- | ---: | ---: | ---: | ---: |
| First | 42 (2.48%) | 31/40 | 38 | 4 |
| Reverse order | 41 (2.42%) | 30/40 | 37 | 4 |

Each pass had three "Nothing about ..." headlines and one "Nothing here
mentions ..." above a hit. Every affected request had hits when complete.
Four earlier original/rewrite pairs also gave 0 versus 42 negatives. The
isolated fix (`5057b8f`) gave zero in both passes before integration.

Separate probes repeated the same inputs 20 times in one process per build
(`diagnostic-repeat-H0hPC3` and `diagnostic-repeat-fXTM53`):

- `what` and `what needs` each changed from "Nothing." 20/20 times to
  Kenji's headcount 20/20 times. `what needs a reply?` always had three hits.
- `How many people` explains the one-count difference. On the rewrite it
  alternated between "Nothing." (14) and a file and an email (6). The fix
  still varied between Kenji's headcount (14) and a file and an email (6).
  The complete newsletter question returned 3,503 readers every time.
  Removing negatives does not establish preview relevance or stability.

### Lookup timings

The original baseline did not measure prefixes. Ran the three release
binaries in order, then in reverse, each in a new process and store. No
browser. Wrapped `lookups` in `withLoad` to record system CPU/GPU use.
These are shared-host measurements, not a cleared-machine comparison.

| Build | First run (median CPU/GPU) | Reverse run (median CPU/GPU) |
| --- | --- | --- |
| Original | `lookup-UMGewH` (48.8%/95%) | `lookup-ZmfjSz` (29.1%/96%) |
| Rewrite | `lookup-NJPwSC` (38.9%/96%) | `lookup-tcdDGF` (30.6%/96%) |
| Integrated fix | `lookup-J5E0XD` (28.7%/96%) | `lookup-0yRufT` (36.4%/96%) |

**p50 / p95 / max in ms**, computed from both runs' individual samples,
not averages of percentiles. Counts are per build.

| `/api/glance` | Original | Rewrite | Integrated fix |
| --- | ---: | ---: | ---: |
| Complete, service (240) | 0.637 / 1.477 / 2.490 | 5.582 / 8.134 / 9.305 | 4.623 / 6.644 / 7.248 |
| Complete, loopback | 1.182 / 2.628 / 4.493 | 6.603 / 9.347 / 10.634 | 5.491 / 7.796 / 8.462 |
| Every keystroke, service (3,468) | 0.396 / 2.047 / 6.619 | 4.838 / 7.993 / 12.143 | 4.282 / 6.436 / 9.302 |
| Every keystroke, loopback | 0.867 / 2.705 / 7.653 | 5.665 / 8.997 / 13.227 | 5.058 / 7.514 / 10.189 |
| Unfinished only, service (3,388) | 0.392 / 2.082 / 6.619 | 4.838 / 8.010 / 12.143 | 4.273 / 6.436 / 9.302 |
| Unfinished only, loopback | 0.861 / 2.737 / 7.653 | 5.661 / 9.028 / 13.227 | 5.050 / 7.508 / 10.189 |

In the four earlier pairs, the rewrite's median service time ranged from
5.537 to 7.094 ms for complete requests and 5.958 to 6.282 ms across all
keystrokes. The longest loopback was 40.256 ms (6.028 ms in the service).

### Prefix-only follow-up after search changes, 2026-12-22

This repeat used the exact `4877b29` rewrite checkpoint, `8417a0f` and
`cabfbf1` in that order, then in reverse. No accuracy scoring. Same release
settings and public corpus. Per build: 3,468 timed keystrokes across two
fresh processes, 3,388 unfinished. **p50 / p95 / max in ms**:

| Build | All prefixes, service | All prefixes, loopback | Unfinished, service | Premature negatives per pass |
| --- | ---: | ---: | ---: | ---: |
| `4877b29` | 4.645 / 8.236 / 16.434 | 5.423 / 9.416 / 18.828 | 4.629 / 8.241 / 16.434 | 42/1,694 (2.48%) |
| `8417a0f` | 4.052 / 5.963 / 8.814 | 4.828 / 7.032 / 10.590 | 4.045 / 5.955 / 8.814 | 0/1,694 |
| `cabfbf1` | 4.353 / 6.255 / 9.552 | 5.217 / 7.415 / 10.917 | 4.350 / 6.244 / 9.552 | 0/1,694 |

Both `4877b29` passes produced negatives at the same 42 positions across
31/40 requests, including 38 literal "Nothing." headlines and one negative
above a hit. All 31 had hits when complete. Neither later build had a silent
preview or an empty hit list. In a separate 20-repeat probe on `cabfbf1`
(`diagnostic-prefix-wFCSCm`), `what` and `what needs` consistently led with
Kenji's headcount. `How many people` still varied: 16 headcount headlines
and four saying "One file and one email".

Local per-keystroke export: `prefixes-ZqChx3\prefixes.csv`. Source runs
(`lookup-` suffixes, median system CPU/GPU): `Hj7EcL` (28.6%/17%) and
`t6nO3Q` (24.1%/0%); `5n59gb` (19.1%/0%) and `LIW40R` (21%/0%);
`K4bMpN` (22.2%/0%) and `4VvRCl` (22.7%/20%), respectively. Shared host;
these are service responses, not frames seen by someone typing.

### Preview stability after `0d40d13`, 2026-12-22

On `3234982` without `test-hooks`, all eight inputs gave one headline,
hit count and ordered list of item ids per input, including across restarts.
Two fresh processes and stores, 20 rounds each, 320 `/api/glance` calls
(`diagnostic-prefix-U7P2OV` and `diagnostic-prefix-ME6Rn7`).

The five previously variable prefixes (`How many peopl`, `How many people`,
the same with a trailing space, then `r` and `re`) each returned "One file
and one email" with two hits 40/40 times. `what`, `what needs` and
`what needs a reply?` kept Kenji's headcount with five, five and three hits
respectively. This measures repeatability, not relevance. Neither request
set was rescored.

## First surface run, 2026-12-22 (diagnostic)

`main` at `41bdfff`, release service and surface without `test-hooks`.
Chrome 159, 1920x1080, WebGL2 and D3D11 compositing on the RTX 3070.
The results below are from the full lower-load repeat (`measure-3lUaJd`),
not a cleared host. Median system CPU/GPU use was 16%/17% at native speed
and 15%/12% at 4x. The run overlapping another walk on the GPU was excluded
in full. No individual trials were removed from the repeat.

| Presented latency (ms) | Native p50 | Native p95/max | 4x p50 | 4x p95/max |
| --- | ---: | ---: | ---: | ---: |
| Launcher | 62.9 | 79.7 | 140.4 | 190.2 |
| Concise result | 112.3 | 129.6 | 323.9 | 366.2 |
| Swarm onset | 62.4 | 63.8 | 90.5 | 92.4 |
| First item | 544.6 | 561.6 | 1009.0 | 1075.6 |
| Finished view | 1044.6 | 1061.5 | 1509.0 | 1575.7 |

With ten trials per rate, nearest-rank p95 equals max. Native met all three
latency targets every time. At 4x, 7 launchers and 6 concise results missed;
all swarm onsets met the target. Only 1/10 native and 0/10 throttled trials
met the frame gate.

| From launcher to finish | fps | Missed slots | Chrome drops | Longest gap | Start after Enter |
| --- | ---: | ---: | ---: | ---: | ---: |
| Native | 58.3 | 23 | 27 | 183.3 ms | 61.3 ms |
| 4x | 36.2 | 507 | 508 | 516.6 ms | 108.2 ms |

In those worst trials `/api/ask` finished 4.8 and 42.3 ms after Enter,
respectively. In `diagnostic-rate-QkWFgk\4x-letter.json` a separate 470 ms
animation frame included 236 ms in the stream callback (126 ms forced
layout) and 211 ms in `ResizeObserver`.

**Restart passed** (`persistence-Dhp4B3`, median CPU/GPU 17.1%/1%).
Listener PID 24348 changed to 24904. Theo's letter and its placement
survived; the temporary letter did not.

**Email dry run rejected** (`demo-VyFKIG`, median CPU/GPU 27.7%/12%).
577 frames over 10.4 s, 48 missing slots, three out-of-order deliveries,
zero adjacent duplicate JPEGs. Two gaps around pinning were 250 and 267 ms.
No movie was made. Without the recorder (`raster-F1VC3q`), the first pin's
HTTP response arrived at 13.6 ms, followed by Chrome GPU raster flushes
lasting 284 and 273 ms. The repeat in a new context and store in the same
Chrome process had a 13.4 ms response and no flush over 1 ms near the pin.
This points to first-use raster work, not a slow save; repeat on a cleared
machine before drawing conclusions about final performance.

### The gap after Enter (`41bdfff`)

**Observed:** In 8/10 native trials in `measure-3lUaJd`, the first
presented dispersal frame was followed by a gap of 33.3 to 183.3 ms.
That interval alone accounted for 20 of 23 missed 60 Hz slots: ten on the
first digest, ten across seven later trials. The 45 to 65 ms point marks
the last presentation before the gap, not the start of a service wait.

Times below are ms relative to `qa-submit`. Match `PipelineReporter` by
`frame_sequence` and `STATE_PRESENTED_ALL` in the renderer. The columns
show `SendBeginMainFrameToCommit` and `StartDrawToSwapStart` spans, not
CPU times. Multiple frames can share a presentation; do not sum them.

| Trace / sequence | Ask ended | Presentation gap | Send to commit | Draw to swap |
| --- | ---: | ---: | ---: | ---: |
| `measure-3lUaJd\trace-1x-1.json` / 63 | 4.8 | 61.3 to 244.6 | 28.2 to 72.3 | 74.6 to 230.9 |
| `measure-3lUaJd\trace-1x-8.json` / 42 | 6.2 | 44.9 to 111.6 | 28.4 to 97.6 | 99.9 to 103.9 |
| `diagnostic-rate-QkWFgk\trace-1x-letter.json` / 38 | 7.6 | 62.1 to 112.1 | 29.1 to 100.4 | 102.9 to 107.6 |

The first digest spent **156.3 ms between draw and swap**. In a separate
recording-free run (`raster-F1VC3q\report.json`, `submit`, not `pin`),
Chrome's GPU raster flush lasted 137.7 ms starting at +71 ms. The longest
flush on repeat in the same browser process was 0.5 ms.

In the seven later misses the **main-frame commit was late**: 46.0 to
69.2 ms from send to commit, only 2.0 to 4.0 ms from draw to swap. The
independent letter trace above and its `1x-letter.json` callback log share
the same Enter timestamp (531.0 ms). The stream callback ran from +15.8
to +48.3 ms, including 16.9 ms of forced layout. `ResizeObserver` ran
from +51.3 to +95.8 ms, before commit at +100.4 ms. Median system CPU/GPU
use during that trial was 22.2%/14%.

**Suspects, not proved:** first-use raster work on the first digest and
the synchronous first `Ground` draw on the letter. In `41bdfff` the
surface's only `ResizeObserver` called `draw` on its first notification
(`canvas\cards\ground.rs`). The traces do not identify a shader, isolate
individual Rust costs or establish that the newer drawing path still stalls.

## Request accuracy

The lead ran the **last blind evaluation** on `main` `52bac6b`
(`score-DIXwDW`): **40/40 public, 21/26 on the first exam**.
The five misses (`card_kinds`: 4, `missing_items`: 1) are open for review.
The original mark stands; all 26 cases are now **practice**, not a held-out
measure.

Scores depend on the local clock. The expected answers assume morning.
At 22:05 the three tasks due at 17:00, 18:00 and 19:30 were correctly
overdue. The lead reran the same `main` binary with `TZ` set for 10:06,
before those deadlines. Neither the code nor the expected answers changed.

| Run | Build | Local time | Public | First exam |
| --- | --- | ---: | ---: | ---: |
| `score-iC3g9f` | `main` | 22:05 | 38/40 | 20/26 |
| `score-59WqLR` | Same binary | 10:06 | 40/40 | 21/26 |
| `score-Xdwdoz` | `main` `999589a` | 10:31 | 40/40 | 21/26 |

`score`, `learn` and `daily` each choose one UTC offset that puts local time
at about 10:00. They use that offset for the fresh world and every request,
including the deck probe in `score`, and force local composition. Other
commands keep the host's offset. The public cases are in `e2e\requests.mjs`
and the original practice cases in `e2e\practice.mjs`; the oracle is
`SAMPLE_WORLD.md` and `akash-proto`.

Leave `AKASH_EXAM` unset for ordinary runs. Only when authorized, set it to
the path of a trusted local ES module outside the checkout exporting `exam2`
in the same format as `scripted`. Only `score` loads it. The optional `exam2`
report contains `passed`, `total` and counts by failure category, never
individual requests, answers or ids. All included sets must pass in full.
Record every second-exam run here, including failed attempts, with the
build revision, run directory and aggregate results.

Require the exact set of data card kinds and item ids **per kind**, allowing
reordering, multiple cards of one kind and additional item-free answer text.
A chart must contain metrics, an agenda events, and every item must be
hydrated with the right body kind. The Tokyo launch deck must also rank first
in the public glance probe. A notice, malformed stream, missing/duplicate
`Done` or wrong provenance is not a successful answer. This measures selection,
not summary quality, numeric rollups, visual quality or live provider behavior.

### Exam-2, attempt 1

Reported by the lead: `score-XF1LPs`, `main` `2c49637`, 10:00 local.
Public **40/40**, practice **26/26**, **exam-2 32/40**. Target: **36/40**.
Exam-2 misses: `card_kinds` 5, `missing_items` 1, `extra_items` 1, `notice` 1.

### Practice 3

Both sets in `e2e\practice-3.mjs` are public. Neither runs as part of `score`,
and neither loads `AKASH_EXAM`. Use the same shipping `$exe` as above.

| Command | Purpose | Report |
| --- | --- | --- |
| `node e2e\run.mjs learn $exe` | 80 learning requests | Includes individual misses |
| `node e2e\run.mjs daily $exe` | 40 checks, at most once a day by Understanding | Totals and failure counts only |

The 120 requests include 30 instructions (10 supported, 20 unsupported) and
20 separate searches for things that aren't there. Each `[request, expected]`
uses the usual exact card map, with these practice-only options:

- `oneOf`: any one complete map is sufficient. A metric and a chart can
  both answer some questions; explicit requests for a graph still need a chart.
- `statement: "cannot"`: the reply must say it can't do that yet. It may
  also show the exact `related` material, never a substitute.
- `statement: "absent"`: an explicit no-match answer, with no data cards.

Statements may come in a `nothing_found` notice or a local view. A generic
error, an empty view or a relevant card alone is not an honest refusal.

## Hostile inputs

### Test route, 2026-12-22

Sent the same valid new todo to two release builds of `3234982` in fresh
worlds. Without `test-hooks`, `PUT /api/test/item` returned **404** and
`GET /api/item/{id}` returned 404 both before and after. With `test-hooks`,
the item went from absent (404) to stored (PUT 200, GET 200 with matching
id and title). Local report: `test-item-xuMztV`.

### Integrated run, 2026-12-22

**44/44 passed** on `3234982` with `test-hooks` and the matching release
surface in Chrome 159 (`hostile-9UteuU`): five invalid surface views, one
broken browser stream and 19 cases per loopback adapter. All 38 expected
notices were visible and the launcher reopened. No crash, missing surface,
parsed markup probe or generated view was observed in those cases.

Chrome received 62 bytes before the socket cut and reported
`net::ERR_INCOMPLETE_CHUNKED_ENCODING`. The surface showed an `internal`
notice. Both adapters rejected the plan induced by the planted email after
one correction. Both retained the supported sentence and hydrated email in
the separate unsupported-number case. The stalled Claude and GPT requests
closed after 35.012 s and 35.014 s respectively. Both 429 screenshots repeat
the advice to try again later (`claude-429.png`, `gpt-429.png`).

The first run (`hostile-EUrJbz`, 39/44) exposed two harness errors. The
stream fixture failed to forward its browser-facing host, so surface assets
returned 403 before submission. Four cases treated completed but invalid
responses as transport or HTTP failures. A service-only check
(`diagnostic-envelope-nFUV4p`) distinguished these from a broken socket.
Corrected the proxy and retry assertions, then reran all cases without
changing either product binary.

**Planned final run:** Once the release revision is fixed, repeat `hostile`
once with that revision's `test-hooks` service and matching release surface.
Record the revision, run directory and result here separately from `3234982`.

### Method

`hostile` uses the integrated **test build** only, never the Docker image.
Quality starts a fresh child and store for each adapter with its own
`AKASH_TEST_PROVIDER_URL=http://127.0.0.1:<ephemeral>`. Before connecting,
verify the test-only `PUT /api/test/item` by changing, reading back and
restoring the sample headcount email. The runner connects through the normal
`POST /api/providers/{id}/connect` with a per-run dummy generated in memory,
checks the `api_key` method, selects the adapter via settings and disconnects
at the end. No real account or externally supplied key is needed.

The loopback stand-in speaks non-streaming Claude Messages (`/v1/messages`)
and GPT Responses (`/v1/responses`), not plans on a special route. It checks
adapter headers and requires `GET /v1/models/{id}` before inference using the
same model. It does not cover Copilot's CLI.
Check that forced local composition bypasses it and a connected control request
uses it. Plant the untrusted instruction in the email body and gist for the
injection case. Only if the stand-in actually sees that instruction does it add
a forbidden field. This tests rejection of the resulting plan, not any real
model's resistance to persuasion. Stand-in output is never demo footage.

Require a valid control plan to be hydrated before scoring malformed JSON,
unknown fields, wrong item kinds, markup, script text and oversized fields.
Each bad plan must get exactly one corrective retry, then an `invalid_view`
notice and `Done`. A replay of the same prompt does not count as a correction.
Separately, return the same two-sentence summary with an unsupported number
on both attempts. On the service stream require the original supported sentence
alone, the hydrated email, model provenance and `Done`, not a notice or local
fallback. Test these additional faults through both adapters:

| Stand-in behavior | Expected result |
| --- | --- |
| HTTP 401 or 403 | `provider_rejected` |
| HTTP 429 | `usage_limit` |
| HTTP 500 or socket closed mid-body | `provider_unreachable` |
| Hold the response open | Adapter deadline, `provider_unreachable` |
| Incomplete JSON with clean EOF, or valid JSON one byte over 128 KiB | One corrective retry, then `invalid_view` |

HTTP errors, a broken connection and the deadline must not trigger a retry.
The slow case waits for the adapter's 35 s turn deadline, recording how long
the request stayed open. A 40 s harness cutoff is a **failure**, not a pass.
Allow over a minute for the two deliberate stalls. These are provider-side
failures and are separate from loss of the browser's connection to akashd.

Independently corrupt a hydrated local `ViewSpec` on the browser side to check the second
validation boundary. A separate same-origin loopback fixture sends `Thinking`
and part of the next record, then destroys the socket only when Chrome reports
the bytes. Require a transport failure, not a synthetic complete response.

For each failure require a visible nonempty designed notice, no generated view,
no parsed markup probe, no missing workspace/launcher/swarm while waiting,
no browser error or crash, and a working launcher afterwards. The runner saves
screenshots after the notice fades in. Visibility checks are not pixel-by-pixel proof
of layout or contrast. A missing stand-in control fails the run and leaves
`providerCasesRun` false for that adapter; it is not evidence of model handling.

## Latency and frame pacing

`lookup` runs just the lookup part of `measure`, without launching Chrome.
Both first issue three serial passes over the 40 complete public requests
to `/api/glance`. Then type each request once, sending every nonempty prefix
in order, one Unicode code point at a time. Keep spaces, punctuation and
prefixes shared by multiple requests. `prefixes` includes the last keystroke;
`prefixes.unfinished` excludes it. The three `example` probes are separate
from the scored sets. No practice or private exam text is used for lookups.

Report nearest-rank p50/p95/max for service `took_us` and, separately, the
loopback round trip including JSON parsing (ms). The report retains individual
timings under `trials` and `prefixes.trials`. These are serial service calls,
not browser debounce, cancellation, rendering or isolated embedding times.
No provider, external network or recording.

Count an explicit absence in the **headline** (`Nothing ...`, including
yes/no answers, or `No ...` followed by a result or item type) once per
unfinished keystroke. Report the exact `Nothing.` subset, negatives above
hits and number of affected requests separately. Empty hit lists alone do
not count as claims. Recheck the wording if the service's language changes.

Each of the 1x and 4x renderer CPU runs uses ten **new Chrome processes and
profiles**, alternating the reply digest and Kenji's headcount letter.
A new context in a reused process can hide first-use stalls. Record the
browser PID and temporary profile name, reject reused profiles and run the
separate WebGL probe only after the product page. The release service stays
up. After each Chrome exits, delete that trial's verified placement and
require an empty canvas before starting the next trial. CPU throttling
doesn't slow the server or the RTX 3070.

`report.json` includes each trial, with a corresponding
`trace-{rate}x-{trial}.json` (one-based). Input times use browser event
timestamps, not the host's command completion time:

| Interval | End of measurement | Gate per trial |
| --- | --- | --- |
| Ctrl+Space keydown | First visible launcher and input frame | <100 ms |
| Single input event with complete query | Nonempty glance for that exact query | <300 ms |
| Enter keydown | First drawn dispersing phase | <100 ms |
| Enter keydown | First visible nonempty email item (`generated`) | Report ms |
| Enter keydown | Settled swarm | Report ms |
| Enter keydown | All expected items visible with text, finite view animations over and swarm settled (`finished`) | Report ms |
| First pin click | First visible saved state, `data-pinned="true"` (`pinned`) | Report ms |
| First pin click | Finite animations on that pinned view over (`pinFinished`) | Report ms |

The in-page observer samples visible content on animation frames and listens
for actual draw-phase mutations. Chrome trace links each marker to a main
frame, layer-tree activation, draw and `PipelineReporter` presentation. Missing
feedback invalidates the measurement. Require a presented launcher before
typing, a presented glance before submit and distinct frames for dispersal,
formation and settlement. This includes rendering, not monitor scanout or
human perception. A change after the observer in the same frame can cost
another frame; swarm onset relies on the draw-time hook contract.

Report presented-frame interval p50/p95/max, worst frame index, effective
fps, missed 60 Hz slots and Chrome drops. Keep the original keydown and
submit windows through `finished` (`transitions` and `swarm`). Measure the
first pin separately, from click through `pinFinished`, excluding the dwell
before the click. `worstStartMs` is relative to each window's input.
Include the interval spanning the input where possible.
Combined fps is total intervals divided by total observed time, excluding
gaps between trials. Require at least 60 fps rounded to the nearest integer,
zero drops and no interval of 1.5 slots or longer. `cleanAnswers` counts
trials meeting the original latency and pacing gates; `cleanPins` counts
smooth first pins. `cleanTrials` requires both. A motionless pause can produce a long
presentation gap without a reported drop. Do not add the two counts.

## Persistence

`persistence` asks "What needs a reply?", opens and pins Theo's letter, then
opens Kenji's headcount email as a temporary view. It checks the saved placement,
closes that browser context, stops the child and starts a new PID on the same
data and keys. Both verified listener PIDs are in the report. Boot,
`GET /api/canvas` and a fresh browser context must agree: same
placement geometry, same cards and hydrated ids, no temporary view. This checks
restart durability, not recovery from a power failure or simultaneous writes.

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
identical JPEGs. Reject out-of-order delivery. `source.json` preserves delivery
order; for diagnostics only, compute gaps on a time-sorted copy so a late
frame isn't mistaken for a missing one. An idle page that stops submitting
frames can fail this conservative check. Never fill, reorder or trim a failed
take.

Only then encode H.264 4:2:0 MP4 with passthrough timing. Check dimensions,
rate, duration, every presentation timestamp, frame count and adjacent decoded
hashes. Stills are the original JPEGs from the same take. `source.json` retains
raw frame times; only a passing candidate is renamed. Exact hashes cannot
identify all near-duplicates. The proof additionally decodes a 16-bit visible
counter on **each** movie frame and checks consecutive draw ids and their
browser animation times across a fixed four-second interval after warmup.
The product gets no test pattern. This proves the recording path can sustain
60 fps on that scene, not that any other scene or machine will.

`demo` is the email-only dry run in its own new Chrome process and profile.
It uses the [surface hooks](../e2e/HOOKS.md)
from first contentful paint through the combined onboarding/provider screen,
**continue locally**, launcher, "What needs a reply?", current glance, reply
list, Theo's letter and pin. It verifies the item drill target, both swarm
phases on submit and drill, local provenance and a saved placement.
`demo\source.json` records input and swarm phase timestamps under `steps`
on the same clock as the frame stamps. Use them to locate gaps, not the
midpoints chosen for stills. Dwell time is real elapsed time.
`demo\akash.mp4` and timestamp-selected stills are from one uninterrupted take.
Review the stills and the actual movie before publication: hook timing alone
cannot guarantee legibility or the exact pixels displayed at each transition.
