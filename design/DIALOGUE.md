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
