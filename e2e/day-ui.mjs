import assert from "node:assert/strict";
import { enterWindow, origin } from "./contract.mjs";
import { NotBuilt } from "./day-project.mjs";

export async function enterNext(page) {
  // The ticket and #next both use the fragment. The hash change starts its own reload.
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
    const { left, top, width, height } = el.getBoundingClientRect();
    return el.contains(document.elementFromPoint(left + width / 2, top + height / 2));
  });
}

export async function show(locator, description, timeout = 5_000) {
  try {
    await locator.first().waitFor({ timeout });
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

// A keyboard-only action must advertise the key here. Never try a hidden
// binding after the corresponding visible control has gone missing.
export async function use(page, button, label, shortcut) {
  if (await button.isVisible()) return button.click();
  if (shortcut && await page.getByText(shortcut.hint).filter({ visible: true }).count()) {
    return page.keyboard.press(shortcut.key);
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
