// WORLD_SERVICE is an akashd with the window built in. Only the disposable project is granted.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";

async function editor(t, text) {
  assert(process.env.WORLD_SERVICE, "Set WORLD_SERVICE to akashd with the window built in");
  const root = await mkdtemp(join(process.env.WORLD_SCRATCH ?? tmpdir(), "akash-codepoints-"));
  let service, chrome;
  t.after(async () => {
    await chrome?.close();
    if (service?.exitCode === null && service.signalCode === null) {
      const ended = once(service, "exit");
      service.kill();
      await ended;
    }
    await rm(root, { recursive: true, maxRetries: 5 });
  });
  const project = join(root, "Canal"), data = join(root, "data"), keys = join(root, "keys");
  await Promise.all([project, data, keys].map(path => mkdir(path)));
  await mkdir(join(project, ".git", "objects", "pack"), { recursive: true });
  await writeFile(join(project, ".git", "HEAD"), "ref: refs/heads/main\n");
  const file = join(project, "canal.js");
  await writeFile(file, text);
  const socket = createServer().listen(0, "127.0.0.1");
  await once(socket, "listening");
  const address = `127.0.0.1:${socket.address().port}`;
  socket.close();
  await once(socket, "close");
  service = spawn(process.env.WORLD_SERVICE, {
    env: {
      PATH: process.env.PATH, SystemRoot: process.env.SystemRoot, TEMP: root, TMP: root,
      AKASH_ADDR: address, AKASH_PROJECT: project, AKASH_DATA: data, AKASH_KEYS: keys,
    },
    windowsHide: true, stdio: "ignore",
  });
  await once(service, "spawn");
  const origin = `http://${address}`;
  for (let left = 150; ; left--) {
    assert(left && service.exitCode === null, "The editor service did not start");
    try {
      assert.equal(await (await fetch(`${origin}/api/health`)).text(), "ok");
      break;
    } catch (error) {
      if (error.cause?.code !== "ECONNREFUSED") throw error;
      await delay(100);
    }
  }
  Object.assign(process.env, { WORLD_ORIGIN: origin, WORLD_DATA: data, WORLD_KEYS: keys });
  const window = await import("./window.mjs");
  chrome = await window.browser();
  const page = await window.open(chrome, { hash: "#next", calm: true });
  await window.ready(page);
  await page.keyboard.press("1");
  await window.still(page);
  await page.keyboard.press("Control+p");
  await page.keyboard.type("canal.js");
  await page.getByRole("option").filter({ hasText: "canal.js" }).click();
  const field = page.getByRole("textbox", { name: "canal.js" });
  const rows = field.locator(".w-work-line");
  await rows.first().waitFor();
  await window.still(page);
  return { page, field, rows, file, window };
}

test("The editor names hidden characters but selects, edits and saves the original text", async t => {
  const lead = "a\u{1f6f6}", space = "\u200b";
  const comment = "// The \u202elast\u202c departure";
  const persian = 'let word = "\u0645\u06cc\u200c\u0631\u0648\u0645";';
  const lines = [lead + space + "b", comment, persian];
  const { page, field, rows, file, window } = await editor(t, lines.join("\r\n"));
  const press = async (...keys) => {
    for (const key of keys) await page.keyboard.press(key);
  };
  const copy = async expected => {
    // Exercise the editor's clipboard handler without replacing the computer's clipboard.
    const copied = await field.evaluate(editor => {
      const clipboardData = new DataTransfer();
      editor.dispatchEvent(new ClipboardEvent("copy", { clipboardData, bubbles: true, cancelable: true }));
      return [getSelection().getRangeAt(0).toString(), clipboardData.getData("text/plain")];
    });
    assert.deepEqual(copied, [expected, expected]);
  };
  const labels = () => field.locator("bdi[data-codepoint]").evaluateAll(marks => marks
    .filter(mark => mark.checkVisibility() && mark.getBoundingClientRect().width > 0)
    .map(mark => getComputedStyle(mark, "::before").content));
  const shown = ['"U+200B"', '"U+202E"', '"U+202C"', '"U+200C"'];
  assert.deepEqual(await rows.allTextContents(), lines);
  assert.deepEqual(await labels(), shown);
  assert(await rows.nth(1).evaluate(row => {
    const word = row.querySelector("bdi").nextSibling;
    const left = i => {
      const range = new Range();
      range.setStart(word, i);
      range.setEnd(word, i + 1);
      return range.getBoundingClientRect().left;
    };
    return left(0) < left(3);
  }), "The direction override must not reverse the letters in last");

  await press("Control+Home", "ArrowRight", "ArrowRight", "Shift+ArrowRight");
  await copy(space);
  await page.getByRole("button", { name: /^Line 1, col 4\b/ }).waitFor();
  await press("ArrowLeft");
  await page.keyboard.type("L");
  await press("ArrowRight");
  await page.keyboard.type("R");
  lines[0] = lead + "L" + space + "Rb";
  assert.deepEqual(await rows.allTextContents(), lines);
  await page.getByRole("button", { name: /^Line 1, col 6\b/ }).waitFor();
  await press("ArrowLeft", "Backspace");
  assert.equal(await rows.first().textContent(), lead + "LRb");
  assert.deepEqual(await labels(), shown.slice(1));
  await press("Control+z");
  await page.cdp.send("Input.imeSetComposition", { text: "k", selectionStart: 1, selectionEnd: 1 });
  await page.keyboard.insertText("\u6e2f");
  lines[0] = lead + "L" + space + "\u6e2fRb";
  assert.deepEqual(await rows.allTextContents(), lines);

  await press("Control+End", "Shift+Home");
  await copy(persian);
  await press("End");
  const tail = "\u2066\u{e0041}\u2069";
  await field.evaluate((editor, text) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData("text/plain", text);
    editor.dispatchEvent(new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true }));
  }, tail);
  assert.deepEqual(await labels(), [...shown, '"U+2066"', '"U+E0041"', '"U+2069"']);
  await press("Shift+ArrowLeft", "Shift+ArrowLeft");
  await copy(tail.slice(1));
  lines[2] += tail;
  const saved = page.waitForResponse("**/api/live/save");
  await press("Control+s");
  assert((await saved).ok());
  assert.equal(await readFile(file, "utf8"), lines.join("\r\n"));
  window.clean(page);
});
