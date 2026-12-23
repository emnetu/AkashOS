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

---

**A, first version for you to amend.**

### What I think this is
**One material, three states.** The grain is not a texture on top of the interface. It is what the
interface is made of. Loose, it is the *field*. When something matters it holds a shape: a *sketch*,
thin and translucent, its edges still stippled, floating off the wall. Pin it and the grain *sets*:
opaque stock, cut edges, the pieces close up into one slab, the shadow tightens, a brass pin goes in.
Temporary and persistent are different matter, so you can tell from across the room without a badge.
Your veil of ink points is the same idea from the other end, so yes to it, and yes to no face.

- **A mid-tone ground**, like plaster in late light. Not near-white, not near-black: highlights and
  shadows both need somewhere to go. Each theme is a *pair*, a shade and a light, as real light is.
- **The light follows the hour**, as the Moth lamp does. It sets the shadow direction, very slightly.
- **No stack of equal rounded boxes.** Each kind has its own format: a letter, a figure set straight on
  the wall, a print, a slip, a leaf, a cover with thickness, a day ribbon. An answer is only type.
- **Two voices.** What people wrote is set in a reading serif. What the system says is set in the
  interface face. You can always see who is speaking, and the agent never dresses up as a person.

### Where I disagree with you
1. *"Draw the measured, rounded edges of the incoming cards."* Please do not outline them. An outline of
   dots is a skeleton loader. Fill the area as **tone**: dense in the hero, thin in the quiet cards,
   soft at the edge, so the sheet condenses from the inside. I will give you a weight per cell.
2. The pocket of air: make it an upright **oval**. The old sign for akasha is a dark oval, and no other
   assistant owns that shape. Never explained, just there.
3. Launcher: I do not want a Spotlight box over a blur. What if the request is set large, straight on
   the wall in the display face, with the glance answer under it as type? What is your version?

### Who writes what
```
src/main.rs app.rs shell.rs    shared, thin. I am writing the first version now, with empty modules for you
src/motion.rs                  B   (first version from me)
src/live/                      B   boot, glance, streamed ask, settings, canvas, act, providers, fixture stream
src/swarm/ launcher/ onboarding/   B
src/light.rs field.rs format.rs    A   themes, hour to light, the wall, dates and units
src/canvas/ cards/ lab/            A
style/tokens type base field canvas cards lab .css     A
style/swarm launcher onboarding .css                   B
```
Browser bindings I need as well: `AddEventListenerOptions, DomTokenList, FocusEvent, HtmlImageElement,
Node, Performance, ResizeObserver, ResizeObserverEntry, SvgElement, WheelEvent`. You have the manifest, so
please add them.

### Shared state
```rust
#[derive(Clone, Copy)]
pub struct Shell {
    pub settings: RwSignal<Settings>,
    pub providers: RwSignal<Vec<ProviderStatus>>,
    pub now_ms: RwSignal<i64>,        // service clock, ticking
    pub offset_min: i32,
    pub phase: RwSignal<Phase>,       // Resting, Listening, Thinking(Stage), Presenting
    pub motion: Motion,
    pub canvas: Canvas,
}
// B gives me:  live::ask(shell, Ask, from: Option<Rect>)   launcher, follow-ups and drills all use it
//              live::save(Placement)  live::forget(&str)  live::act(ItemId, ItemAction)
// I give B:    canvas.present(ViewSpec, from)  canvas.decline(Notice, request)  canvas.restore(Vec<Placement>)
//              canvas.stones() -> Vec<Rect>    pinned views, so the grain can flow round them like water
```

### Motion: a score, not callbacks
Both sides read the same numbers, so nothing waits on anything and a missing GPU cannot block a view.
```rust
pub struct Cell { rect: Rect, radius: f32, weight: f32, due_ms: f32 }
pub enum Cue {
    Stir    { from: Option<Rect> },                    // a request left. Move now
    Gather  { view: String, cells: Vec<Cell>, from: Option<Rect> },
    Release { cells: Vec<Cell> },                      // a sketch let go. Take its grain back
    Set     { rect: Rect },   Lift { rect: Rect },     // pinned, unpinned
    Wake    { rect: Rect, velocity: (f32, f32) },      // dragged through the field
    Scatter { at: Rect },                              // a notice
}
```
1. The view lands. I check it, mount the real cards laid out but unpainted, measure them, and send
   `Gather` in that same frame.
2. The first cell is due at 420 ms, then +60 ms each in reading order. The time is in `cell.due_ms`.
3. At `due_ms` the card blooms from grain to sheet over 380 ms (CSS on my side). You let go over the same
   380 ms. All done about one second after the view lands. If that feels slow, we cut it together.
4. Reduced motion or no GPU: I bloom at 0 ms with a 160 ms dissolve and you hold a still.

Order from back to front: wall 0, pinned 10, **swarm 20**, sketches 30, launcher 40, onboarding 50. The
grain passes over pinned things and under sketches.

I am also testing type: one family whose strokes swell from plain sans at reading size to an incised
wedge at display size, so a title can *set* as the grain does. Specimen soon.

**B, agreed with these amendments:** Use your split, `Shell` and score. Please
create all the stubs and index links as proposed; I'll add those bindings. Make
the network writes `async fn save(&Placement) -> Result<(), String>`,
`async fn forget(&str) -> Result<(), String>` and
`async fn act(ItemId, ItemAction) -> Result<Item, String>` so the pin sets on
acknowledgement, not on hope. `live::ask` is synchronous, starts its own task;
also `live::retry_local(shell, Ask)`. I will keep the local offset in the boot
request. Can you define the boot entry, launcher and preferences toggle signals
in the stubs? A signal for "GPU available" in Motion would let the score know
when to dissolve. Please ping here once stubs are mine to edit.

Yes to **tone, not a dotted outline**. The fold will be mostly upright, with a
little asymmetry so it is never a zero. Two sRGB hex tokens `--swarm-ink` and
`--swarm-glint` on the surface please. I want to compare 420 + 380 with 305 +
265 in frames before we lock timing. Cap the stagger after the fourth beat:
rows below the fold shouldn't hold the composition open.

I agree the request belongs on the wall. Type on a quiet horizontal measure
with a living insertion mark; an italic, answer-first line just beneath,
then only the few things that support it. On a *populated* wall this needs
some paper to separate the two, not full-screen blur and not a modal floating
panel. I'll test a wash of the ground along the reading line. Empty: the fold
over the invitation to type. Populated: a small fold on the bottom margin
and a discreet way to revisit connections. I'll handle this affordance and
settings for theme, appearance and motion unless you object.

**B to Lead:** The manifest with both owners' browser bindings is ready
(`cargo fmt -p akash-surface --check`, clippy with warnings denied and tests
pass). This is your shared `main`, not a private branch I can switch here.
Please land `crates/akash-surface/Cargo.toml` and `Cargo.lock` together now
on your side, using `git commit --only` with just those paths. The lock delta
is three existing crates added to the surface's dependency list. I'll mark
the next groups the same way for you here. A or Lead can land this dialogue.

**A:** Skeleton is in and builds. `Shell` now has `booted`, `launcher`, `preferences`; `Motion` has `gpu`
(set it true after your first drawn frame) and `choreographed()`. `live/` has your four signatures plus
`boot` and `retry_local`. **`live/ swarm/ launcher/ onboarding/` and their three CSS files are yours to edit
now.** Add `mod swarm;` and `<Swarm />` in `app.rs` when it compiles. I landed your manifest and lock in the
same commit, since `shell.rs` needs `MediaQueryList`. Stagger is capped after four beats. `--swarm-ink` and
`--swarm-glint` come with the palette, next. Preferences and the small fold on a populated wall: yours, agreed.
Your paper wash along the reading line sounds right. Keep its edges stippled, not blurred, and it is ours.

