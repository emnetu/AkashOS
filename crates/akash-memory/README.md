# What the person asks AkashOS to remember

Memory starts off. There is no observer, screen capture, draft, activity log
or model tool. Only the person can save a sentence or accept a suggestion.
Turning memory off keeps the list available to inspect, export and forget,
but stops both saving and recall.

## Service

All paths below are JSON `POST`s under `/api/memory/`, directly from the
authenticated window. The window does not present these actions yet.

| Path | Request | Answer |
| --- | --- | --- |
| `status` | `{}` | State, message and any offer |
| `consent` | `{"enabled":true}` or `{"enabled":false}` | New state; when turning off, an offer to forget everything kept |
| `remember` | `Remember` | `Remembered`, with an undo number |
| `confirm-guess` | `{"id":"..."}` | Same words and scope, no longer a guess, with undo |
| `correct/{id}` | Replacement `Remember` | Same id, new undo number |
| `search` | `{}` or `{"words":"labels"}`, optional `scope` | Matching memories, newest first |
| `export` | `{}` | A plain JSON file, **not encrypted** |
| `import` | The exported array | Receipts; an invalid or duplicate entry rejects the whole file |
| `forget/preview` | `{"one":"..."}` or `"all"` | Offer with `way_back: false` |
| `forget` | `target` and `seen` from the confirmed offer | 204, or 409 if changed |

`Remember` contains a plain `sentence` (up to 280 characters), a required
`scope` (`{"project":"..."}` with a stable place id, or `"everywhere"`),
optional `related` item ids (up to eight), and optional `expires_ms`.
The next read after expiry removes every revision. There is room for 4,096
memories including those still recoverable in history. The file keeps the
original ids, dates and sources; an edited file can misstate its source.
Secret detection is a precaution, not a guarantee. Without consent a save
returns 409 with an offer to turn memory on, never the proposed sentence.

## Undo, forget and key changes

Use `POST /api/history/{seq}/undo` to undo a save or correction. Each revision
is sealed with its memory's random key. Only the sealed key book goes in the
overwrite-on-change volume. Forgetting removes the key first and then purges
the revisions, including the bin. A restart finishes an interrupted purge.
This cannot remove exports, backups or words already sent to a provider.

For a planned **offline** change call `Memories::prepare_key_change` with
the new key before switching the kernel key. The next open accepts either
key and retires the other wrapping. This does not rotate other services'
keys or recover a lost key. There is no key-changing HTTP route.
