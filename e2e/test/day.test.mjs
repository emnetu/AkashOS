import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import test from "node:test";
import { enterWindow, origin, ProtocolError, withWindows } from "../contract.mjs";
import { file, findInProject, NotBuilt, projectName, standing, word } from "../day-project.mjs";
import { checkStep, dayHtml } from "../day.mjs";

const project = { name: projectName, place: "the-place", project_id: "the-project" };
const boot = { live: { projects: [project] } };

function service(t, reply, check) {
  const value = () => randomBytes(32).toString("base64url");
  t.mock.method(globalThis, "fetch", async (url, { headers, body }) => {
    const path = new URL(url).pathname;
    if (path === "/api/enter") return Response.json({ proof: value() });
    if (path.startsWith("/api/live/")) {
      assert.equal(headers.Origin, origin);
      assert.equal(JSON.parse(body).project_id, project.project_id);
    }
    return reply(path, body && JSON.parse(body));
  });
  return withWindows(value, async () => {
    await enterWindow();
    await check();
  });
}

test("a place must describe the actual project and not call a partial scan clean", async t => {
  let line = "Some files couldn't be compared.";
  await service(t, path => {
    if (path === "/api/world") return Response.json({ places: [{
      id: project.place, name: project.name, project: project.project_id, standing: { line, pace: "quiet" },
    }] });
    assert.equal(path, "/api/live/repository");
    return Response.json({ branch: "day", partial: true, changes: [] });
  }, async () => {
    assert.equal(await standing(boot), line);
    line = "Everything is committed on day.";
    await assert.rejects(standing(boot), /Standing disagrees/);
  });
});

test("project search follows empty pages and checks every matching line across files", async t => {
  const other = "src/other.rs";
  const page = (matches, cursor = null) => Response.json({ matches, cursor, partial: false });
  await service(t, (path, body) => {
    if (path === "/api/live/search/more") {
      assert.equal(body.cursor, 2);
      return page([{ kind: "text", path: other, line: 8, snippet: word },
        { kind: "text", path: file, line: 3, snippet: word }]);
    }
    assert.equal(path, "/api/live/search");
    return body.kind === "name" ? page([{ kind: "name", path: file }]) : page([], 2);
  }, async () => {
    const lines = [`${file}:3`, `${other}:8`];
    assert.deepEqual(await findInProject(boot, lines), { matches: 2, files: 2, partial: false });
    await assert.rejects(findInProject(boot, [...lines, `${other}:9`]), /differ from git grep/);
  });
});

test("missing routes are different from failed service calls", async t => {
  let status = 404;
  await service(t, () => new Response(null, { status }), async () => {
    await assert.rejects(findInProject(boot, []), NotBuilt);
    status = 500;
    await assert.rejects(findInProject(boot, []), /HTTP 500/);
  });
});

test("a service answer cannot earn an interface pass or hide a failed interaction", async () => {
  const missing = () => { throw new NotBuilt("No named control."); };
  const service = () => "Found the file.";
  const click = () => "Opened the file.";
  for (const [probe, interact, expected] of [
    [missing, missing, "not built yet"],
    [service, missing, "service only"],
    [service, click, "works"],
    [service, () => { throw new Error("The click failed"); }, "fails"],
    [() => { throw new ProtocolError("HTTP 500"); }, click, "fails"],
  ]) {
    const row = { status: "not built yet" };
    await checkStep(row, probe, interact);
    assert.equal(row.status, expected);
    assert(row.ms >= row.serviceMs && row.serviceMs >= 0);
    assert(row.seen && row.service);
  }
});

test("a failed navigation preserves safe observations, not driver URLs, in both reports", async () => {
  const marker = randomBytes(32).toString("base64url");
  const row = { step: 1, task: "Project", pictures: ["01-place.png"] };
  await checkStep(row, () => "A < B", () => { throw new Error(`${origin}/#enter=${marker}`); });
  const report = { revision: "revision", binarySha256: "build", steps: [row] };
  const html = dayHtml(report, import.meta.dirname);
  assert.equal(row.status, "fails");
  assert(!JSON.stringify(report).includes(marker) && !html.includes(marker));
  assert.match(html, /A &lt; B/);
  assert.match(html, /<img src="file:[^"]+01-place\.png"/);
});