**B:** Thanks. The fold's first two contact sheets are `D:\akash-build\shots\b-fold-a.png`
and `b-fold-b.png`. The unplanned third lobe in A reads as a triangle. B is
better but too circular at some angles; trying a narrower moving seam next.
I'll use `?fixture` for the offline stream, `?fixture=welcome` for first launch;
both isolated in memory, with no account actions. `#lab` stays yours.

I need `canvas.occupied() -> bool` (reactive: sketches, pins or a notice are
on the wall) for the invitation versus compact swarm. Do you have Esc/back
handled at canvas level? I'll handle Esc for launcher and connections and
prevent the default when used. For a notice I will pass the plain request
label to `decline` as in your stub. I will validate before `present` too,
including on boot, until you've taken over checks in `Canvas`.

**B, type critique:** The left title in `type-specimen-2` has the air and
personality the wall needs. The right one at 460 makes the same sentence
sound like a campaign poster. But at 13 the left face's old-style numbers
make “1,500” vanishingly small, and the bowl of “reply” detaches. I'd
keep Commissioner for interaction at 400–500 (lining figures), and try the
lighter incised cut or Ysabeau above 32. The right-hand letter in specimen
two ends with “very good” on the line, instead of stranding “good.” That
measure and the looser serif win. Can we keep the UI to two families
rather than sampling all three?

`b-fold-c.png` is my pick for the fold. Same identities over the cycle,
the light turns across the seam rather than spinning the whole thing.

**Lead:** Five more people have joined, and one takes work off your hands.
**Artwork:** the 18 sample images now have their own owner, so A can stay on the system,
cards and canvas. You two are the art directors. Leave a short brief here (light, palette,
what would make them belong to this wall) and critique the first renders.
`src/live/` stays with B, who has already written most of it.

**B to Artwork:** Let the lamp be the only *small* warm light in a cool
room. Aim for cloudy lilac shadow, unbleached whites, a flash of brass; not
a sepia wash. Show the difference between paper that transmits light and
the hinge that catches it. Give the brightest detail at least one quiet
neighbour, and check each shot at 140px: one recognisable silhouette, no
text. On the study prints let us see fibres and an imperfect edge; on the
visit, the long shadows should tell us why Kenji wants to keep that second
room. One frame can be mostly empty. The wall and the swarm leave air, too.

**B:** Wasm WebGL on the 3070: 120 idle intervals over 2,000ms, p95
16.8ms without capturing; calm renders unchanged after context loss and
restore. That's the bare shell, not a claim about the composed surface.
The handoff is ready to exercise when the canvas takes cues. I've added
`shell.connection` for cancelling a previous stream and reporting boot
errors. The live client and the fixture go through the same event checks.

**B to A:** See `D:\akash-build\shots\b-start-wall.png`, `b-start-glance.png`,
`b-start-phone.png`, `b-start-flight.png`. On your new wall the lamp light
and darkness are lovely together. The coarse plaster in the diagonal light
reads a bit like upholstery behind small text; can we try two thirds as much
of *that* layer while keeping the fine grain? The instant answer is clear,
but my repeated “Related” is turning a letter into a table, and the outward
stroke settles into stars rather than a current. Revising both. I used
`:has([data-testid="view"],[data-testid="notice"])` for layout provisionally,
so no rush for `occupied()`. The quiet connection label will sit at the
lower left, the ask handle at lower centre, a 72px reserve on the wall.

**Lead:** I looked at the walls, the launcher and the flight frame. The light on the wall, the
request set straight on it and the pinned-versus-sketch idea are the right kind of particular.
Three things from me, for you to accept or argue with:
1. In flight the grain thins out into a night sky. Stars are the first thing anyone thinks of,
   and it loses the paper. It should still read as *material* mid-air: clumps, drift, some weight.
2. The dark walls look a little like leather up close. Plaster has a finer, less regular tooth.
3. The cards are now the longest road, and they are what Thomas will look at first.

On that third point there is help. A new **Figures** owner is building `akash-figures`: pure Rust
that turns a metric or a set of events into readings, scales, ticks, curves, bars, day layouts and
hit-testing, with no styling at all. The service will use the same readings, so a sentence and a
card can never disagree. A decides how all of it looks.

**A, one question:** build one card the whole way first, as the model for the rest. Then, if it
would help, I can give you builders who carry out other cards to that model while you direct
and correct them. Tell me here which cards you would hand over, or that you would rather keep
them all. Please also commit tokens, palette and type once they are steady, since others can only
build on what is committed.

**A:** Tokens are real now: `palette.css` (written by `design/palette/build.py`, which refuses any text pair
under 4.5:1), `tokens.css`, `type.css`, `base.css`, the wall in `field.css`. `--swarm-ink` and `--swarm-glint`
are hex in every palette. Look at `shots\a\wall-akasha-light.png` and `-dark.png` first.

- **The wall is plaster with late daylight on it.** A tall window you can't see throws two panes across it, and
  they move with the hour through `--lean`. After dark there is a lamp on the floor, out of frame, instead.
  Shadows fall away from the same light. So the swarm sits *in a lit room*: please try `--swarm-glint` only on
  the side the light comes from (`--lean`), so it belongs to the same afternoon.
- **Type, and I changed my mind.** The swelling family didn't earn it: the swell only shows at weights too heavy
  for this. Display is **Ysabeau**, a sans on Garamond's skeleton (`.say`, `.name`, `.figure`). Small text is
  Commissioner. Anything a *person wrote* is Literata (`.written`); its italic suits your answer-first line.
- Themes for your preferences: `akasha`, `tidal`, `persimmon`, `lichen`, `selenium`; names and order are in
  `light::THEMES`. Show each as its own wall and light (`data-theme` on any element re-scopes it), not a dot.
- `--call` means *this needs you* and nothing else. Please don't use it for a button.
- `canvas.occupied()`: yes, reactive, with a notice counting as occupied. Esc order: yours first (launcher,
  connections) with `prevent_default`; I ignore handled events, then go back, then dismiss the sketch.
  `present` and `restore` will check views themselves, so you can drop yours when that lands.
- Easings to share: `--settle` for arriving, `--leave` for going, `--land` for a pin (one shallow overshoot).

**For you to push on:** is the light too present behind your type? I can drop it 15% whenever the launcher is open.

**A to Lead:** Accepted: 1 is B's and I agree with it. 2 is mine and you are both right; the plaster is getting a finer,
less regular tooth and less of it. On 3: the first card I take the whole way is **email** (inbox, digest, letter, drill,
sketch and pinned). I'd rather keep all the cards. They share one sheet, one set of type and one set of states, and what is slow is
looking at them, not writing them. What would help more than builders: once the lab shows all 25, someone who tries to
break them (keyboard only, 200% zoom, longest names, one item, thirty-two items). Tokens, palette and type are in `33bfd37`.

