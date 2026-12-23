import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { basename } from "node:path";
import { createInterface } from "node:readline";
import { promisify } from "node:util";
import { api, bootPath, enterWindow, ProtocolError, windowOrigin, withWindows } from "./contract.mjs";
import { file, grant, matchingLines, projectName, route, word } from "./day-project.mjs";
import { firstUpdate, openTerminal } from "./day-system.mjs";
import { ask, reloadWorld, show, textInSight } from "./day-ui.mjs";
import { runDay } from "./day.mjs";
import { checkFreshWindow } from "./service.mjs";

const execute = promisify(execFile);
const options = ["-F", String.raw`D:\akash-build\scratch\day\ssh_config`, "-o", "BatchMode=yes"];
const user = "akash-person";
const copy = `/home/person/${projectName}`;

async function ssh(job, command) {
  try {
    const { stdout } = await execute("ssh.exe", [...options, user, command], {
      timeout: 180_000, windowsHide: true, encoding: "utf8",
    });
    return stdout;
  } catch (error) {
    // execFile errors carry both streams, possibly including a window ticket.
    throw new ProtocolError(`Lab: ${job} failed (${error.code ?? error.signal}).`);
  }
}

export function checkLabCopy(revision, details) {
  const expected = ["1000", copy, copy, "true", revision, "day"];
  assert(details.trim().replaceAll("\r\n", "\n") === expected.join("\n"),
    "Expected the lab user's clean, shallow, remote-free day copy at the requested revision.");
}

export function labContainers(details) {
  const rows = details.trim().split(/\r?\n/);
  assert(rows.length === 2, "Expected the service and its tools container.");
  const ids = rows.map((row, i) => {
    const [id, image, running, mount, ...extra] = row.split(" ");
    const destination = i === 0 ? `/projects/${projectName}` : "/work";
    assert(/^[0-9a-f]{64}$/.test(id) && /^sha256:[0-9a-f]{64}$/.test(image) &&
      running === "true" && mount === `${copy}:${destination}` && !extra.length,
    "Expected a running lab container bound only to the day copy.");
    return { id, image: image.slice(7) };
  });
  const [service, tools] = ids;
  assert(service.id !== tools.id, "Expected two different lab containers.");
  return { service: service.id, tools: tools.id, imageSha256: service.image, toolsSha256: tools.image };
}

async function inspect() {
  const format = '{{.Id}} {{.Image}} {{.State.Running}} {{range .Mounts}}{{if eq .Type "bind"}}{{.Source}}:{{.Destination}}{{end}}{{end}}';
  return labContainers(await ssh("inspect containers", `docker inspect -f '${format}' akashos akashos-tools`));
}

async function session(project) {
  const { terminals } = (await route(bootPath())).live;
  assert(terminals.length === 1 && terminals[0].project_id === project && terminals[0].session_id,
    "Expected one live terminal belonging to the day project.");
  return terminals[0].session_id;
}

export async function terminalScreen(project, id, text, alternate) {
  assert(await session(project) === id, "The terminal session changed.");
  const event = await firstUpdate({ terminals: [{ session_id: id, after: 0 }] });
  assert(event.source === "terminal" && event.session_id === id && event.type === "screen" &&
    event.full === true && event.alternate === alternate, "The terminal did not return the expected full screen.");
  assert(event.rows.some(row => row.runs.map(run => run.text).join("").includes(text)),
    "The terminal's current rows do not contain the text seen in the window.");
}

