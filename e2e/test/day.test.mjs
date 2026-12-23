import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import test from "node:test";
import { enterWindow, origin, ProtocolError, withWindows } from "../contract.mjs";
import { checkLabCopy, labContainers, terminalScreen } from "../day-lab.mjs";
import { servicePractice } from "../day-practice.mjs";
import { currentStanding, file, findInProject, NotBuilt, projectName, standing, word } from "../day-project.mjs";
import { checkProjectAnswer } from "../day-question.mjs";
import { serviceExplanation, serviceHistory, terminalRefusal } from "../day-system.mjs";
import { checkStep, dayHtml } from "../day.mjs";
import { checkDiff, edits, serviceConflict } from "../day-work.mjs";
import { use } from "../day-ui.mjs";
import { projectStandIn } from "../service.mjs";

const project = { name: projectName, place: "the-place", project_id: "the-project" };
const boot = { live: { projects: [project] } };

function service(t, reply, check) {
  const value = () => randomBytes(32).toString("base64url");
  t.mock.method(globalThis, "fetch", async (url, { headers, body, method }) => {
    const { pathname: path, searchParams } = new URL(url);
    if (path === "/api/enter") return Response.json({ proof: value() });
    if (/^\/api\/(live\/|run\/|stream$)/.test(path)) assert.equal(headers.Origin, origin);
    if (path.startsWith("/api/live/")) assert.equal(JSON.parse(body).project_id, project.project_id);
    return reply(path, body && JSON.parse(body), method, searchParams);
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

test("a restarted project can be silent until the first scan reports the saved edits", async t => {
  let scanned = false;
  const changed = "2 files changed on day.";
  await service(t, path => {
    assert.equal(path, "/api/world");
    const line = scanned ? changed : "";
    scanned = true;
    return Response.json({ places: [{
      id: project.place, name: project.name, project: project.project_id, standing: { line, pace: "quiet" },
    }] });
  }, async () => assert.equal((await currentStanding(project)).line, changed));
});

test("project search follows empty pages and checks every matching line across files", async t => {
  const other = "src/other.rs";
  const page = (matches, cursor = null) => Response.json({ matches, cursor, partial: false });
  await service(t, (path, body) => {
    if (path === "/api/live/search/more") {
      assert.equal(body.cursor, 2);
      return Response.json({ matches: [{ kind: "text", path: other, line: 8, snippet: word },
        { kind: "text", path: file, line: 3, snippet: word }], partial: true, cursor: null });
    }
    assert.equal(path, "/api/live/search");
    return body.kind === "name" ? page([{ kind: "name", path: file }]) : page([], 2);
  }, async () => {
    const lines = [`${file}:3`, `${other}:8`];
    assert.deepEqual(await findInProject(boot, lines),
      { matches: 2, files: 2, namesPartial: false, textPartial: true });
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

test("a step needs both proofs and never retries a broken interaction as service only", async () => {
  const missing = () => { throw new NotBuilt("No named control."); };
  const found = () => "Found the file.";
  const broken = () => { throw new ProtocolError("HTTP 500"); };
  for (const [interact, fallback, expected] of [
    [missing, missing, "not built yet"],
    [missing, found, "service only"],
    [missing, broken, "fails"],
    [async confirm => { await confirm(found); return "Opened the file."; }, null, "works"],
    [async confirm => { await confirm(found); return missing(); }, null, "service only"],
    [async confirm => { await confirm(found); throw new Error("The click failed"); }, found, "fails"],
    [() => "Opened the file.", found, "fails"],
  ]) {
    const row = { status: "not built yet" };
    await checkStep(row, interact, fallback);
    assert.equal(row.status, expected);
    assert(row.seen);
    if (expected !== "fails") assert(row.service && row.serviceMs >= 0);
  }
});

test("a missing review after a real answer does not start another agent as a fallback", async () => {
  const row = {};
  let replayed = false;
  await checkStep(row, async (_confirm, probe) => {
    await probe(() => { throw new NotBuilt("No review route."); });
  }, () => {
    replayed = true;
    return "Another run.";
  });
  assert.equal(row.status, "not built yet");
  assert.equal(row.service, "No review route.");
  assert(!replayed);
});

test("a project answer must read the cited file and quote the declaration at its real line", () => {
  const source = "const WORKDAY: (i64, i64) = (9, 17);";
  const run = {
    project_id: project.project_id, run_id: "timetable", state: "ready", read: 1, changed: 0,
    task: "In this project, what hours does the timetable show even when nothing is planned?",
    report: "The timetable always includes 09:00 to 17:00.", may_change: { is: "nothing" },
    by: { agent: "model", provider: "copilot", model: projectStandIn },
  };
  const detail = { run, read: [{ path: file }], changed: [] };
  const place = { path: file, first_line: 2, line: 3, lines: ["", source] };
  const review = {
    run_id: run.run_id, files: [], blocks: [], outdated: [], wanted: [],
    handed: { found: [{ says: "WORKDAY fixes the minimum range.", place }] },
  };
  const check = () => checkProjectAnswer(project.project_id, `// Timetable\r\n\r\n${source}\r\n`, detail, review);
  assert.equal(check(), 3);
  place.line = 2;
  assert.throws(check, /does not cite/);
  place.line = 3;
  place.lines[1] = source.replace("17", "18");
  assert.throws(check, /does not cite/);
  place.lines[1] = source;
  detail.read[0].path = "other.rs";
  assert.throws(check, /one file read/);
  detail.read[0].path = file;
  run.may_change.is = "everything";
  assert.throws(check, /read-only/);
});

test("no hidden save shortcut substitutes for a missing control", async () => {
  let pressed;
  const page = { getByText: () => ({ filter: () => ({ count: () => 0 }) }),
    keyboard: { press: key => { pressed = key; } } };
  await assert.rejects(use(page, { isVisible: () => false }, "Save", { key: "Control+s", hint: /Ctrl S/ }),
    /No visible Save/);
  assert.equal(pressed, undefined);
});

test("Windows requires the specific worker refusal and no terminal session", async t => {
  let message = "The isolated terminal is unavailable for this project.";
  const terminals = [];
  await service(t, (path, body) => {
    if (path === "/api/boot") return Response.json({ live: { terminals } });
    assert.equal(path, "/api/live/terminal/open");
    assert.deepEqual(Object.keys(body).sort(), ["project_id", "size"]);
    return Response.json({ message }, { status: 503 });
  }, async () => {
    await terminalRefusal(boot);
    terminals.push({});
    await assert.rejects(terminalRefusal(boot), /started despite/);
    message = "The workspace is busy. Try again in a moment.";
    await assert.rejects(terminalRefusal(boot), /did not explain/);
  });
});

test("the Linux day refuses an unexpected copy, remote or container bind", () => {
  const revision = "f".repeat(40);
  const copy = `/home/person/${projectName}`;
  const details = ["1000", copy, copy, "true", revision, "day"].join("\n");
  checkLabCopy(revision, details);
  assert.throws(() => checkLabCopy("a".repeat(40), details), /day copy/);
  assert.throws(() => checkLabCopy(revision, `${details}\norigin`), /day copy/);
  assert.throws(() => checkLabCopy(revision, `${details}\n M README.md`), /day copy/);
  const row = (id, dest) => `${id.repeat(64)} sha256:${"a".repeat(64)} true ${copy}:${dest}`;
  const containers = [row("1", `/projects/${projectName}`), row("2", "/work")].join("\n");
  assert.equal(labContainers(containers).tools, "2".repeat(64));
  assert.throws(() => labContainers(containers.replace(copy, "/home/person")), /bound only/);
  assert.throws(() => labContainers(`${containers}${copy}:/other`), /bound only/);
});

test("a terminal reload must return the very same session and full alternate screen, not scrollback", async t => {
  const terminal = { project_id: project.project_id, session_id: "first" };
  const event = { source: "terminal", session_id: terminal.session_id, type: "screen", full: true,
    alternate: true, rows: [{ runs: [{ text: "pub struct " }, { text: "HourTick {" }] }] };
  await service(t, (path, body) => {
    if (path === "/api/boot") return Response.json({ live: { terminals: [terminal] } });
    assert.equal(path, "/api/stream");
    assert.deepEqual(body, { terminals: [{ session_id: "first", after: 0 }] });
    return new Response(`${JSON.stringify(event)}\n`);
  }, async () => {
    const check = () => terminalScreen(project.project_id, "first", "pub struct HourTick {", true);
    await check();
    event.alternate = false;
    await assert.rejects(check(), /full screen/);
    event.alternate = true;
    event.scrollback = event.rows;
    event.rows = [];
    await assert.rejects(check(), /current rows/);
    terminal.session_id = "second";
    await assert.rejects(check(), /session changed/);
  });
});

const repo = { original: "use crate::Clock;\n/// One column.\npub struct Day;\n" };

test("a conflict must return the exact unsaved text and leave the other writer's version intact", async t => {
  let disk = { text: repo.original, revision: "0" };
  let loseDraft = false;
  await service(t, (path, body) => {
    assert.equal(body.path, file);
    if (path === "/api/live/read") return Response.json(disk);
    assert.equal(path, "/api/live/save");
    if (body.revision !== disk.revision) {
      return Response.json({ current: disk, proposed: loseDraft ? "" : body.text }, { status: 409 });
    }
    disk = { text: body.text, revision: String(Number(disk.revision) + 1) };
    return Response.json(disk);
  }, async () => {
    await serviceConflict(boot, repo);
    assert.equal(disk.text, edits(repo.original).incoming.text);
    disk = { text: repo.original, revision: "0" };
    loseDraft = true;
    await assert.rejects(serviceConflict(boot, repo), /preserve both versions/);
  });
});

test("a diff of the draft rather than the version on disk cannot pass", () => {
  const versions = edits(repo.original);
  const addition = { kind: "addition", new_line: 2, text: versions.incoming.line };
  const lines = [{ kind: "removal", old_line: 2, text: versions.original }, addition];
  const diff = { files: [{ path: file, kind: "modified", hunks: [{ lines }] }], partial: false };
  assert.doesNotThrow(() => checkDiff(diff, versions));
  addition.text = versions.draft.line;
  assert.throws(() => checkDiff(diff, versions), /working diff/);
});

test("practice must leave the extra file out, then include it only on a new review and undo both decisions", async t => {
  const path = "practice-run.md";
  const extra = "practice-run.unmentioned.md";
  const text = "A note.\n";
  const other = "A second note.\n";
  const run_id = "practice";
  let run, fault, applications;
  let onDisk = [];
  await service(t, (url, body) => {
    switch (url) {
      case "/api/run/updates": return Response.json({ runs: run ? [run] : [] });
      case "/api/run/start":
        assert.deepEqual(body.with, { agent: "practice" });
        applications = 0;
        run = { run_id, by: body.with, project_id: body.project_id, state: "needs_you", question: {
          question_id: "q", state: { is: "open" }, before: "This run", choices: [
            { writes: [] }, { writes: [{ path, was: [], becomes: ["A note."] }] },
          ],
        } };
        return Response.json(run);
      case "/api/live/list": return Response.json(onDisk.map(name => ({ name })));
      case "/api/run/answer":
        assert.deepEqual(body, { run_id, question_id: "q", answer: { with: "choice", choice: 1 } });
        run.state = "ready";
        run.question.state = { is: "answered", answer: body.answer, read_ms: 10, used: { path } };
        return Response.json(run);
      case "/api/run/review":
        if (fault === "unbuilt") return new Response(null, { status: 404 });
        return Response.json({ run_id, revision: `read-${applications}`, outdated: [],
          files: [path, extra].map(path => ({ path, kind: "added" })),
          blocks: [extra, path].map(path => ({ path, standing: { is: "fits" } })),
          handed: { unsaid: fault === "hidden" ? [] : [0], sentences: [] } });
      case "/api/run/get":
        return Response.json({ run, changed: [path, extra].map(path => ({ path, kind: "added" })) });
      case "/api/run/file":
        return Response.json({ path: fault === "same file" ? path : body.path,
          start: { is: "missing" }, now: { is: "missing" },
          agent: { is: "text", text: body.path === extra ? other : fault === "different" ? "Another change." : text } });
      case "/api/run/apply":
        assert.deepEqual(body, { run_id, revision: `read-${applications}`, blocks: applications ? [1, 0] : [1] });
        onDisk = applications || fault === "unasked" ? [path, extra] : [path];
        applications++;
        run.state = "applied";
        run.can_undo = true;
        return Response.json({ run });
      case "/api/live/read":
        assert(onDisk.includes(body.path));
        return Response.json({ text: body.path === extra ? (fault === "partial" ? "" : other) : text });
      case "/api/run/undo":
        onDisk = fault === "left behind" ? [extra] : [];
        run.state = "ready";
        run.last = { kind: "undone" };
        run.can_undo = false;
        return Response.json({ run });
      default: assert.fail(`Unexpected request to ${url}`);
    }
  }, async () => {
    await servicePractice(boot);
    assert.equal(applications, 2);
    const summaryOnly = error => error instanceof NotBuilt && error.message.includes(`${path}, ${extra}`);
    for (const [scenario, reason] of [["unbuilt", summaryOnly], ["same file", /new text file/], ["different", /reviewed change/],
      ["hidden", /unrequested/], ["unasked", /should not be in the project/], ["partial", /did not write/],
      ["left behind", /should not be in the project/]]) {
      run = undefined;
      onDisk = [];
      fault = scenario;
      await assert.rejects(servicePractice(boot), reason);
    }
  });
});

test("setting and note undos must restore the originals, not just report success", async t => {
  const note = { id: "note-packing", title: "Packing", body: { text: "A lamp." } };
  const appearance = { what: "setting", setting: "appearance" };
  const target = { what: "item", id: note.id };
  const entries = [];
  function record(target, extra) {
    const change = { seq: entries.length + 1, target, by: { who: "person" }, can_undo: true, ...extra };
    entries.unshift(change);
    return change;
  }
  let settings = { appearance: "auto" };
  let item = note;
  let corrupt = false;
  await service(t, (path, body, method, params) => {
    if (path === "/api/boot") return Response.json({ settings });
    if (path === "/api/settings" && method === "PUT") {
      settings = body;
      record(appearance);
      return new Response(null);
    }
    if (path === "/api/history") {
      return Response.json({ entries: params.get("bin") ? entries.filter(e => !item && e.bin_until_ms) : entries });
    }
    if (path === "/api/item/note-packing") {
      if (method === "GET") return item ? Response.json({ item }) : new Response(null, { status: 404 });
      assert.equal(method, "DELETE");
      item = null;
      return Response.json(record(target, { name: note.title, at_ms: 1, bin_until_ms: 2 }));
    }
    const last = entries[0];
    assert.equal(path, `/api/history/${last.seq}/undo`);
    if (last.target === appearance) settings = { appearance: "auto" };
    else item = corrupt ? { ...note, body: { text: "" } } : note;
    return Response.json({ outcome: "done", change: record(last.target, { undoes: last.seq }) });
  }, async () => {
    await serviceHistory();
    corrupt = true;
    await assert.rejects(serviceHistory(), /original note/);
  });
});

test("the machine proof needs a dated explanation, not a missing stream or an unrelated error", async t => {
  const reading = { source: "machine", current: { scope: "container", at_ms: 321 },
    why_slow: "These readings do not explain the slowdown." };
  let response;
  await service(t, (path, body) => {
    assert.equal(path, "/api/stream");
    assert.deepEqual(body, { machine: true });
    return response;
  }, async () => {
    const data = new TextEncoder().encode(`${JSON.stringify(reading)}\n`);
    response = new Response(new ReadableStream({ start(controller) {
      controller.enqueue(data.slice(0, 30));
      controller.enqueue(data.slice(30));
    } }));
    assert.equal(await serviceExplanation(), reading.why_slow);
    response = new Response(`${JSON.stringify({ ...reading, current: {} })}\n`);
    await assert.rejects(serviceExplanation(), /dated machine explanation/);
    response = Response.json({ message: "AkashOS did not understand that request." }, { status: 422 });
    await assert.rejects(serviceExplanation(), NotBuilt);
    response = Response.json({ message: "Bad data" }, { status: 422 });
    await assert.rejects(serviceExplanation(), ProtocolError);
  });
});

test("a failed navigation preserves safe observations, not driver URLs, in both reports", async () => {
  const marker = randomBytes(32).toString("base64url");
  const row = { step: 1, task: "Project", pictures: ["01-place.png"] };
  await checkStep(row, async confirm => {
    await confirm(() => "A < B");
    throw new Error(`${origin}/#enter=${marker}`);
  });
  const report = { revision: "revision", binarySha256: "build", steps: [row] };
  const html = dayHtml(report, import.meta.dirname);
  assert.equal(row.status, "fails");
  assert(!JSON.stringify(report).includes(marker) && !html.includes(marker));
  assert.match(html, /A &lt; B/);
  assert.match(html, /<img src="file:[^"]+01-place\.png"/);
});