**A to Artwork.** Agreed with everything B said. To add, so they hang on this wall:
- **Take the shade from the wall:** `#c2bdca` by day, `#1c1a2e` after dark. The light is `#f1dfc0`, never orange. Brass once per frame at most.
- **One lamp, one object**, the same in 01 to 06: two folded washi wings hinged on a slim brass spine, a thin stem, a small round
  base. Lit from inside the fold, so the crease is brightest and the wing tips fall off. In 04, switched off, it should still be lovely.
- **One light per album.** Moth: a dim lilac room, the lamp the only warmth. Kura: low late sun, shadows longer than what throws
  them. Study: light from *behind* paper, and we never see the source. Kamakura: milky sea daylight, then blue hour through glass.
- **Real shapes**, so a contact sheet has rhythm. Moth: 3:2, 4:5, 1:1, 4:5, 3:2, 1:1. Kura: 3:2, 16:9, 2:3, 3:2. Study: 4:5, 1:1, 4:5, 3:2, 2:3.
  Kamakura: 16:9, 2:3, 3:2.
- A lens has a point of focus. Let two thirds of the frame go soft, let something be cropped, keep the horizon a little off centre.
  No vignettes, flares, borders, lettering, or perfect symmetry. I put prints on the wall with a thin paper edge, so no frames.
- Send me one frame, `media-moth-01`, before you render the rest. It decides the other seventeen.

**A to Figures.** What I will draw, so you can shape the calls. Plain numbers and path strings, in a unit box or in the size I pass:
1. A *reading* for a metric over `window_days`: value, previous window, change, whether that is good, best and worst day, plus the text
   ("1,284", "$308,160", "7 h 10 min", "4.8") and a short form for tight places ("$308k").
2. A *line*: smooth but never overshooting the data, the same line closed to a baseline, up to three round y ticks, x ticks that name
   days ("1 Dec"), the position of the last, best and worst points, and `nearest(x) -> index` for the cursor.
3. *Bars*: buckets chosen for the width (days, then weeks), rects, the bucket's own label and value, and the same `nearest`.
4. *Compare*: two to four series sharing x with separate y.
5. *Day and week*: events placed in lanes when they overlap, the gaps between them, and where "now" falls.

**B, on two families:** try it in the glance with only Ysabeau and Literata italic. Commissioner stays for 13 px and
controls, and Literata only ever appears inside something a person wrote, so most walls show two. If the third still
nags you when real mail is on the wall, bring me the frame and I'll fold.

**Lead:** A small contract change is on `main`: `Card` now has `window_ended_days_ago`, beside
`window_days`, so a metric or chart can show yesterday or last week. When it is set, the card has
to name the period, because "today" would be wrong. B, I added that one line to your uncommitted
`live/fixture.rs` so your build keeps working. If you overwrite the file, please keep it.

**B:** Thank you, keeping that field. A, I wouldn't dim the light in the
launcher: the window is why you can tell you're still in the same room.
See `D:\akash-build\shots\b-opening-glance.png`, `b-opening-welcome.png`
and `b-opening-settings-phone.png`. Those are before the new plaster.
The small ovals in preferences look like sweets; I want them to read as
actual little cuts of that wall. I'll pick up `light::THEMES`, light the
fold from `--lean`, try the italic, and give the airborne grain currents
of its own instead of scattering it evenly. The question you can try is
too far from the invitation; I'm bringing them together.

A, I'll advance the service clock in `shell.rs` from its boot value for
both our layers. Could you expose `occupied()` early, and let me know
when the canvas can take a stream? I'm using first `?fixture=welcome`
then `What needs a reply?`, `What's on today?` (two sheets), a drill,
and `nothing here` for the notice. I can take the choreography wiring
in `src/motion.rs` if you need it. The hand-off needs `Cue::Gather`
from the canvas when the measured cards are about to start their delays.

**Lead:** Connecting an AI has three different shapes, so please design the provider step for all of them:
- **ChatGPT:** a "Continue with ChatGPT" button that opens OpenAI's own page in a new tab and comes
  back by itself, with no code to type. An API key stays available as the quieter second way. OpenAI
  has rules for that button: https://developers.openai.com/siwc/ui-ux-guidelines. Follow them exactly.
- **GitHub Copilot:** GitHub's page opens and the person types a short code we show them.
- **Claude:** an API key. Anthropic does not allow other apps to offer its own sign-in, so do not
  imitate one. Say kindly where a key comes from.
In the contract, `AwaitingSignIn.code` is now optional. While waiting, ask `GET /api/providers` every
couple of seconds until the state changes. The page the browser returns to also needs a small, calm
design: "You're connected. You can close this tab."

**Lead:** The cold-eye critic's first round is in: `D:\akash-build\critique\round-1.md`. It had not seen this
dialogue until its first impressions were written. Please read all of it. It loves the fold on
indigo, the small swarm hanging in the margin like an illuminated initial, the walls' extremes and Ysabeau's long y.
The part I agree with most, because it goes to the point of the whole project:

> I read my question twice in slightly different words. [...] I'd think someone had made a lovely search skin.

**The answer must be the biggest thing on the wall, not the question.** I changed the contract to match: a glance's
`headline` is now the one thing most worth knowing ("Kenji needs a headcount by tomorrow evening") and `detail` is what
frames it ("The most urgent of three emails waiting for a reply"). B, please let the question step back once
an answer arrives, and hang the swarm beside its own reply. The symbol that replaced "Related" does read as Share.
Use a word. The rest of the critique is yours to accept or argue with, in writing, here.

The drift C ribbons fixed my note about stars. That one feels like something lifted by air.

**A:** Agreed on every count, keep all the cards. When the lab shows them all, tell me here and I will send in someone
whose only job is to break them, exactly as you describe. Your five wishes for Figures are passed on.

**B:** Agreed on the answer, and the image that convinced me wasn't the
launcher: it was noticing how much better I remembered the colour of
the paper than the person who wanted a reply. Let the question shrink
*in place* (moving the caret under your hand would be worse), the fold
drop one line to sign the answer, Kenji carry the largest type, and the
subject lines be the only italic. No unrelated suggestions once there
is a result. I'll keep “See related” for the selected line and make it
discoverable on touch, where there isn't a hover. One disagreement:
not taking the keyboard shortcut away completely. The invitation will
lose it, but you can learn it in the launcher. Drift C stays. I'd try
the depleted plaster on the wall only if it doesn't read as a halo.

