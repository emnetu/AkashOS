# What the person would otherwise have to repeat

Memory starts off. In the new window (`#next`), type `Remember this: ...`
in the asking field. The first time there is something to save, **Only when
I say so** is the default. **Remember automatically** also lets AkashOS
notice useful things the person types. Relevant memories may accompany a
question to a connected AI in either mode. Only automatic mode lets that AI
see candidate lines after a pause. There is no screen capture, saved draft,
activity log or memory-writing model tool.

Ask **What do you remember?** or open Memory in Settings. The page lists
the words, source, date and project. The person can confirm a guess, correct
a sentence, undo a save or correction, or permanently forget a memory after
confirmation. Pausing discards pending lines and stops saving and recall.
Inspection, export and forgetting remain available while paused.

**Export** downloads all memories, even when the list is filtered, as a
dated JSON file. It is **not encrypted**. **Import** asks for memory to be
on before opening the file picker. Review the new entries, duplicates and
possible conflicts, then choose whether to add just the new ones. Cancel
or close the page to discard the preview. In the asking field, **export
my memory** and **import my memory** put the focus on the corresponding
button. Enter there alone never downloads or opens a file.

## Service

All paths below are JSON `POST`s under `/api/memory/`, directly from the
authenticated window.

| Path | Request | Answer |
| --- | --- | --- |
| `status` | `{}` | State, message and any offer |
| `consent` | `{"enabled":true,"automatic":false}` or `{"enabled":false}` | New state; pausing preserves the choice and offers to forget everything kept |
| `remember` | `Remember` | `Remembered`, with an undo number |
| `confirm-guess` | `{"id":"..."}` | Same words and scope, no longer a guess, with undo |
| `correct/{id}` | Replacement `Remember` | Same id, new undo number |
| `search` | `{}` or `{"words":"labels"}`, optional `scope` | Matching memories, newest first |
| `recall` | `question`, `scope`, optional `related` | Local matches and confidence, or one clarifying question |
| `leave` | `{}` | End the conversation now and return any new receipts |
| `export` | `{}` | A plain JSON file, **not encrypted** |
| `import/preview` | The exported array | One result per entry, in order: `new`, `existing` or `conflict` with the current fact. No changes. |
| `import` | The new entries from the preview | Receipts; an invalid entry, duplicate or conflict rejects the whole batch |
| `forget/preview` | `{"one":"..."}` or `"all"` | Offer with `way_back: false` |
| `forget` | `target` and `seen` from the confirmed offer | 204, or 409 if changed |

`Remember` contains a plain `sentence` (up to 280 characters), a required
`scope` (`{"project":"..."}` with a stable place id, or `"everywhere"`),
optional `related` item ids (up to eight), and optional `expires_ms`.
The next read after expiry removes every revision. There is room for 4,096
memories including those still recoverable in history. Import keeps ids,
dates, scope, connections and expiry, but marks the source as a file. A
guess stays a guess until confirmed, and confirmation keeps the file
origin. Import never treats a file as a typed submission.
Preview compares ids, normalized sentences and recognizable subjects in
the same scope, using the same English rules as noticing. It can miss
contradictions. Import checks again before saving and never overwrites.
Secret detection is a precaution, not a guarantee. Without consent a save
returns 409 with an offer to turn memory on, never the proposed sentence.

## Asking and noticing

Only a submitted `POST /api/ask` can start a candidate. Its optional `memory`
field names the scope, input and any connected items, for example:

```json
{
  "ask": {"type":"request", "request":"I prefer green labels."},
  "memory": {"input":"typed", "scope":{"project":"lake"}}
}
```

The trusted window must mark the whole line `pasted` if any part was pasted.
The service cannot prove keystrokes. Missing context, pastes, drills and
model answers never count. `Remember this: ...` gets a local answer at once;
when off, it gets an offer to turn memory on, never a saved draft.

Only `enabled` and `automatic` together permit noticing. Missing `automatic`
means explicit saves only. Up to twelve eligible lines wait in RAM until
`leave` (the window sends this on `pagehide`) or 90 seconds after the last
ask. Local rules look for clear preferences, decisions, relationships
and habits. They try to exclude quotations, one-off requests and sensitive
topics such as health, money, beliefs and job searches. These are English
heuristics, not a guarantee. A connected provider can select at most three
positions, not supply text. No mixed-project or local-only batch goes to it.
Each noticed memory retains the exact submitted words as a guess until
confirmed. An explicit save supersedes a pending guess on the same subject
in the same scope. Undo stops the same words being noticed again there.
Follow `{"memory":true}` on the shared `/api/stream` for live receipts.

Recall considers the named project and explicitly shared memories only.
It uses local words and connections, asks when close matches compete, and
sends at most three sentences (560 characters total) with a model question.
The optional `memory` on the ask's `done` event cites the ids used locally
or given to the provider, not proof the provider relied on them. The link
on an answer opens just those entries. These ids are not saved in a kept
answer. Provider tests use controlled replies, not a live model.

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
