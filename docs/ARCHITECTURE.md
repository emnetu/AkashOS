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

1. A request arrives. The surface sets the swarm moving at once.
2. The agent finds matching items, then searches the card library for cards that suit them.
3. It writes a `ViewPlan`: which cards, which variants, which item ids. A plan has
   no field for markup, code, links or data values.
4. The plan is checked against the card library.
5. The service swaps each id for the real item, producing a `ViewSpec`. A model
   can choose what to show, but it cannot put an invented email or number on a card.
   Its title, summary and notes are its own prose. They carry no markup or links, and
   their numbers and dates must match the shown items. What is said about those numbers
   is not checked, so being valid does not make a sentence true.
6. The surface checks the `ViewSpec` again and the swarm gathers into it.

If any check fails, the person sees a designed notice.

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

## The swappable-kernel boundary

`akash_kernel::Kernel` is the full list of what AkashOS asks of a kernel. To move
to another one, implement that trait and pass it to `akashd`.

Two things still lean on the Rust standard library and `tokio` instead of the
trait: outgoing network connections to AI providers, and the async runtime's own
threads and timers. A new kernel must offer those the way Rust expects.