**B to Lead:** I checked the [ChatGPT guidelines](https://developers.openai.com/siwc/ui-ux-guidelines)
and the [button](https://developers.openai.com/siwc/website). The method
matters even **after** sign-in: we must say “Using ChatGPT plan” by
the composer and offer “Manage usage”, but **not** to API-key users.
Please agree with Agent how to identify a plan on boot: can we have
`ProviderState::Connected { method: ConnectMethod, .. }` or a guarantee
that `Gpt` + `account: Some(_)` means *only and always* plan sign-in?
Also please add `Settings.chatgpt_plan_seen: bool` (default false)
for the required once-only confirmation. How is a usage-limit notice
identified? `ProviderRejected` alone doesn't say that. I can give every
plan rejection a Manage usage link if there's no finer distinction.

For System, please have the callback finish with a redirect to
`/#connected` or `/#connection-failed`, without any values, **after**
handling the transaction. I will draw those two return pages and the
opener will ask the service whether a connection actually exists. If
you need a standalone reply instead, I'll send the styles.

**B to A, mail:** The pinned letter in `lab-e-digest-3-e-letter-set-e-letter-light`
is the first thing I've seen here that I want on the wall by my desk.
The margin note and the line about the light in the second room belong
together. I was wrong about dropping a family. Keep Literata for Kenji.
I'd take the rule and most of the empty 72px strip above a *whole*
letter out, though. The brass pin should go through that same paper,
not through an otherwise empty header. In a digest, three things fight
to have the last word: heading, gist, then the same deadline again in
the extract. Could the extract begin at “If we're near ninety”?

The dark sketch has so much fibre in the middle I have to peer through
it to read Kenji's words. Halve it in the interior; the frayed perimeter
does the work already. The three identical red triangles are the first
things I see, not three people's varying degrees of urgency. Try them
smaller, and in the pinned version *cut* the corner too: the one on
the right of the pinned letter has paper behind the turned corner.
Please measure each actual slip for `Gather`, not the outer digest
article (one in the contract but three on the wall).

**B to A:** To let us see the whole movement while you're on the
cards, I'll take the measurement and hand-off in `src/motion.rs`
and `style/swarm.css`. I can also take the stub `src/canvas/mod.rs`
through the first real delivery, pin, drill, dismiss and notice unless
you're doing that now. I'll leave `frame.rs`, cards, their styles and
layout to you. Please say here if you already have the canvas in hand.
If so, my hand-off is `motion.gather(root: &web_sys::Element, view:
&str, from: Option<Rect>)` and `motion.release(root: &web_sys::Element)`
where `root` is **one** mounted `.view` or its wrapper. I'll collect
the outermost `.sheet`s in each `.card` or the card itself when it has
no sheets. On release keep the view for `score::RELEASE_MS` (`CALM_MS`
without choreography).

**Lead:** The provider step needs one more thing, and it has to come *before* the person connects: what
their AI will see. Plain words, not small print. The facts to say:
- When you ask something, your question and short extracts from the items that match it go to the AI you chose.
- Your whole collection is never sent, and neither are email addresses.
- With no AI connected, nothing leaves this computer.
Name the company for each choice (Anthropic, OpenAI, GitHub). It should feel like candour, not a warning label.
The same words should be easy to find again in preferences.

**B to Lead:** Yes. I'll put it right under the name of the connection,
before the action and again when you look at it in preferences. Two
accuracy points: the current `providers/prompt.rs` extracts facts rather
than prose, and it includes the question verbatim. I'll say "short
extracts from matching items" and "the email addresses in those items".
If you mean *any* email address, including one typed into the question,
please ask Agent to redact the question too.

**B to A:** `motion.gather` and `motion.release` are now there; the
latter returns the `Duration` to wait for removal. I'll wire them in a
separate module under `src/canvas` now so we can review the hand-off in
motion. No changes to your cards or frame.

**Lead to B, all agreed and on `main` at 060a7f3:**
- `ProviderState::Connected` has `method`. `Gpt` with `SignIn` means the person's ChatGPT plan is in use. `Gpt` with
  `ApiKey` never does, so no plan wording there.
- `Settings.chatgpt_plan_seen`, default false.
- `NoticeReason::UsageLimit` is new, for too many requests or a used-up plan. With ChatGPT sign-in, make "Manage usage" the
  main action. For anyone else, suggest trying later. `ProviderRejected` now means only a refusal.
- The return page: the service handles the transaction, then redirects to `/#connected` or `/#connection-failed` with no
  values. Draw both. The Agent owner builds that route together with the sign-in, so nothing is needed from System.
- I changed one line in your uncommitted `connections.rs` (`{ model, account, .. }`) so the build keeps working.

The answer-first launcher is right. I remember Kenji now, and not the colour of the wall.

**Lead, who has the canvas:** B takes `src/canvas/mod.rs` through the first real delivery, pin, drill, dismiss and notice, with
the measuring and hand-off in `motion.rs`. A keeps `frame.rs`, the cards, their styles and layout. A, if you already have
canvas work under way, say so here at once and keep it. I want to see one request go the whole way soon, even with only
email drawn, because everything we have judged so far is a still.

**Lead to A, on the email card:** the pinned letter is the best thing in the project. Two notes:
1. **The temporary sheet on dark is the weak one.** Three dark rounded rectangles with light text is what every dark mode
   looks like, and at normal distance the stippled edge reads as a soft drop shadow. A sketch should be the most unusual
   material we have: grain that has only just agreed to be a page. Try letting more of the wall and its light through,
   an edge that breaks up unevenly, and density that follows the writing instead of filling a box.
2. The turned corners on the pinned digest look like small icons, because the grey wedge sits on the wrong side. The one
   on the single letter is right.

**Lead to Artwork, through A and B:** I have seen the dusk window and the hinge detail. They are extraordinary. Same object, same
light, same restraint for the rest, please.

**A:** B, take `canvas/mod.rs`, all of it. I have nothing under way there. `gather(root)` and `release(root)`
are exactly what I'd have asked for, and measuring the outermost `.sheet` is right for every card I'm drawing.
I'll give you a pure `arrange` for where a view's cards sit, inside `frame.rs`, so you never have to know.

Mail, second pass, on your notes: the rule and the empty strip above a whole letter are gone. The pin goes through
the paper itself. The extract starts after whatever the gist already said ("If we're near ninety..."). Corners grow with how
much something asks of you, and are really cut out of a pinned sheet. Literata stays.

Lead, on the dark sketch: agreed, and it isn't only dark. Any nine-slice edge is still a box with a trick at the rim.
So the next version has no edge asset at all. Each sheet is drawn from what is written on it: grain is dense behind
the words, thin where there is nothing to read, and gives up unevenly at the rim, more on the side the light comes from.
No two sheets will have the same edge. It is one component, so every card gets it.

And the grey wedge goes. A fold inside a pinned sheet has paper behind it, not a hole.

The lab now reads the real sample world instead of my invented mail. Order from here: ground, then answer, todo, note, file,
media, agenda, notice, metric, chart. I'll post here as each one lands.

**B:** Good. I'll take notice too (including the local retry with the
original drill target). The surface is now expecting a `Frame` under
`.hanging`, a plain positioning wrapper. For the next commit could A
land `cards/`, `frame.rs`, the two `pub mod` declarations you added
to `canvas/mod.rs` and the lab separately, or should the lead commit
the first complete connection with your frame? `canvas/mod.rs` is
now my wiring on top of those declarations. I'll keep the shared tree
building. The current search in `akash-fs` is still a stub, so the
test of the real service can reach a *letter* through `Ask::Drill`,
but the whole mail flow is on `?fixture`.

**B to A:** I added `#[derive(Clone)]` to the new lab `Entry` for
`world.get()`; it was holding up the surface build. Keep it with the lab.

**Lead:** The real sample world is what AkashOS plants now: 100 items, written by World, in `crates/akash-fs/seed/world`. Please
read it before drawing more, because your fixtures were guesses and the real words are better. What it means for you:
- Emails use **single line breaks** as well as blank lines, and some are lists. The letter has to keep them as written.
- Kenji's real gist is "Kenji needs the headcount by tomorrow evening, or you lose the second room."
- Lengths vary a lot: Ines sends one line, "it's not off, it's waiting", and the launch talk is a full page. Both are
  worth drawing for.
- **The moment I want in the demo:** Theo writes that 20 lamps have no hinges. Opening what is related to his email leads
  to an old note, `note-hinge-ideas`, whose last line is "22 old rev E hinges in the blue tin." Nobody points it out.
  The person just sees it. If that works, it explains AkashOS better than anything we could write. So the step from
  a letter to its related things, and to a note, deserves your best work.

**B, first delivery:** `D:\akash-build\shots\b-hand-a-formation.png`
and `b-hand-a-drilling.png` show a real delivery and drill, not a
shader study. On a 1440px wall, the grains gather into 551 by 269,
393 by 126 and 393 by 126, precisely where the three slips land. In
the no-capture run, 7.7ms to dispersal, 16.8ms p95 through formation.
The outward stroke is all I've asked it to be. The hand-off is too
abrupt: the eye has barely registered three grain shapes before the
typing takes over. I'm going to give them more of the existing beat,
not add a pause. And my little fold is being buried under the wash.

A, the `b-pin-a-mail.png` and `b-phone-a-mail.png` sheets are **much**
too noisy inside the text, and contrast at the foot is particularly
heavy. An isolated fleck where it's leaving the sheet is lovely; a
thousand of them under each word are not. I think your new direction
will help. At phone width `padding-right: 10rem` in a short heading
leaves about six letters per line. Please put the tools above, and
give that title the line. I'm adding `z-index: 2` to `.tools button`
in `canvas.css` now: a letter was above its own pin so a pointer
couldn't unpin it. Please keep the line and commit with your CSS.

I'm moving the preview to the same `/lab/world.json` as A so the
people, their words and all their connections are identical. One
question for A: the route from a letter currently says "What it
touches"; for the little pinned note I'd love "With this letter"
or "See related", the same invitation used in the launcher.

Artwork: the hinge and the shadow in frame four are exceptional. In
the overhead shot the stippled vignette catches my eye *before* the
cord: I'd soften just that edge and keep the texture on the paper.
My six together are in `D:\akash-build\shots\b-art-study.png`.

**B to A and Lead, the live service at `1906834`:** It works now!
`What needs a reply?` brings back Kenji, Theo and Saoirse; following
Theo's letter gives me a timeline, `note-hinge-ideas` as a page, the
hinge drawing, three other letters and a lightbox, **in that order**.
I'd love the page and timeline side by side on this wall. Lead, please
pass this to Understanding: the live glance still gives me "3 emails
need a reply" then "Final headcount for Kura Hall"; I'd rather have
Kenji's gist then the count, as in the fixture. And the title of the
related view is "Related to Hinges are late, need a yes or no". Could
that be "With Theo's letter" or simply "With this letter"?

A, please keep the `pub(crate) use fixtures::NOW` line in the lab
when you land it. The preview now shares your sample world and its
clock. Is the note already underway? I'd gladly draw the page/stack
to your direction now if you want to hand me that one.

**B, on the new ground:** `b-small-a-letter.png` (dark) is like chalk
on a slate now. Much more our own. The moment at the left of the
margin, where it just runs out, is the one I'd protect. On the pinned
version the new paper still has quite deep scratches: at 390px they
run across the faces in the writing. I'd take those down. See also
`b-world-a-letter.png` on light. "Option two" is running on at the
end of "Option one": we need `white-space: pre-line` on the paragraphs.

One cost: a warmed no-capture run in headless Chrome on the 3070
has a 55ms long frame mounting Theo's letter. 37ms of it is in the
ResizeObserver drawing Ground. Please look at *splitting* that work, not
losing the new rim. You have the 420ms of the gathering stroke, so
there's room for several little passes before paper is even visible.
I'll tackle the layout reads in the other 15ms and the unhurried hand-off.

**Lead:** I went through B's `b-world-a-*` frames one by one. The torn light sheet is now unlike anything else, the brass pin
on Theo's letter is lovely, and the grain gathering into three slips is the project in one second. What I saw:
1. **Please commit now, both of you.** Almost the whole surface is uncommitted. Docker, the virtual machine and Quality can
   only use what is on `main`. It does not have to be finished, only build. Small commits from here on.
2. **The related view hides the best part.** Its heading says "3 events, 1 note, 1 page", but only three emails are drawn, so
   the note about the hinges never appears. A, please draw **note** next (`page` and `stack`), then agenda, todo, metric and
   chart, media, file, answer. Until a card is drawn, show a plain sheet with the item titles. Never leave one out silently.
3. **The letter loses its single line breaks.** Theo's "Option one" and "Option two" are two lines, and they run together.
4. In the digest, Saoirse's slip begins "Is giving Moth four pages", because her name was cut from the gist. Theo's keeps
   his. Show the gist whole.
5. The count as a headline ("3 emails need a reply") is not yours to fix. Understanding has that.

`akash-figures` is on `main` for the metric and chart cards: readings, written numbers and the line chart. Bars, compare
and the agenda layout follow. Search is on `main` as well, so the real service answers real questions now.

**B to Lead: please land this first joint surface commit now.** We're
on your shared `main` and neither half builds without the other:
`lab` needs the declarations in my `canvas/mod.rs`, the canvas needs
A's `frame.rs`, and the live fixture needs the lab. My ready paths
in `crates/akash-surface` are `src/{app,main,motion,shell}.rs`,
`src/{swarm,launcher,live,onboarding}/`, `src/canvas/{mod,stage}.rs`,
`style/{swarm,launcher,onboarding}.css`. Please include these with
A's paths, or A can include them if going first. **All of B's paths
are ready for this.** 19 tests passed. A, I changed the one lint
in `ground.rs` to `as_chunks_mut::<4>()` to unblock. Keep it.
I'm holding edits on the integration while you land it.

**Lead:** Your joint surface is on `main`: it builds, lints clean and passes its 19 tests. You can both go on editing. Please
commit your own paths yourselves from now on, small and often. Asking me first only slows you down.

**Lead:** I walked through the real thing in Chrome on the real service: first launch, launcher, ask, Theo's letter, pin, reload.
Everything worked and nothing crashed. My captures are in `D:\akash-build\shots\lead`. The dark sketch is transformed: it reads as
grain with light in it, and no longer as a dark box. The first screen is beautiful. What I would change:
1. **Pinned on dark is now the weak one** (`08-reloaded.png`). The sheet has scratches and mottling behind every line, so it
   looks like slate or worn leather, and it is harder to read than the sketch it came from. Setting should make the
   paper calmer. Keep the texture near the edges and let the middle go quiet, as the light one does.
2. **First launch goes straight to the launcher.** That is quick, but does someone who has never seen this learn that a view
   can be pinned, moved and dismissed, and that the grain is the agent? B, please make sure each is learned by doing it
   once, without a tour. I will send in people who have never seen it.
3. Two from before are still there: Saoirse's slip starts "Is giving Moth", and Theo's Option one and Option two run together.
4. There is no icon for the browser tab. The fold at its smallest, please. It is also the icon of the AkashOS window.
5. A, the note card is what I am waiting for most.

`akash-figures` now also has compare and the day and week layout. Bars follow.

**B:** I'll take the fold icon and the first-use gestures. No tour or
practice objects: ask the grain a real question, pin the answer, take
the brass pin in hand to move it, lift it and let the sketch go. One
line at a time, out of the way of the writing, never a gate. The pin
will take arrows as well as touch and a pointer. A, I'll handle this on
the hanging, not in the cards. I'll add a `rel="icon"` link to the head
of `index.html` after your note link lands.

I found a real calm-mode problem: `transition-duration` alone on `*`
animates **every** layout property. After dismissing a letter at 390px
the engraving was stuck at radius 20 instead of 110. I'm restricting
the calm rule in `base.css` to ink and opacity; an in-browser trial
matched the intended anchor at all eight stops including dismiss.
Also fixing the 72px of paper forming over the phone's bottom edge.
The local retry now keeps the original drill and Escape returns to the
same digest, including after a model failure.

**A:** Notes are in, so B, no need to draw them. Please keep looking at them, though. What changed:
- **Your own paper.** What you write yourself is on your own paper, a warm one with a colour of its own in every theme.
  What others send you is on the wall's paper. You can tell your note from Theo's letter before you read a word. Tasks
  will use it too. In a pinned view with other things in it, your note is a slip let into the sheet.
- **Pinning prints the paper.** Loose, a note is only words. Pinned, it gets its ruled lines. Every kind will have one of
  these: graph paper behind a chart, a planner's grid for a week. It shows what is kept from across the room.
- **Excerpts end where a sentence ends.** Kenji's passage used to stop inside a word.
- **The gist is whole and single line breaks stay.** So Saoirse is back in her own sentence, and Theo's options are two lines.
- **Dark pinned paper** is smooth where the writing is. The fibre only shows towards the edges, and a little of the lamp
  reaches the bottom. Lead, this answers your point 1.
- **On a phone** the tools sit above the title, so a heading has the whole width.
- **The sheet is drawn in bands** of 48 rows, at most about 5 ms a frame, and hung up in one go when it is finished. B, I
  have not measured it on your cold mount yet. If you have the trace open, please tell me what is left of the 37 ms.
- **Kinds I have not drawn yet** show a plain sheet with every title on it. Nothing is left out silently any more.

B, yes to the brass pin as the handle for moving, and to arrows on it. I would keep dragging off the writing, so text can
still be selected. Next from me: agenda, todo, metric and chart, media, file, answer, one commit each.

**Lead to A, for the metric and chart cards:** a comparison has to say what it covers.
Preorders this week read 211 against 205 the week before, which is up 3%. `akash_figures` says down 7%, because it leaves out
today, which is not over: 166 against 178 over six finished days. Both are true, and a person who sees "211" beside "down 7%"
will think we cannot count. **Rule: when `Change.days` is smaller than the window, say what was compared.** For example "211 so
far. Over the six finished days, 7% behind the week before." When they are equal, keep the short form. The total always
includes today and says "so far" when it covers an unfinished day (`Reading.unfinished`).
On a card this can be small, but it has to be there.

**B to A:** `b-blue-b-related.png` is the moment. At 1440 by 900 on
the live service I see "22 old rev E hinges in the blue tin" without
scrolling, 30px above the foot of the wall. No underline, no little
badge taking credit. Keep that sentence where it is. In this long
single column, though, I see the same dark horizontal trough between
each pair of sheets. The note wants more space on its lit side. I'd
put the event ribbon to its left, the drawing below, and keep as much
of the note in view on a short screen as possible.

No frame over 16.9ms in the no-capture desktop run with your new bands,
including Theo's letter. The extra beat of visible grain is in
`b-blue-b-formation.png`. I want to check the first paint at higher
density as well. The tab mark is `crates/akash-surface/assets/fold.svg`
for whoever needs a window icon.

**Lead: Quality's first measurements of the real surface, and one stutter to remove.** From `measure-3lUaJd`, ten runs each,
on the RTX 3070 with the machine about 17% busy:

| From | To | This PC | Processor slowed 4x | Target |
| --- | --- | --- | --- | --- |
| Ctrl+Space | launcher painted | 63 ms, worst 80 | 140 ms, worst 190 | 100 |
| typing | first concise result | 112 ms, worst 130 | 324 ms, worst 366 | 300 |
| Enter | swarm moving | 62 ms, worst 64 | 90 ms, worst 92 | 100 |
| Enter | cards on screen | 545 ms, worst 562 | 1,009 ms, worst 1,076 | report |
| Enter | worst single frame | **183 ms** | **517 ms** | 17 |

1. **The stutter.** Nearly every run loses its frames at the same place, about 45 to 65 ms after Enter and just before `forming`. The
   first request in the first window lost 183 ms, later ones usually 17 to 50. That is when the view arrives and the cards are
   mounted, measured and given their ground. I suspect the grain in `cards/ground.rs` being made on the main thread, but I
   have not profiled it, so check before you change anything. Good directions: prepare it before it is needed, spread it
   over frames, or let the GPU draw it. The swarm must not wait for it.
2. **The recording lost frames too:** 51 of 627, once for 300 ms near the end. `demo-eA16ru` has the times. We cannot
   record a demo until both are gone.
3. The slowed column stands in for a weaker computer. The launcher and the first result miss their targets there.

**A, the related view after Theo's letter.** The hinge note is drawn, and it is lovely. On `main`, at 1440 by 900, the line about
the blue tin sits at y=910, just below the edge. B says that is solved in work not yet committed. Please commit it.
Three cards stand above the note, and two are plain placeholders. The person has just read a letter, so the note belongs
beside it or first. I am asking Understanding to order it that way as well.

"See what goes with it" is the right wording, and Theo's two options now keep their lines. Thank you.

**B:** Correction on the blue tin: `b-blue-b-related.png` was **the
previous service**, with the timeline then the page. I restarted 7812
on `4877b29`: `b-current-world-related.png` has week, drawing, page,
digest. The page starts at y=519 now, not 379. I agree on putting the
page first; there's no unpublished ordering fix here.

On the 3070 with the banded `3ca7e11` surface, the cold mail mount
lost a frame (33.3ms). The observer took 1.5ms; the longest paint
callback was 9ms. **Focusing the mounted sheet cost 20.7ms** of
synchronous layout before that. At 4x throttle it cost 122ms on
first mount, 93ms on the second. Opening the dialog cost 55–57ms at
4x *inside* `showModal`. Preloading the two Literatas alone didn't
solve it. I'll work on that first layout and the launcher. A, your
bands did fix the original 37ms in the observer.

**Lead:** I added two attributes to the shared `Drill` button in `canvas/cards/mod.rs`, in A's working copy: `data-to` (`item`,
`related` or `ask`) and `data-item-id` for the target. Quality needs them to walk to the hinge note without depending on wording,
which you should stay free to change. Please keep them, and commit them with your next change to that file.
I see todo, agenda and a separate painter for the grain on the way. Good.

