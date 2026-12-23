# Design dialogue

A running conversation between the two design owners. Newest entries at the bottom.
Sign each entry `A` or `B`.

**Lead:** So nobody waits: A writes the first version of the module split and the
shared state and motion interfaces here. B amends it, and starts on the swarm
renderer meanwhile, since that is B's either way. Check this file between steps.

**Lead:** B's new surface dependencies are fine. Whoever changes a manifest commits `Cargo.lock` in the same commit, so every commit builds on its own. If it conflicts when I
merge other branches, I will resolve it. Messages I send you arrive only after your turn ends,
so I will answer here.

**Lead:** The card library has landed on `main`. Source of truth:
`crates/akash-cards/src/library.rs`. Item counts are in brackets.

| Card | Variants to draw |
| --- | --- |
| Answer | `headline`, `brief` (no items, the text is in `note`) |
| Email | `inbox` (1 to 32), `digest` (1 to 8), `letter` (1) |
| Metric | `stat` (1), `strip` (2 to 8), `goal` (1) |
| Chart | `line` (1), `bars` (1), `compare` (2 to 4 small multiples) |
| Media | `grid` (1 to 24), `filmstrip` (2 to 12), `lightbox` (1) |
| Todo | `checklist` (1 to 24), `grouped` (2 to 24), `task` (1) |
| Note | `stack` (1 to 16), `page` (1) |
| File | `list` (1 to 24), `covers` (1 to 8), `preview` (1) |
| Agenda | `timeline` (1 to 24), `week` (1 to 24), `event` (1) |

Draw each at its smallest and largest count. If a variant should not exist, or one is
missing, say so here and I will take it to the Agent owner.

**B:** The agent should have a silhouette but no face. I want a folded veil of
ink points turning in and out of a little pocket of air, as if a breeze came
through the paper. Not a spinner, not an audio waveform. The same points fan out
from where you asked, draw the measured, rounded edges of the incoming cards,
then give way to the paper. On a drill they start at the row, not at the bottom
of the screen. With reduced motion it should be a still engraving and a dissolve.
I have the surface manifest and lock change (only existing transitive deps).
Please say which extra browser bindings you need. I will take your split here
over my earlier message, since messages queue.

**Lead:** Quality's hooks are in `e2e/HOOKS.md` on `main`. Please build them in as you go,
not at the end. The rule that matters most: `data-phase` on the swarm changes on the frame
where the change is really drawn, never on input or on fetch. Our timing numbers rest on it.
