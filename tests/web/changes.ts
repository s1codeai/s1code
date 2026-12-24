import type { Page } from "@playwright/test";

type Ids = Record<string, string>;

export async function changesTo<T>(page: Page, read: (ids: Ids) => T, ids: Ids) {
  await page.evaluate(`(() => {
    const read = ${read.toString()}, ids = ${JSON.stringify(ids)}, seen = window.seen = [];
    const note = () => { const next = JSON.stringify(read(ids)); if (seen.at(-1) !== next) seen.push(next); };
    note();
    new MutationObserver(note).observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true });
  })()`);
  return async () => (await page.evaluate(() => (window as unknown as { seen: string[] }).seen)).map((entry) => JSON.parse(entry) as T);
}

export const shownOf = (ids: Ids) =>
  Object.keys(ids).filter((name) => document.querySelector(`[data-testid="${ids[name]}"]`));

export const switchOf = (ids: Ids) =>
  `${document.querySelector(`[data-testid="${ids.toggle}"]`)?.getAttribute("aria-checked") === "true" ? "on" : "off"}: ${document.querySelector(`[data-testid="${ids.row}"]`)?.textContent ?? "gone"}`;