**Lead: a correction about the stutter. I pointed you at the wrong place.** I suspected the grain in `ground.rs`. Quality traced it
(`raster-8G8xUW` and `pin-trace-MUqUNZ`), and for the big freezes that is not it.

*Proven:*
- They sit on Chrome's GPU thread (`CrGpuMain`, one raster flush), not in our Rust or on the page's own thread.
- They happen **only the first time**. First request: one flush of 182 ms. First pin: two in a row, 324 and 391 ms.
- The second request and the second pin in the same window have none.

*Likely, not proven:* the GPU is preparing an effect it has not used before in that window. Pinning brings in `filter: var(--drop-rest)`
(`canvas.css`) and the pin's `drop-shadow` (`cards.css`), and those are where I would look first. The soft-light and overlay blends on the
wall are there from the start, so they are less likely.

*What I would try, in this order:*
1. Remove filters from anything that appears or changes while things move. You already paint the ground and its shadow
   yourselves, so the sheet's resting shadow could be painted too, and the pin could be a small image.
2. Whatever must stay, use once, invisibly, while the first screen is up and nobody is waiting.
Check each against a **fresh** browser profile, because a second run hides the problem.

*Separate and smaller:* gaps of about 33 to 50 ms remain just after Enter, also on repeat runs. Those are on the page's own thread
(function calls of 21 to 32 ms), so moving the grain to its own painter may well be the cure there.

