# The sample world

AkashOS ships with a small invented life, so it works offline with no accounts.
Everyone and everything here is fictional. Addresses end in `.example`.

**You** run a two-person design studio called Small Hours. In nine days you launch
**Moth**, a paper-and-brass lamp that follows the daylight outside, at Kura Hall in
Tokyo. It is going well, with a few things that genuinely need you today.

## People
| Name | Who | Address |
| --- | --- | --- |
| Noor Haddad | Co-founder, runs operations | noor@smallhours.example |
| Kenji Mori | Events at Kura Hall, Tokyo | kenji@kurahall.example |
| Theo Lindqvist | Lamp electronics engineer | theo@lindqvist.example |
| Ines Duarte | Photographer | ines@duarte.example |
| Saoirse Quinn | Editor at *Slow Objects* magazine | saoirse@slowobjects.example |
| Priya Raman | Advisor and first investor | priya@raman.example |
| Dad | Family | dad@family.example |

## Facts the data must agree with
Days are relative to the day the world is planted. D0 is today, D+9 is the launch.
Ids below are fixed. Tests and demos rely on them.

### Email (about 24, most of it quiet)
Exactly **four** matter now (`importance: high`), and exactly **three** of those need a reply:

| Id | From | What |
| --- | --- | --- |
| `email-venue-headcount` | Kenji | Needs the final headcount by tomorrow evening or the second room is released. Unread, needs reply, D0 |
| `email-brass-delay` | Theo | Brass hinges are four days late. Asks: ship the 40 finished lamps by air, or wait? Unread, needs reply, D0 |
| `email-press-embargo` | Saoirse | Wants three images and a quote for a feature, within three days. Needs reply, D-1 |
| `email-investor-note` | Priya | Loved the preorder numbers, offers an introduction to a Kyoto retailer. No reply needed, D-1 |

The rest are normal or low: newsletters, receipts, shipping notices, Dad's garden
photos, a thread with Ines about picks, travel confirmations.

### Metrics (90 daily points ending D0)
| Id | Title | Unit | Story |
| --- | --- | --- | --- |
| `metric-preorders` | Moth preorders | count, sum | Climbing. Biggest day is D-12, after *Slow Objects* linked to it |
| `metric-revenue` | Preorder revenue | currency USD, sum | Follows preorders at 240 each |
| `metric-visits` | Site visits | count, sum | Spike on D-12, higher plateau after |
| `metric-conversion` | Visit to preorder | percent, mean | Dips D-6 and D-5 when checkout broke, then recovers |
| `metric-subscribers` | Newsletter readers | count, last | Steady growth |
| `metric-sleep` | Sleep | hours, mean, goal 7.5 | Slipping over the last ten days |
| `metric-focus` | Focus time | hours, mean, goal 4 | A weekly rhythm: three strong days and one thin one, which falls on D0. No weekday is named, because the data always ends today |
| `metric-rating` | Owner rating | rating of 5, mean | Holds near 4.8 |

### Media (18 images)
| Album | Ids | What |
| --- | --- | --- |
| Moth, final shots | `media-moth-01` to `-06` | The lamp: glowing on a table, hinge detail, paper grain, off, in a window at dusk, from above |
| Kura Hall visit | `media-kura-01` to `-04` | Timber hall, long shadows, doorway, the second room |
| Paper and light | `media-study-01` to `-05` | Abstract studies of light through paper |
| Kamakura weekend | `media-kamakura-01` to `-03` | Sea, a hillside path, evening train window |

### Todos (about 16)
Projects: Tokyo launch, Studio, Home. Two are overdue, three are due today:
`todo-headcount` (today), `todo-press-images` (today), `todo-call-dad` (today),
`todo-invoice-ines` (overdue), `todo-passport-photo` (overdue). A few are done.

### Files (about 10)
`file-tokyo-deck` "Moth, Tokyo launch" is the deck made for the Tokyo launch: 24
slides, last edited D-2. There is an older, similar `file-studio-deck` (credentials
deck, D-70) that must rank below it. Also `file-launch-budget` (spreadsheet),
`file-kura-contract` (PDF), `file-kura-floorplan` (PDF), `file-press-kit`,
`file-hinge-drawing`, `file-care-card`, `file-preorder-list`, `file-brand-notes`.

### Notes (about 10)
Include `note-launch-talk` (opening words for the night), `note-hinge-ideas`,
`note-kura-visit`, `note-pricing`, `note-dad-birthday`, `note-reading`.

### Events (about 12)
Include `event-noor-checkin` (D0, 10:00), `event-theo-call` (D0, 14:30),
`event-dentist` (D+2), `event-flight-tokyo` (D+6), `event-kura-setup` (D+8),
`event-moth-launch` (D+9, 18:30 to 21:00, Kura Hall).

### Connections
Link things the way they are linked in life: the headcount email to the launch
event, the contract, the floor plan and `todo-headcount`; the press email to the
final shots, the press kit and `todo-press-images`; the brass email to the hinge
drawing, `note-hinge-ideas` and the Theo call; the deck to the launch event and talk.

## Voice
People write the way people write: short, warm, specific, a little uneven. No
lorem ipsum, no "I hope this email finds you well", nothing that sounds generated.
