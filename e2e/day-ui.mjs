import assert from "node:assert/strict";
import { setTimeout as delay } from "node:timers/promises";
import { enterWindow, windowOrigin, windowTimeout } from "./contract.mjs";
import { NotBuilt, projectName } from "./day-project.mjs";
import { ready, still } from "./world/window.mjs";

export async function enterNext(page) {
  // The ticket and #next both use the fragment. The hash change starts its own reload.
  const origin = windowOrigin();
  const [boot] = await Promise.all([
    page.waitForResponse(r => r.url().startsWith(`${origin}/api/boot`)),
    enterWindow(page),
  ]);
  assert(boot.ok(), `Window boot returned HTTP ${boot.status()}`);
  await page.goto(`${origin}/#next`);
}

export function named(root, roles, name) {
  return roles.map(role => root.getByRole(role, { name })).reduce((a, b) => a.or(b)).filter({ visible: true });
}

export function action(root, name) {
  return named(root, ["button", "link", "option", "menuitem"], name);
}

// A control in the zoomed world can have a layout box far outside the camera.
export function onScreen(locator) {
  return locator.evaluateAll(elements => {
    if (elements.length !== 1) return false;
    const el = elements[0];
    if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return false;
    const { left, top, width, height } = el.getBoundingClientRect();
    return el.contains(document.elementFromPoint(left + width / 2, top + height / 2));
  });
}

// A standing can span a button and its punctuation beside an unrelated timestamp.
function textEdges(locator, sentence) {
  return locator.evaluateAll((elements, sentence) => elements.map(el => {
    const text = new Range();
    text.selectNodeContents(el);
    if (sentence) {
      let start = el.textContent.indexOf(sentence);
      if (start < 0) return { start: false, end: false };
      let end = start + sentence.length;
      const nodes = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      for (let node = nodes.nextNode(); node; node = nodes.nextNode()) {
        if (start >= 0 && start < node.length) text.setStart(node, start);
        if (end <= node.length) {
          text.setEnd(node, end);
          break;
        }
        start -= node.length;
        end -= node.length;
      }
    }
    const { left, right, top, bottom } = text.getBoundingClientRect();
    const visible = x => right > left && el.checkVisibility({ opacityProperty: true, visibilityProperty: true }) &&
      el.contains(document.elementFromPoint(x, (top + bottom) / 2));
    return { start: visible(left + 1), end: visible(right - 1), width: right - left };
  }), sentence);
}

export async function textInSight(locator, sentence) {
  const edges = await textEdges(locator, sentence);
  return edges.length === 1 && edges[0].start && edges[0].end;
}

