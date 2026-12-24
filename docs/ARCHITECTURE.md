# How AkashOS is put together

AkashOS is one Rust service plus one Rust surface. The service holds the
person's things and runs the agent. The surface draws whatever the agent composed.

```
  you ──▶ surface (Rust, compiled to WebAssembly)
             canvas · cards · launcher · swarm
                 │  typed requests, streamed answers
                 ▼
          akashd (Rust service)
             agent ── card library ── filesystem
                 │
                 ▼
          akash-kernel  ◀── the only door to the system underneath
                 │
                 ▼
          Linux today, something else later
```

| Crate | What it owns |
| --- | --- |
| `akash-kernel` | The boundary: storage volumes, clock, randomness, sealing key, socket |
| `akash-proto` | The typed contract everything else shares |
| `akash-fs` | The agent-first filesystem and its search |
| `akash-cards` | The card library, and validation of generated views |
| `akash-agent` | Understanding requests, composing views, provider connections |
| `akashd` | The running service |
| `akash-surface` | Everything visible |

## How a view comes to exist

1. A request arrives. `akash-agent` finds the matching items, without a model.
2. It writes a `ViewPlan`: which cards, which variants, which item ids. A plan has
   no field for markup, code, links or data values.
3. The plan is checked against the card library, and each id is swapped for the real
   item. That is the `ViewSpec`.
4. The service sends it at once. The surface checks it again and shows it where the
   question was asked. It doesn't change after that.
5. If a model is connected and could add something, the view says that words are
   `Coming`, and the surface keeps room for them from the first frame. The model gets the
   items that were found and what the person reads already. It answers in sentences. It
   can't choose, change or move anything that is shown.
6. Each sentence is checked by itself and only then sent: plain text without links, only
   items that were found, and numbers and dates that match them. One that fails is left
   out. What is said about those numbers is not checked, so passing does not make a
   sentence true. The words always say whose they are.

If the model fails or stops, the view and the sentences that came stay, and the place for
the words says why. If nothing was found, the person sees a designed notice.

The grains beside the question move with typing and with work that is really going on.
Nothing waits for them, and they are never drawn over the interface.

## Decisions

**The surface runs in a browser engine.** Docker has no screen, and streaming one
would ruin the motion. Drawing in the browser uses the real graphics card. In a
virtual machine or on hardware, the same surface fills the screen of a small
full-screen browser engine. It is still Rust: the code compiles to WebAssembly.

**The filesystem sits on raw volumes.** `akash-fs` uses `redb`, a pure-Rust
database that accepts a custom storage backend. Ours is `akash_kernel::Volume`, so
the store never opens a host file itself.

**Meaning is computed on the machine.** A small static embedding model
(Model2Vec) ships with AkashOS. Search works offline and takes well under a
millisecond of model time.

**The agent refers to things, it does not retype them.** Plans carry ids, so what a
card shows is always the person's own data.

**The computer builds the interface, a model only adds words.** Waiting for a model to
lay out a view took seconds and could replace what somebody was already reading. Now the
view is there first, with or without a model, and is right by itself.

## The swappable-kernel boundary

`akash_kernel::Kernel` is the full list of what AkashOS asks of a kernel. To move
to another one, implement that trait and pass it to `akashd`.

Two things still lean on the Rust standard library and `tokio` instead of the
trait: outgoing network connections to AI providers, and the async runtime's own
threads and timers. A new kernel must offer those the way Rust expects.
