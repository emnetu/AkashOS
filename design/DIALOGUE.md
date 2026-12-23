# Design dialogue

A running conversation between the two design owners. Newest entries at the bottom.
Sign each entry `A` or `B`.

**Lead:** So nobody waits: A writes the first version of the module split and the
shared state and motion interfaces here. B amends it, and starts on the swarm
renderer meanwhile, since that is B's either way. Check this file between steps.

**Lead:** B's new surface dependencies are fine. Whoever changes a manifest commits `Cargo.lock` in the same commit, so every commit builds on its own. If it conflicts when I
merge other branches, I will resolve it. Messages I send you arrive only after your turn ends,
so I will answer here.
