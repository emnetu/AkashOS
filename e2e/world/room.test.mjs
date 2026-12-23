// Everything that can be pressed has a spot of its own: nothing else to press and no text
// lies there, and nothing covers it. Needs a service with a project that has changes.
//
//   node --test e2e/world/room.test.mjs
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { crowded } from "./crowded.mjs";
import { memory } from "./memory.mjs";
import { browser, clean, open, ready, still } from "./window.mjs";

let chrome;
before(async () => {
  chrome = await browser();
});
after(() => chrome?.close());

const minute = 60_000;

/// One agent is done and waits for a review, another one works and has much to say.
function agents(place) {
  const now = Date.now();
  const agent = (name, state, said) => ({
    run_id: `run-${name}`,
    name,
    project_id: place.project,
    project: place.name,
    task: "Find out why the last night's tide is missing",
    about: null,
    may_change: { is: "everything" },
    by: { agent: "model", provider: "copilot", model: "a-model" },
    state,
    cut_off: false,
    since_ms: now - 4 * minute,
    because: state === "ready" ? "It is done, and nobody has looked at it yet." : "It is working.",
    started_ms: now - 20 * minute,
    question: null,
    saying: state === "working" ? said : null,
    report: state === "ready" ? said : null,
    seen: false,
    last: { seq: 7, at_ms: now - minute, kind: "said", text: "Said something", path: null, said },
    steps: 7,
    read: 5,
    changed: 2,
    left_out: 0,
    can_undo: false,
  });
  return [
    agent("Cedar", "ready", "The night's tide is back, and a test keeps it there."),
    agent("Juniper", "working", "I'm reading how the station counts its hours in winter, because the tables disagree about the night on which the clocks go back."),
  ];
}

function stands(place) {
  place.name = "The lighthouse at the end of the northern breakwater, with its tables";
  place.standing = {
    line: "Nine files changed on night-tide-with-winter-hours. Cedar is done and wants you to look at what it changed.",
    since_ms: Date.now() - 25 * minute,
    pace: "working",
    needs: [{
      id: "need-cedar",
      asks: "Cedar has changed 2 files and is done. Should they go into the project?",
      since_ms: Date.now() - 4 * minute,
      by_ms: null,
      holds_up: ["Cedar"],
      from: { from: "run", run: "run-Cedar" },
      offers: [{ label: "Review it", effect: "Shows what it changed.", way_back: true, deed: { do: "review_run", run: "run-Cedar" } }],
    }, {
      id: "need-key",
      asks: "Pictures are waiting for a key. Should the project carry on without them until you have one?",
      since_ms: Date.now() - 50 * minute,
      by_ms: null,
      holds_up: ["Juniper", "Rowan", "Alder"],
      from: { from: "akash_os" },
      offers: [
        { label: "Carry on without pictures", effect: "The work goes on, and pictures come later.", way_back: true, deed: { do: "not_possible", what: "carry on without pictures" } },
        { label: "Wait for the key", effect: "Three agents stay where they are.", way_back: true, deed: { do: "not_possible", what: "wait for the key" } },
      ],
    }],
  };
}

/// What one does, and what has to stand in the window as a whole then.
const steps = [
  ["with everything in view", async () => {}, { whole: ".w-far" }],
  ["in the project", async (page, kept) => {
    await page.locator(`[data-testid="place-card"][data-id="${kept.project}"] button`).first().click();
    await page.locator("[data-testid=place] .w-agents-project-line").waitFor();
    await page.locator("[data-testid=place] .w-work-change").first().waitFor();
  }, { whole: ".w-head" }],
  ["at what needs someone", async page => {
    await page.keyboard.press("F8");
    await page.locator("[data-testid=place] [data-testid=need]").first().waitFor();
  }, { whole: ".w-need" }],
  ["with what changed beside it", async page => {
    await page.keyboard.press("Escape");
    await still(page);
    await page.keyboard.press("Control+h");
    await page.locator("[data-testid=thing][data-loose]").first().waitFor();
  }],
  ["with a file open", async page => {
    await page.keyboard.press("Escape");
    await still(page);
    await page.locator("[data-testid=place] button.w-work-change").first().click();
    await page.locator("[data-testid=place] .w-work-file").first().waitFor();
  }],
  ["with settings beside it", async page => {
    await page.keyboard.press("Control+,");
    await page.locator("[data-testid=thing][data-loose]").first().waitFor();
  }],
  ["while asking", async page => {
    await page.keyboard.press("Control+k");
    await page.keyboard.type("find");
    await page.locator('[data-testid="entry"]').first().waitFor();
  }, { above: ".w-ask-more" }],
];

for (const [width, height] of [[1280, 720], [1440, 900], [1920, 1080], [3440, 1440]]) {
  for (const text of [15, 22]) {
    test(`Whatever can be pressed has a spot of its own: ${width} by ${height}, text ${text}`, async () => {
      const kept = memory({ text, change: stands, runs: agents });
      const page = await open(chrome, { width, height, hash: "#next", before: kept.before });
      await ready(page);
      const found = [];
      for (const [where, go, look] of steps) {
        await go(page, kept);
        await still(page);
        if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}\\room-${width}-${text}-${where.replaceAll(" ", "-")}.png` });
        found.push(...(await crowded(page, look)).map(one => `${where}: ${one}`));
      }
      assert.deepEqual(found, []);
      clean(page);
      await page.context().close();
    });
  }
}