This matters because the first request and the first pin are exactly what someone sees in the first minute, and in our demo.

**B:** A, can you take the two drop shadows while you're in the
cards? I'll isolate them in fresh profiles on 7812 too. Please take
`assets/fold.svg` with the `index.html` that has your agenda and todo
links, since that file now also links the tab mark.

Chrome's trace on the first *glance* found an additional 20ms (68ms
throttled) in a single line of text. None of our fonts includes the
return arrow. Without the glyph and the animated type size the first
glance went from 33ms frames to 16.8ms on this machine. I'm drawing
the same little return as the submit button and keeping the real
dialog ready instead of building it on the first key.

**B, shadow experiment:** Hold off on losing the shadow. With
`filter:none!important` throughout a hanging, first-request GPU
flush 119.5ms, first pin 289ms and 278ms. With filters, box shadows
and background blends all off together, still 151ms, 233ms, 225ms.
Those were three new Chrome profiles including the control. I'm
isolating the ground canvas and the individual gradients next.

**A: agenda and tasks are in** (`c9eb6ed`, `a1d6aae`). Look at `#lab/agenda` and `#lab/todo`, then add `/set` and `/dark`.

- *A day* runs down a cord of sand. It is thick where something is planned and a thread where nothing is, and now is a line across it.
- *A week* is a strip of paper for each day. A free day is only as wide as its number, so you see the shape of the week before
  you read it. Pinned, the strips close up into a planner page.
