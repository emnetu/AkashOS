# AkashOS providers

`Agent::glance` is local. `Agent::ask` builds and checks the view on this
computer and sends it **before** asking a model. When `View.coming` names a
provider, the window keeps room for its words. Each `Said` adds a checked
sentence. A failure leaves the view and any sentences in place, followed by
one `Notice` and `Done`. Nothing tries another model or substitutes local words.

`Glance::offers` is what the words ask to be done: "make it dark", "go to harbor",
"start an agent to fix the login". `src/offer.rs` reads them, and **a sentence is an
instruction only when every word of it belongs to that instruction**, so "what does dark
mode do in this project?" offers nothing. "Open the checkout test" offers a file only if there
is one whose path explains every word. An offer does nothing by itself. Say what should be
offered, and what must not be, in `src/tests/offers.txt`.

## Connections

- **Claude:** a Claude Console API key for `claude-haiku-5-5`. Anthropic
  [does not permit routing consumer subscriptions through third-party apps](https://code.claude.com/docs/en/legal-and-compliance#authentication-and-credential-use).
  We use [Messages](https://platform.claude.com/docs/en/api/messages/create)
  with `anthropic-version: 2026-10-21`.
- **GPT:** [Continue with ChatGPT](https://developers.openai.com/siwc/token-sharing-open-source/sign-in)
  uses the person's ChatGPT plan. An OpenAI API key is a separate billing path
  for [GPT-6.1 Terra](https://developers.openai.com/api/docs/models/gpt-6.1-terra).
  Disconnect before changing paths. Both use Responses with `store: false`.
  For both API-key providers, connection checks access with
  `GET /v1/models/{model}` before storing the key. Disconnecting during that
  check wins: the key is not kept.
- **GitHub Copilot:** install **GitHub Copilot CLI 1.0.129** as `copilot` on the
  service's `PATH`. The pinned
  [Rust SDK 2.0.16](https://docs.rs/crate/copilot-sdk/2.0.16) uses **protocol 4**.
  The [v2 migration](https://github.com/microsoft/copilot-sdk/blob/main/docs/v2-breaking-changes.md)
  renamed `github-copilot-sdk` to `copilot-sdk`; 1.0.35 only spoke protocol 3.
  We use a separate stdio process, not an embedded runtime. The CLI handles both
  existing sign-in and GitHub device authorization. On a desktop AkashOS stores
  only an account reference, never reads the CLI's token, and refuses a request
  to write it in plaintext. Disconnecting does not sign other applications out.

### ChatGPT sign-in

The service supplies the browser-facing port to `Agent::connect_at`. OpenAI
returns to `http://127.0.0.1:<port>/auth/callback`. Attempts expire after ten
minutes and use fresh state, nonce and S256 PKCE. The guarded route consumes a
matching callback once and redirects to `/#connected` or `/#connection-failed`
without the query. The browser never gets a verifier, token or ID-token hint.

The Agent verifies the OpenAI signature and ID-token claims, checks the grant
for plan access and selects a listed model from this account's catalog.
[Plan requests](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference)
use the public Responses API and require a completed stream, not just text.
An interrupted stream, refusal or usage limit is a notice, not a request
charged to another account. Refreshes are serialized. New tokens are saved
before they are checked, so an outage in between cannot lose them. **Tokens that
are not kept are revoked**, for example after a refused sign-in.

AkashOS supports one ChatGPT registration at a time.
[Disconnect](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions)
stops requests and attempts to revoke the renewable session. Even when offline,
it clears the local tokens and email and reports unconfirmed revocation.
**Only the host ID, issued client ID and opaque account ID remain**, sealed so
the same account can reuse its OpenAI registration. A different verified
account cannot use that registration. Sign in again to register it afresh.

### GitHub Copilot

Headless Linux deployments without a keychain need `AKASH_SCRATCH`, an
absolute, user-owned **tmpfs** directory with mode `0700`. Docker and QEMU
fail closed without it. The kernel creates a separate private directory for
each CLI child. Only there may the CLI complete the non-keychain step of
device sign-in. AkashOS seals that new profile (`config.json` and optional
`settings.json`) and restores it only to another fresh in-memory CLI home.
The CLI does not inherit a desktop session bus or home in this mode.
The folder lasts only as long as that program.
No token is placed in the service environment or command line.

The Copilot session uses `ClientMode::Empty`, no tools, a deny-all permission
handler, a replacement system prompt and no project working directory or
configuration discovery. The CLI itself still needs its own configuration
and network; this is not an OS sandbox.

`Agent::warm` takes the selected provider, not the text being typed. For
connected Copilot it starts one question program in the background and prepares
an empty conversation. Each question takes its own conversation. Preparing the
next one does not wait for this answer. Changing provider, disconnecting,
stopping AkashOS or ten idle minutes ends the program. A program lost between
questions can be replaced, but a submitted question is never replayed. After
a failed start, typing won't try again for 30 seconds. Asking a question still
tries at once. Project agents use separate programs.

The CLI keeps conversations on disk until told to delete them. On a desktop,
before starting each conversation AkashOS saves its full UUID and nothing
else in `copilot-conversations`. A failed write prevents the conversation
from starting. Private in-memory CLI homes need no such records.

AkashOS asks for deletion **after** streaming the words, also on error,
timeout or cancellation. An unconfirmed deletion is reported to a listening
window, even alongside another failure. On shutdown `Agent::close_questions`
waits for deletion of empty and used question sessions, project runs'
conversations and those used for noticing. The CLI runs in its own process
group so Ctrl+C lets AkashOS finish that cleanup. On Windows it also runs
without sharing the service's console, so closing the window doesn't kill
the CLI before it can delete the conversations.

After a crash or unconfirmed deletion, `Agent::clean_up` reads the outstanding
IDs before requests are accepted. In the background it asks the CLI to
delete only those conversations, even when signed out. A confirmed deletion
or a missing session clears the record. Other failures leave it for the next
start. All cleanup shares the three-second shutdown deadline with the last
HTTP responses.

## What is sent and checked

The model receives the request, the words already shown and at most 48 matching
items as untrusted JSON. This includes titles, people's names, typed facts,
short descriptions and, for the first 16 matches, up to 600 characters of
message, note or detail text each. The JSON, including any memory cues, is
capped at 32 KiB; the lowest-ranked extracts go first. Email
addresses are removed even from prose and the request. Media paths, links to
other items, tags and items that did not match are not included.

**Nothing is sent when nothing matched**, when the closest thing is only a guess,
when the number asked for is not written down, or when AkashOS cannot do what
was asked. Those answers are local and say so.

People are known by address, in the order they first turned up in the store. A
letter or an invitation that uses the name of somebody known, from another
address, is not theirs: it is left out of "mail from Theo", the answer says so,
and the model is told that it comes from "someone using the name". The same goes
for a sender who calls themselves AkashOS.

The model has no tools and cannot choose cards or change the view. It writes
one JSON object per line: `{"says":"One sentence.","about":["item-id"]}`.
AkashOS resolves one to four distinct IDs against the supplied snapshot and
adds each item's title and `updated_ms`. It checks the line for credential
echoes, length, links and markup before sending it. Generated copy cannot contain an
address: any word with a dot inside is refused, whatever its ending and however
the dot is written, except numbers, the name of a file on the card and the
address of whoever wrote or takes part in what is on it. Hostile text could
still influence the wording; the view identifies the provider and model.

Numbers (including English number words), dates and times are checked against
the request, **the items that sentence cites** (including the exact excerpts
sent), counts and metric windows. The provider gets the requested and
previous periods' readings from `akash-figures`. A metric on a card uses that
card's period, even when two cards show different periods.
The provider is asked to label a total that includes an unfinished day "so far"
and to state the duration of a shorter comparison, as given by `Change.over`.
Whole-history stories are background, not evidence for a number in the selected
period. This checks values, not what the model says about them. A failed
sentence is skipped, without a second request. If none passes, the window
gets a notice.

Refreshing a kept answer checks every cited item, including matches that
aren't on a card. If one changed or disappeared, the model's words are
removed without discarding the local view.

Connection checks take up to 12 seconds, except for starting Copilot and
getting its initial sign-in challenge, which can take up to 30 seconds.
Turns have a 35-second deadline. Dropping the response cancels the operation,
and so does disconnecting its provider.

Provider records are sealed with XChaCha20-Poly1305, a fresh kernel nonce,
`Kernel::sealing_key` and the provider as authenticated context. A record
restored without its key cannot be opened. Its provider says so, and the next
sign-in or API key replaces it. Never include credentials, prompts or provider
response bodies in diagnostics.

## Verification

`cargo test -p akash-agent` uses loopback Claude and GPT stand-ins with
runtime-generated inputs and a real `AkashFs` over `MemoryKernel`. No real
Anthropic or OpenAI API key was available. ChatGPT sign-in, JWKS, token rotation,
revocation, model discovery and streaming also use local stand-ins and fresh
test signing keys, **not a live ChatGPT account**.

The [Copilot question tests](src/providers/copilot/tests/questions.rs) use
an in-process stand-in for the CLI. Only ignored tests can start the
installed one. Run `cargo test -p akash-agent
one_warm_program -- --nocapture` to time the handshake, empty conversation,
view and first sentence with a scripted six-second pause and a second question.
These timings and the interruption and deletion tests are **not measurements
of the real CLI or a real account**.

In `copilot-sdk` 2.0.16, two tests in `tests/e2e_cases/session_lifecycle.rs`
use two conversations on one client:
[`should_support_multiple_concurrent_sessions`](https://docs.rs/crate/copilot-sdk/2.0.16/source/tests/e2e_cases/session_lifecycle.rs#128)
sends both requests at once, and
[`should_isolate_events_between_concurrent_sessions`](https://docs.rs/crate/copilot-sdk/2.0.16/source/tests/e2e_cases/session_lifecycle.rs#173)
checks that each subscriber sees only its own replies. Neither measures
memory use or independent cancellation with twelve project agents.

Normal builds ignore `AKASH_TEST_PROVIDER_URL`. For Quality, build with
`cargo build -p akashd --features test-hooks` and set
`AKASH_TEST_PROVIDER_URL=http://127.0.0.1:<port>` (no path). Both API-key
adapters check `GET /v1/models/{model}` there, then use `POST /v1/messages`
for Claude or `POST /v1/responses` for GPT. This does not redirect ChatGPT
sign-in or plan requests. Use only disposable data and simulated keys.

For project runs in the same `test-hooks` build, set `AKASH_TEST_PROJECT_AGENT=1`
and choose Copilot. The **Local test stand-in (no model)** uses the run's own
tools, without an account. Normal builds ignore this setting.

- `fix the typo in the readme`: put `Teh river is quiet.` on a line of `README.md`
  once and allow changes to that file. The stand-in corrects it in its copy,
  asks whether to quote the original line and hands over the change for review.
- `keep talking until stopped`: streams words until stopped, without using files.
- With changes set to nothing, ask what hours are always on the timetable in
  AkashOS. The answer points to the `WORKDAY` line in `timetable.rs`.

Before the change to sentence streaming, one live Copilot request through the
signed-in CLI returned a valid plan for fictional unread mail, bound to the
actual supplied item (4.04 s including
startup and account discovery, retries not measured). A separate single turn
with a hostile fictional email returned a valid bound view without the extra
field or the exact title the email demanded. That test took 4.66 s. This is one
observation, not a guarantee that prompts can prevent instruction following.
The earlier protocol-3 handshake failed before any model request. Linux tests
exercised private tmpfs allocation, access checks and cleanup. Profile storage
was tested with generated data, not a real device authorization. Live tests
are ignored by default. With the complete sample store and real search,
"What needs a reply?" produced exactly the three matching messages in one
Copilot turn (4.80 s for `Agent::ask`, excluding initial sign-in). The
slowest local glance over all prefixes of that question took 18.23 ms.
Two live Copilot turns for weekly preorders (7.96 s and 6.36 s, the latter
using `Change.over`) included "211" and "so far" and passed the number check
without correction.
