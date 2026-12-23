# AkashOS providers

`Agent::glance` is local. `Agent::ask` uses the selected provider unless the
request explicitly asks for local composition. A provider failure is a notice,
not a silent switch to local output.

## Connections

- **Claude:** a Claude Console API key for `claude-haiku-5-5`. Anthropic
  [does not permit routing consumer subscriptions through third-party apps](https://code.claude.com/docs/en/legal-and-compliance#authentication-and-credential-use).
  We use [Messages](https://platform.claude.com/docs/en/api/messages/create)
  with `anthropic-version: 2026-10-21`.
- **GPT:** an OpenAI API key for [GPT-6.1 Terra](https://developers.openai.com/api/docs/models/gpt-6.1-terra)
  through Responses, with `store: false`. For both API-key providers, connection
  checks access with `GET /v1/models/{model}` before storing the key.
- **GitHub Copilot:** install **GitHub Copilot CLI 1.0.129** as `copilot` on the
  service's `PATH`. The pinned
  [Rust SDK 2.0.16](https://docs.rs/crate/copilot-sdk/2.0.16) uses **protocol 4**.
  The [v2 migration](https://github.com/microsoft/copilot-sdk/blob/main/docs/v2-breaking-changes.md)
  renamed `github-copilot-sdk` to `copilot-sdk`; 1.0.35 only spoke protocol 3.
  We use a separate stdio process, not an embedded runtime. The CLI handles both
  existing sign-in and GitHub device authorization. On a desktop AkashOS stores
  only an account reference, never reads the CLI's token, and refuses a request
  to write it in plaintext. Disconnecting does not sign other applications out.

Headless Linux deployments without a keychain need `AKASH_SCRATCH`, an
absolute, user-owned **tmpfs** directory with mode `0700`. Docker and QEMU
fail closed without it. The kernel creates a separate private directory for
each CLI child. Only there may the CLI complete the non-keychain step of
device sign-in. AkashOS seals that new profile (`config.json` and optional
`settings.json`) and restores it only to another fresh in-memory CLI home.
The CLI does not inherit a desktop session bus or home in this mode.
The folder is deleted at the end of each operation, including cancellation.
No token is placed in the service environment or command line.

The Copilot session uses `ClientMode::Empty`, no tools, a deny-all permission
handler, a replacement system prompt and no project working directory or
configuration discovery. The CLI itself still needs its own configuration
and network; this is not an OS sandbox.

The model receives the request, card catalog, schema and up to 48 matching
items as untrusted JSON. This includes titles, people's names, typed facts,
short descriptions and, for the first 16 matches, up to 600 characters of
message, note or detail text each. The request and item data together are
capped at 32 KiB; the lowest-ranked extracts go first. Email addresses are
removed even from prose and the request. Media paths, links to other items,
tags and unrelated items are not included.

Only IDs in that prompt can populate cards. The provider has no tools and a
plan cannot take actions. Hostile text could still influence the model's
wording or choice of items; the view identifies the provider and model.

Generated copy is checked for unsupported numbers (including English number
words), dates and times against the request, shown items (including the exact
excerpts sent), counts and metric windows. The provider gets the current
and previous window's totals or averages, best and worst readings and
like-for-like comparisons from `akash-figures`. Whole-history stories are
background, not evidence for a number in the selected period. After one correction, sentences
with unsupported figures are dropped and the remaining view is validated
again. This checks values, not what the model says about them. Other invalid
output after one correction is a notice.
Connection and turn deadlines are 12 and 35 seconds respectively. Dropping
the response cancels the operation.

Provider records are sealed with XChaCha20-Poly1305, a fresh kernel nonce,
`Kernel::sealing_key` and the provider as authenticated context. Never include
credentials, prompts or provider response bodies in diagnostics.

## Verification

`cargo test -p akash-agent` uses loopback Claude and GPT stand-ins with
runtime-generated inputs and a real `AkashFs` over `MemoryKernel`. No real
Anthropic or OpenAI API key was available. For Quality builds only, feature
`test-hooks` accepts `AKASH_TEST_PROVIDER_URL=http://127.0.0.1:<port>` with
no path; the adapters add `/v1`. Use only disposable data and simulated keys.

One live Copilot request through the signed-in CLI returned a valid plan for
fictional unread mail, bound to the actual supplied item (4.04 s including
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
