# Surface hooks for Quality

Use these exact `data-testid` values on the real controls/content, not hidden
copies. No test mode, artificial delays, extra UI or changes to the visuals.
Only the active step should be actionable. Labels, layout and CSS can change.

| `data-testid` | Element and observable state |
| --- | --- |
| `onboarding` | Single first-run screen. |
| `provider-step` | Provider choice on the first-run screen, before any sign-in. |
| `provider-local` | Continue locally without connecting an account. |
| `canvas` | Ready workspace, also visible with no pinned views. |
| `launcher` | Visible launcher panel opened by Ctrl/Cmd+Space. |
| `launcher-input` | Focused input. Typing requests a glance; Enter submits. |
| `glance` | Actual concise result, not a skeleton. `data-query` = the input string that produced this accepted result. |
| `swarm` | Drawing element or its wrapper. `data-renderer` = `starting`, `webgl2` or `still`. `data-phase` = `idle`, `dispersing`, `forming` or `settled`. |
| `view` | One per generated or restored view. `data-view-id` = `ViewSpec.id`, `data-pinned` = `true` or `false`, `data-provenance` = `local` or `model`. |
| `card` | Inside `view`, with `data-kind` = wire `CardKind` (e.g. `email`, `chart`). |
| `item` | Inside a card, `data-item-id` = wire id, one per displayed item. |
| `drill` | The button that dispatches `DrillTarget`. Put `data-to` = `item`, `related` or `ask` on the button itself. Set its `data-item-id` to the target id for `item` and `related`; omit it for `ask`. A drill produces a new `view` id. |
| `pin` | Pin control inside the view it acts on. Switch `data-pinned` on save. |
| `notice` | Visible designed error, including stream loss and surface validation failure. `data-reason` = snake_case `NoticeReason` (use `internal` for transport loss if needed). Include real title and detail text. |

Set swarm phases **at draw time**: `dispersing` on the first frame with
changed particles after submission, `forming` when gathering starts, `settled`
when the transition is complete. Don't mark motion merely on input or fetch.
Keep each state through its displayed frame; change the attribute only on
transitions. `settled` may return to `idle`. Test with full motion enabled.
Mount a `view` with its real cards, not while still waiting for data.

The email dry run starts on a fresh world, continues locally, asks
"What needs a reply?", opens Theo's letter with `data-to="item"` and
pins it. For the longer recording the letter's `data-to="related"` drill
opens related items. Both buttons target `data-item-id="email-brass-delay"`;
look for `note-hinge-ideas` in the resulting view, not on the related button.
A card wrapper without the item's visible content is not a result.
No credentials or model claims.
Quality observes normal DOM and browser timings; no JS driver API is required.