async function liveTerminal({ page, boot, repo, photo, probe, confirm }) {
  const project = grant(boot).project_id;
  assert(!boot.live.terminals.length, "Expected a fresh project without terminals.");
  await openTerminal(page);
  const terminal = page.getByRole("region", { name: "Project terminal", exact: true });
  const input = terminal.getByRole("textbox", { name: "Terminal", exact: true })
    .and(page.locator('[aria-readonly="false"]'));
  await show(input, "a terminal ready for input", 15_000);
  const id = await probe(() => session(project));
  async function typeCommand(command) {
    await input.click();
    await input.pressSequentially(command);
    await input.press("Enter");
  }
  async function visible(text) {
    const output = terminal.getByText(text).first();
    await show(output, "the expected terminal output");
    assert(await textInSight(output, text), "The terminal output is outside the window.");
  }
  // Neither complete output string occurs in the echoed input.
  const marker = randomBytes(4).toString("hex");
  await typeCommand(`day=${marker}; echo ready-$day`);
  await visible(`ready-${marker}`);
  await probe(() => terminalScreen(project, id, `ready-${marker}`, false));
  await photo("shell");

  const lines = repo.original.split(/\r?\n/);
  const index = lines.findIndex(line => line.startsWith(`pub struct ${word} `));
  assert(index >= 0, "Could not find the declaration for the full-screen reader.");
  await typeCommand(`less -S +${index + 1} ${file}`);
  for (const picture of ["reader", "reloaded"]) {
    if (picture === "reloaded") {
      await reloadWorld(page);
      await show(page.getByRole("heading", { name: projectName, exact: true }), "the project after reload");
      if (!await terminal.isVisible()) await ask(page, "Show terminal");
      await show(input, "the rejoined terminal");
    }
    await visible(lines[index]);
    await probe(() => terminalScreen(project, id, lines[index], true));
    await photo(picture);
  }
  await input.press("q");
  await typeCommand("echo back-$day");
  await visible(`back-${marker}`);
  await confirm(async () => {
    await terminalScreen(project, id, `back-${marker}`, false);
    return "Same project and session; full-screen rows survived reload and the original shell variable survived quit.";
  });
  await photo("back");
  return `Typed in the shell, reloaded with ${basename(file)} in less and returned to the same shell.`;
}

async function servePage({ project_id, path, initial }, run) {
  assert(path === "day-preview.html");
  await route("/api/live/create", { project_id, path, text: initial });
  const tunnel = spawn("ssh.exe", [...options, "-o", "ExitOnForwardFailure=yes",
    "-L", "127.0.0.1:7807:127.0.0.1:7807", user,
    `python3 preview.py 7807 ${projectName}/${path} ${windowOrigin()}`],
  { windowsHide: true, stdio: ["pipe", "pipe", "ignore"] });
  const closed = new Promise(resolve => tunnel.once("close", resolve));
  const lines = createInterface({ input: tunnel.stdout });
  try {
    await once(tunnel, "spawn");
    const first = once(lines, "line", { signal: AbortSignal.timeout(60_000) });
    const ready = await Promise.race([first, closed]);
    assert(ready?.[0] === "ready", "The lab preview did not start.");
    await run("http://127.0.0.1:7807");
    assert(tunnel.exitCode === null && tunnel.signalCode === null, "The lab preview stopped early.");
  } finally {
    tunnel.stdin.end();
    const stop = setTimeout(() => tunnel.kill(), 5_000);
    await closed;
    clearTimeout(stop);
    lines.close();
  }
}

async function admittedBoot() {
  assert(await (await api("/api/health")).text() === "ok", "Lab service not ready.");
  await enterWindow();
  const boot = await route(bootPath());
  grant(boot);
  return boot;
}

// System prepares the disposable checkout and empty store. Never reset a lab here.
export async function labDay(revision, dir) {
  assert(/^[0-9a-f]{40}$/.test(revision), "Pass the full commit printed when the day copy was prepared.");
  const git = `cd ${copy} && git --no-pager`;
  const details = await ssh("verify day copy", `id -u && cd ${copy} && pwd -P &&
    git rev-parse --show-toplevel --is-shallow-repository HEAD && git branch --show-current &&
    git remote && git status --porcelain --ignored`);
  checkLabCopy(revision, details);
  const first = await inspect();
  const original = await ssh("read timetable", `${git} show HEAD:${file}`);
  const lines = matchingLines(await ssh("find matching lines", `${git} grep -IinFo -e ${word} --`));
  const repo = { revision, original, lines, servePage };
  const build = { imageSha256: first.imageSha256, toolsSha256: first.toolsSha256 };
  const readTicket = async () => (await ssh("window entry", "docker exec akashos /akashd window-ticket")).trim();
  return runDay(dir, repo, build, run => withWindows(readTicket, async () => {
    const boot = await admittedBoot();
    assert(boot.providers.every(p => p.state.state === "disconnected"), "Expected a lab without accounts.");
    assert(!boot.live.terminals.length && !(await route("/api/run/updates", { after: 0 })).runs.length,
      "Refusing to use a lab with existing terminals or runs.");
    await checkFreshWindow(boot);
    const containers = [first];
    async function restart() {
      assert.deepEqual(await inspect(), first, "The lab containers changed before restart.");
      await ssh("restart", "sh restart.sh");
      const next = await inspect();
      assert(next.imageSha256 === first.imageSha256 && next.toolsSha256 === first.toolsSha256,
        "The lab changed images during restart.");
      containers.push(next);
      return admittedBoot();
    }
    return run({ boot, restart, containers, shell: liveTerminal });
  }, { lab: true }));
}