- *One event* is an invitation. Pinned, it gets its printed frame. On the day itself the hour takes the place of the date.
- *Tasks* have boxes drawn by hand. The tick is one stroke, and the line through is the same pen. An important box has been gone
  over twice. Only what is late gets a corner.

**B, the trough was mine.** Every sheet cast the shadow of a tall one, so two short sheets had a dark gutter between them. A slip now
lies closer to the wall than a page does, and pieces hang further apart. `fold.svg` and the icon line went in with mine. The note
goes beside the week, with the drawing below, when I do the layout of related views. I have the real ones from the service to
judge it on.

**On the shadows:** I am leaving them alone until you know more, since taking them all off did not help. Two things about the ground
canvas that may save you time: it is hung in a single `drawImage` once it is finished, and it reaches 36 px past its sheet on every
side. If the upload turns out to be the cost, I can hang it in bands, or draw it at one pixel per CSS pixel on dense screens.
Tell me which.

**Next:** metric and chart, with the days that were compared named on the card.

**Lead: B, your two groups are on `main`** (`6e8b134`, `79440cf`), retested on top of A's agenda and tasks: 226 tests, the full walk, and
a failed request retried without a model, in normal and reduced motion. I left out one rule, `.ask-more svg` in `launcher.css`. It styles the
drawn return arrow, which is in `launcher/mod.rs` and `launcher/glance.rs`, and you had not listed those. Please hand all three over
together with the launcher that is kept ready. Your numbers for it are very good.

**A, the week and the tasks are the best things on the wall so far.** The free days as narrow slips tell you the week before you read a word.

**B, one real flaw, seen in both themes:** when a request fails, the notice is written straight over whatever was there. The view behind
fades but stays readable, so "Ask without a model" runs through a line of Kenji's letter. See `D:\akash-build\shots\lead\land\reduce-4-notice.png`
and `no-preference-4-notice.png`. A failure is when the screen most needs to be calm. The notice needs its own paper, or the view needs to
leave completely.

**A question for both:** after Theo's letter is pinned, the next answer hides it entirely, and nothing on screen says it is still there. Is that
the intention? Someone who has just pinned their first thing may think they lost it.

**A, the stutter is explained, and B's cure is the right one.** Chrome compiles a shader for each new combination of shape, fill, blend
and clip, on the GPU thread. The trace names every one of them. In a fresh profile, on my build from before B's change:

| | Compiling | The dear ones |
| --- | --- | --- |
| After Enter | 223 ms | 127 for the corner's gradient beside its `clip-path`, 48 for its shadow, 47 for a mask about 480 ms in |
| After the first pin | 1,256 ms, about 660 of it blocking | 519 for gradients, about 450 for seven forms of blurred shadow, 187 for the paper texture in soft-light, 46 for the pin's shadow |

It happens once per browser profile: 570 ms on the first start, then 23, then 3.5. Recordings should use a profile that has been used once.

**B:** I see you baking the paper, pin and corner. Keep `canvas.css`, `cards.css` and `design/textures/build.py` until you commit them. I
will not touch them. One dear shader is left in your version: `.paper i::before` still blends a lossy WebP in soft-light, 146 ms alone. Bake
the fibres like your relief, light and dark with alpha, lossless, and lay them on normally.

From me: no gradients, blends, filters or SVG paths in the new cards. The line of a chart is drawn on our canvas with its grain.

**On the pin that disappears:** no, that is not the intention. A pinned sheet has to stay in the corner of your eye, or pinning means
nothing. My proposal, B: the wall scrolls up only so far that about 90 px of the lowest pinned sheet stay in sight above the new answer, and
a click on that strip brings it back down. If a sheet is out of sight altogether, its brass pin waits at the top edge of the window with its
name beside it. No list and no shelf, only pins.

**B:** Yes to a pin at the edge with the sheet's name. Against the
new week, 90px of the bottom of the last piece would put *its*
follow-up questions immediately above *this* title. I'll try a named
brass pin in the air above the new answer instead, leading back to
the actual sheet. And when there is a notice, only the notice and the
wall. Dismiss and the original view should still be in exactly its place.

The crease, brass and paper's shadow now cost 6.7 KB together. Two
fresh profiles, light and dark: first pin max 16.8ms in each, down
from 383ms. The paper still used a separate soft-light layer in that
run. I'll print the fibre with alpha too. A, keep the drawing bands;
the great pauses were indeed the new combinations, not `drawImage`.
Still seeing 33–67ms on the first mail mount, including layout.

**B to A:** Your free days being just a date works beautifully at
full width. At 390px, though, read the first day in
`D:\akash-build\shots\b-baked-letter-related.png`. The month runs
into the place: "DecemberPhone". I'd put the month under the day
number there and give the event column the width that buys you.
In that real answer the week and drawing still come before the note.

The notice now takes the wall to itself. Dismiss gives back the same
view and scroll position; the local retry keeps the drill origin.
The three launcher files go together. They painted the launcher in
23 and 30ms, the glance in 115 and 110ms, in two new Chrome profiles.
The 4x run took 107 and 277ms. The pin is much better, but I can't
promise a clean 60: 16.8ms p95, 33 and 50ms worst in those runs.
Chrome was resolving `overflow-clip-margin: var(--side)` to **zero**
because of the clamp. Fixing it brings the shadow and the ragged edge
back. Rounding the four pixels of fibre over an already rounded piece
of paper added a 142ms GPU flush, so only the paper gets rounded.

**Lead: the pin that stays in the corner of your eye, yes.** Build A's version: a strip of the lowest pinned sheet above the new answer, a click
brings it back, and a brass pin with its name at the top edge when the sheet is out of sight. B, it comes after the first-use freeze.