// The breadcrumbs, clock and Ask field stay visible even when the camera shows nothing.
export async function requireContent(page, after) {
  const name = new RegExp(`^(?:Desk|${RegExp.escape(projectName)})\\b`);
  const places = page.getByRole("list", { name: /^(Projects|What needs you)$/ }).getByRole("button", { name })
    .or(page.getByRole("heading", { name }));
  const visible = await places.or(page.getByRole("article")).evaluateAll(elements => elements.some(el => {
    const nodes = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    const range = new Range();
    for (let node = nodes.nextNode(); node; node = nodes.nextNode()) {
      const parent = node.parentElement;
      if (!node.data.trim() || !parent.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
      range.selectNodeContents(node);
      for (const row of range.getClientRects()) {
        const left = Math.max(0, row.left), right = Math.min(innerWidth, row.right);
        if (right - left > 1 && row.height > 1 &&
          parent.contains(document.elementFromPoint((left + right) / 2, (row.top + row.bottom) / 2))) return true;
      }
    }
    return false;
  }));
  assert(visible, `No thing or place is in sight after ${after}.`);
}

export async function escapeWorld(page) {
  await page.keyboard.press("Escape");
  await still(page);
  await requireContent(page, "Esc");
}

export async function reloadWorld(page, after = "reload") {
  await page.reload();
  await ready(page);
  await still(page);
  await requireContent(page, after);
}

// A large gap only costs the person space if another panel in that column is cut off.
export function crowdedPanels(page) {
  return page.getByRole("article").evaluateAll(articles => {
    const panels = articles.filter(el => !articles.some(other => other !== el && other.contains(el)));
    const layout = panels.map(panel => {
      const box = panel.getBoundingClientRect();
      let top = 0, bottom = innerHeight;
      for (let parent = panel.parentElement; parent; parent = parent.parentElement) {
        if (getComputedStyle(parent).overflowY === "visible") continue;
        const clip = parent.getBoundingClientRect();
        top = Math.max(top, clip.top);
        bottom = Math.min(bottom, clip.bottom);
      }
      const rows = [];
      const add = row => {
        if (row.width > 1 && row.height > 1 && row.bottom > box.top && row.top < box.bottom) rows.push(row);
      };
      const nodes = document.createTreeWalker(panel, NodeFilter.SHOW_TEXT);
      const range = new Range();
      for (let node = nodes.nextNode(); node; node = nodes.nextNode()) {
        if (!node.data.trim() || !node.parentElement.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
        range.selectNodeContents(node);
        for (const line of range.getClientRects()) add(line);
      }
      for (const el of panel.querySelectorAll("img, svg, canvas, iframe, input, textarea, [role=textbox]")) {
        if (el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) add(el.getBoundingClientRect());
      }
      let end = Math.max(top, box.top), gap = 0;
      for (const row of rows.sort((a, b) => a.top - b.top)) {
        gap = Math.max(gap, Math.min(bottom, row.top) - end);
        end = Math.max(end, row.bottom);
      }
      gap = Math.max(gap, Math.min(bottom, box.bottom) - end);
      const cut = rows.some(row => Math.max(box.top, row.top) < top - 1 || Math.min(box.bottom, row.bottom) > bottom + 1);
      return { box, cut, gap, name: panel.ariaLabel || "Panel" };
    });
    const problems = [];
    for (const { box, gap, name } of layout) {
      if (gap <= box.height / 2 || box.right <= 0 || box.left >= innerWidth) continue;
      const other = layout.find(p => p.box !== box && p.cut &&
        Math.min(box.right, p.box.right, innerWidth) > Math.max(box.left, p.box.left, 0));
      if (other) problems.push(`${name}: ${Math.round(gap)} of ${Math.round(box.height)} px empty; ${other.name} cut off.`);
    }
    return problems;
  });
}

export async function readLines(page, code, { path, lines }, photo, name) {
  await show(code, `the text of ${path}`);
  assert.deepEqual(await code.allTextContents(), lines.filter(Boolean), `Wrong lines for ${path}.`);
  await code.first().hover({ position: { x: 4, y: 4 } });
  const before = await textEdges(code);
  assert(before.every(line => line.start), `The starts of the lines in ${path} are out of sight.`);
  await photo(name);
  if (before.every(line => line.end)) return;
  await page.mouse.wheel(Math.ceil(Math.max(...before.map(line => line.width))), 0);
  const deadline = performance.now() + 2_000;
  for (;;) {
    const after = await textEdges(code);
    if (before.every((line, i) => line.end || after[i]?.end)) break;
    assert(performance.now() < deadline, `Cannot read the ends of the lines in ${path}.`);
    await delay(50);
  }
  await photo(`${name}-end`);
}

export async function show(locator, description, timeout = 5_000) {
  try {
    await locator.first().waitFor({ timeout: windowTimeout(timeout) });
  } catch (error) {
    if (error.name !== "TimeoutError") throw error;
    assert.fail(`Could not see ${description}.`);
  }
}

export async function type(field, text) {
  await field.click();
  await field.press("Control+a");
  await field.pressSequentially(text);
}

export async function ask(page, words, submit = true) {
  const field = named(page, ["combobox", "searchbox", "textbox"], /\bask\b/i);
  if (!await field.isVisible()) {
    const open = action(page, /^ask\b/i);
    if (!await open.isVisible()) throw new NotBuilt("No named Ask field or button.");
    await open.click();
  }
  await type(field, words);
  if (submit) await field.press("Enter");
  return field;
}

export const undoKey = { key: "Control+z", hint: /^undo\s*ctrl\s*\+?\s*z$/i };

// A keyboard-only action must advertise the key here. Never try a hidden
// binding after the corresponding visible control has gone missing.
export async function use(page, button, label, shortcut) {
  if (await button.isVisible()) return button.click();
  if (shortcut) {
    const hints = page.getByText(shortcut.hint).filter({ visible: true });
    const count = await hints.count();
    for (let i = 0; i < count; i++) {
      if (await onScreen(hints.nth(i))) return page.keyboard.press(shortcut.key);
    }
  }
  assert.fail(`No visible ${label} control${shortcut ? ` or ${shortcut.key} hint` : ""}.`);
}

export async function answer(page, expected, description) {
  const unavailable = page.getByRole("status").filter({
    hasText: /can['’]t (?:answer questions|do that) yet|not (?:available|built) yet|isn['’]t here yet/i,
  });
  await show(expected.or(unavailable), description);
  if (!await expected.first().isVisible() && await unavailable.first().isVisible()) {
    throw new NotBuilt((await unavailable.first().innerText()).trim());
  }
}
