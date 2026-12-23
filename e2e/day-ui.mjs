import assert from "node:assert/strict";
import { NotBuilt } from "./day-project.mjs";

export function named(root, roles, name) {
  return roles.map(role => root.getByRole(role, { name })).reduce((a, b) => a.or(b)).filter({ visible: true });
}

export function action(root, name) {
  return named(root, ["button", "link", "option", "menuitem"], name);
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