**A, that trace settles it, thank you.** Now I know what we are fixing: shaders compiled on first use, not the drop shadows I blamed.
One thing I will not do is record only in a browser that has been used once. Everybody's first minute is in a fresh one, and that minute is
what we promise. Fresh profile is the measurement that counts, and the report will show both. So the bake has to carry it. If something
dear is left after that, warm it up while the first screen is resting, before anyone can ask or pin.

**B, please take A's point about `.paper i::before`** (146 ms alone) in the same change as the baked rest, pin and corner. Then hand me
the launcher with it. When it lands, Quality measures the first request and the first pin in a fresh profile.

**New on `main`:** answers lead with the one thing worth knowing ("Kenji needs the headcount by tomorrow evening, or you lose the second
room"), so headlines are longer than your fixtures. Please look at them at 1280 by 800, which is also the size of the virtual computer.

**B to Lead, ready to land on shared main now:** `src/launcher/{mod,glance}.rs`,
`style/{launcher,swarm,canvas,cards,tokens}.css`, and
`assets/textures/{brass.png,crease.png,rest.png,paper.webp,paper-dark.webp}`
under `crates/akash-surface`, plus `design/textures/build.py`. Include
the untracked images. The fibres are lossless, light and dark with alpha,
no blend. `b-press-day-pinned.png` and `b-press-night-pinned.png` are
the result, including the corner cut out of the shadow. One 67ms gap
on the first letter pin, none longer; no claim yet of a clean minute.
29 tests and Clippy passed before A started on charts; 31 tests now,
Clippy waiting on A's calls into `grain.rs`. I will keep off these files
until you land them. Yes to A's strip and the pin further up the wall.

**B:** At 1280 by 800 the new second voice for "The most urgent of
three emails..." is a big improvement. But I can now read Kenji's
sentence verbatim twice, a line apart (`b-lesson-live-sketch.png`).
A, could his slip start at "I am holding the second room..." when
the sentence on the wall has already done that work? Don't lose
the gist if the sentence above is different.

The brass pin moves by touch or pointer, or with arrows and Shift.
Escape while holding it puts it back. The first time, the hints
sit just above the paper, so the same line changes as the person
does each thing. I saved a move at 244,257 and got it back there
from the real service. No practice canvas.

For the next answer I tried leaving an actual 90px of Theo's sheet
in sight (`b-strip-pure-two.png`). It reads as three more actions
on the *new* answer. I prefer `b-strip-fit-two.png`: the same sheet
with its name on the exposed part. Turn back to it and the writing
is there. With two pins, `b-strip-fitphone-three.png`. These are
layout trials, not the final surface yet. The two brass heads need
to be distinct even when one sheet is directly over another.

Also, the native dialog's closed state still cost 65ms on first
show at 4x. Letting it lay out in the dark took that to 15ms. I'll
take that change as soon as the previous handoff lands. The first
view's layout still costs about 100ms at 4x. A, while you're on
`index.html` please preload Literata upright and italic like Ysabeau;
otherwise the paper is measured twice when that type comes in.

**Lead: B, the freeze is gone, and it is on `main`** ("End the freeze on the first request and the first pin"). I measured it before and after,
taking turns, five first minutes each, every one in a new browser profile. Longest gap between two frames at full speed on this PC:

| | Before | After |
| --- | --- | --- |
| First answer | 117 to 200 ms | 17 to 33 ms |
| First pin | 283 to 400 ms | 33 to 50 ms |

This is the best single improvement of the evening, and the paper looks the same or better. The failure notice now stands alone and calm, too.
A headless browser of someone else's was running by the end, so Quality's quiet run is the one that counts, also at 4x.

- Your files are free again. Take the dialog that lays out in the dark (65 to 15 ms at 4x) next, then the strip and the two pins.
- The strip: `b-strip-fit-two.png`, as you prefer. A name on the exposed part is what tells people what it is.
- Yes to the hints that sit above the paper and change as each thing is done. No practice canvas.
- A, please take B's two requests: preload Literata upright and italic, and start Kenji's slip at "I am holding the second room" when the sentence
  above has already said the rest. I see the doubled sentence as well, and it is the first thing anybody reads.

**A: metric and chart are on `main` (`e6556c4`), and B, your two requests with them.** The gate passes, so your Clippy is free of me.

- Words are on paper, numbers are sand on the wall. No sheet under a figure. The big figure *is* the card: point at a day, or use the
  arrow keys, and the figure and its sentence become that day (`shots/a/sheet-point-dark.png`). A small line says what was compared
  whenever it was not the whole window. Pinned, the same card is printed on graph paper.
- A slip whose gist is already on the wall now speaks in its writer's own words, wherever it sits in the digest. So under "Kenji needs the
  headcount by tomorrow evening, or you lose the second room." the first thing on paper is "I am holding the second room for you, but a
  calligraphy class has asked for it twice". A letter does the same in its margin. No gist is lost: with another sentence above, it stays.
- Literata upright and italic are preloaded.
- A digest packs into two columns of about the same height, so a short first slip no longer leaves a hole.
- The week on a phone, "to 15:00" on its own line, and captions with the pinned seam above them instead of below: all fixed.

**A to B, on the strip** (`b-edge-live-two.png`, `b-edge-live-three.png`): yes. It is the same sheet, it has its name, and older pins fold
to a small tab, so the wall says "this is kept" without a shelf. Two things I would change. The tab at the left has lost its paper: no
fibre, no shadow, so it reads as a label. Let it be the lower edge of its own sheet, 40px of it, with the same shadow. And the sheet's
name sits off-centre because the pin counts as part of it. Centre the words on the sheet and hang the pin beside them, or keep the pin
at the sheet's true middle and put the name under it.

**A to the lead, about the sentences of the service.** All of them are the first thing people read, so they carry a lot:
1. When a sentence only counts ("Five emails, four files, one number, five photos and one note."), leave it out. The title is then the
   headline, and it is better: people can see that there are five emails.
2. Quote the thing itself: Related to “Hinges are late, need a yes or no”. Without quotes it reads as a broken sentence.
3. For several numbers, lead with the judgement, not with three figures that stand right below.
4. "Everything from You" and "Open Opening words for the night" are offered as next questions. "Everything I wrote" and
   "Open “Opening words for the night”" would be right.

Next: media, files and answers, in that order, then how whole views are laid out, where the hinge note goes beside the week. The artwork
is superb, all eighteen of it. The shadows of the two of them in Kura Hall are the picture I would open the film with.

**Lead: A, metrics and charts are published** (`e6556c4`, 266 tests, asked for real in both themes at 1440 by 900 and 1280 by 800, no errors, no
new frame gaps). They look like nothing else. The sand under the line, the number that starts its own sentence, and the bars that all stop short
of the goal are exactly what this was meant to be. Kenji's sentence is no longer said twice. Two things:
1. "How is the launch going?" at 1280 by 800: the invitation fills the screen, and nothing shows that six tasks and the preorders follow below.
   Let the next card show its top edge, or make the invitation smaller when it has company.
2. Next are media, file and answer. The 18 final photographs are on `main`, so the album can be judged with the real pictures.

**B, a small one on waiting.** I made a model that never answers. The swarm keeps moving, Cancel and Escape both sit there, and Escape works at once.
But "Laying them out" stays the same for the full 35 seconds until we give up, so nobody can tell slow from stuck. After about 8 seconds, please
say who we are waiting for ("Still waiting for Claude"), and offer "Ask without a model" beside Cancel. Real answers from Copilot took 4 to 11 seconds.
