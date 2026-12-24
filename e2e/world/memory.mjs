// The service as one window sees it: one project, and what is changed in the window is
// remembered only here. Needs a service with a project.
import assert from "node:assert/strict";

/// `change` may give the project another name, sentence or question before the window reads
/// it. `runs` are agents that seem to work in it: they arrive over the shared stream, and
/// nothing really runs. `appear(page, runs)` brings others later. Every file has the `lines`
/// that are given.
export function memory({ text = 15, change = () => {}, runs = () => [], lines = null } = {}) {
  const kept = { view: null, answers: [], text, project: null };
  const keep = (path, request) => {
    if (path === "/api/world/view") kept.view = request.postDataJSON();
    else if (path.startsWith("/api/canvas/")) kept.answers = [request.postDataJSON()];
    else return path === "/api/setting" ? { status: 503 } : null;
    return { status: 204 };
  };
  kept.before = async page => {
    await page.exposeFunction("runsOfThisTest", () => runs(kept.place));
    await page.addInitScript(join);
    await page.route("**/api/**", async route => {
      const [request, { pathname }] = [route.request(), new URL(route.request().url())];
      if (pathname === "/api/stream") return route.continue();
      const changed = request.method() === "GET" ? null : keep(pathname, request);
      if (changed) return route.fulfill(changed);
      if (pathname === "/api/canvas") return route.fulfill({ json: kept.answers });
      const response = await route.fetch().catch(() => null);
      if (!response) return route.abort();
      if (!response.headers()["content-type"]?.includes("json")) return route.fulfill({ response });
      // The window can be closed while the service is still answering.
      let body = await response.text().catch(() => null);
      if (body === null) return route.abort().catch(() => {});
      if (lines && pathname === "/api/live/read") body = JSON.stringify({ ...JSON.parse(body), text: `${lines.join("\n")}\n` });
      if (body.includes('"text_size"')) body = body.replace(/"text_size":\d+/g, `"text_size":${kept.text}`);
      if (pathname === "/api/world") {
        const projects = JSON.parse(body).places.filter(place => place.project);
        const place = projects.find(place => place.standing.line.includes("changed")) ?? projects[0];
        assert.ok(place, "These tests need a service with a project");
        change(place);
        kept.project = place.id;
        kept.place = place;
        body = JSON.stringify({ places: [place], view: kept.view });
      }
      return route.fulfill({ response, body });
    });
  };
  kept.appear = (page, runs) => page.evaluate(runs => window.appear(runs), runs);
  return kept;
}

export const minute = 60_000;

/// An agent as the service would tell about it: still at its work, ready with it, or with all
/// of it put in.
export function agent(place, name, state, said) {
  const now = Date.now();
  return {
    run_id: `run-${name}`,
    name,
    project_id: place.project,
    project: place.name,
    under: null,
    shares: null,
    task: "Find out why the last night's tide is missing",
    about: null,
    may_change: { is: "everything" },
    others: 0,
    by: { agent: "model", provider: "copilot", model: "a-model" },
    state,
    cut_off: false,
    refused: false,
    stuck: null,
    since_ms: now - 4 * minute,
    because: state === "ready" ? "It is done, and nobody has looked at it yet." : "It is working.",
    started_ms: now - 20 * minute,
    question: null,
    earlier: [],
    messages: [],
    saying: state === "working" ? said : null,
    report: state === "working" ? null : said,
    seen: false,
    last: { seq: 7, at_ms: now - minute, kind: "said", text: "Said something", path: null, said },
    steps: 7,
    read: 5,
    changed: 2,
    left_out: 0,
    made: 0,
    newest: null,
    can_undo: state === "applied",
  };
}

/// Runs in the page. The stream stays the service's own, but its agents are the test's.
function join() {
  const ask = window.fetch;
  window.fetch = async (...question) => {
    const answer = await ask(...question);
    const address = new URL(question[0].url ?? question[0], location.href);
    if (address.pathname !== "/api/stream" || !answer.ok) return answer;
    const runs = await window.runsOfThisTest();
    let rest = "";
    let cursor = 0;
    const lines = new TransformStream({
      start: out => {
        window.appear = runs => out.enqueue(`${JSON.stringify({ source: "runs", cursor: ++cursor, runs, present: null })}\n`);
        window.appear(runs);
      },
      transform: (text, out) => {
        const all = (rest + text).split("\n");
        rest = all.pop();
        for (const line of all) if (!line.includes('"source":"runs"')) out.enqueue(`${line}\n`);
      },
    });
    const body = answer.body.pipeThrough(new TextDecoderStream()).pipeThrough(lines).pipeThrough(new TextEncoderStream());
    return new Response(body, answer);
  };
}
