import { expect, open, test, type App } from "nsh/test";

const harness = (size = { width: 1000, height: 720 }) =>
  open("./MenuHarness.tsx", { reducedMotion: true, platform: "macos", ...size, storage: {} });

const box = (app: App, selector: string) => {
  const found = app.layout(selector);
  if (!found) throw new Error(`no layout for ${selector}`);
  return found;
};

test("separators without an item on both sides collapse", async () => {
  const app = await harness();
  await app.press("id:rules-menu");
  await app.waitFor("id:rules-first");
  const trigger = box(app, "id:rules-menu");
  await app.waitUntil(() => ["rule-lead", "rule-double", "rule-trail"].every((id) => (app.layout(`id:${id}`)?.height ?? 0) === 0));
  expect(box(app, "id:rule-keep").height).toBe(1);
  const first = box(app, "id:rules-first");
  expect(first.y - (trigger.y + trigger.height)).toBe(6 + 1 + 4);
  const last = box(app, "id:rules-last");
  expect(first.height).toBe(28);
  expect(last.y - (first.y + first.height)).toBe(4 + 1 + 4);
});

test("items without an icon line up with icon items and plain menus stay flush", async () => {
  const app = await harness();
  await app.press("id:icons-menu");
  await app.waitFor("id:icons-unlink");
  await app.waitUntil(() => box(app, "id:icons-unlink >> text:Unlink").x === box(app, "id:icons-open >> text:Open on GitHub").x);
  await app.keyboard.press("escape");
  await app.waitFor("id:icons-unlink", { state: "gone" });
  await app.press("id:plain-menu");
  await app.waitFor("id:plain-first");
  expect(box(app, "id:plain-first >> text:First").x - box(app, "id:plain-first").x).toBe(8);
});

const inner = (outer: number) => outer - 2 * 5;

test("menus fit their content between 160 and 320 wide", async () => {
  const app = await harness();
  await app.press("id:plain-menu");
  await app.waitFor("id:plain-first");
  expect(box(app, "id:plain-first").width).toBe(inner(160));
  await app.keyboard.press("escape");
  await app.waitFor("id:plain-first", { state: "gone" });
  await app.rightClick("id:context-target");
  await app.waitFor("id:context-manage");
  const row = box(app, "id:context-manage");
  expect(row.width).toBeGreaterThan(inner(160));
  expect(row.width).toBeLessThan(inner(320));
});

test("a label past 320 stays on one line and shows in full on hover", async () => {
  const app = await open("./MenuHarness.tsx", { reducedMotion: true, platform: "macos", width: 1000, height: 720, storage: {}, clock: {} });
  await app.press("id:long-menu");
  await app.waitFor("id:long-item");
  expect(box(app, "id:long-item").width).toBe(inner(320));
  expect(box(app, "id:long-short").width).toBe(inner(320));
  expect(box(app, "id:long-item").height).toBe(28);
  await app.hover("id:long-short");
  await app.clock!.runFor(1200);
  expect(app.count("id:hint-text")).toBe(0);
  await app.hover("id:long-item");
  await app.waitFor("id:hint-text >> text:Move this chat to the workspace that holds every experiment from last spring");
  await app.hover("id:long-hint");
  await app.waitFor("id:hint-text >> text:Manage linked pull requests");
});

test("Chinese labels follow the same widths", async () => {
  const app = await harness();
  await app.press("id:chinese-menu");
  await app.waitFor("id:chinese-close-all");
  expect(box(app, "id:chinese-close-all").width).toBe(inner(160));
  await app.keyboard.press("escape");
  await app.waitFor("id:chinese-close-all", { state: "gone" });
  await app.press("id:chinese-long-menu");
  await app.waitFor("id:chinese-long");
  expect(box(app, "id:chinese-long").width).toBe(inner(320));
  expect(box(app, "id:chinese-long").height).toBe(28);
});

test("a long submenu value shrinks while the label and chevron stay inside the row", async () => {
  const app = await harness();
  await app.press("id:value-menu");
  await app.waitFor("id:value-long");
  const row = box(app, "id:value-long");
  const label = box(app, "id:value-long >> text:Default provider");
  expect(label.width).toBe(box(app, "id:value-short >> text:Default provider").width);
  const value = box(app, "id:value-long >> text:An extremely long provider name that would never fit inside any menu row at all");
  expect(value.x).toBeGreaterThan(label.x + label.width);
  expect(value.x - (label.x + label.width)).toBeGreaterThanOrEqual(16);
  expect(value.x + value.width).toBeLessThanOrEqual(row.x + row.width - 8 - 12);
  expect(row.width).toBe(inner(320));
});

test("context menus fit their content and keep a long action on one line", async () => {
  const app = await harness();
  await app.rightClick("id:context-target");
  await app.waitFor("id:context-manage");
  const label = box(app, "id:context-manage >> text:Manage linked pull requests");
  expect(box(app, "id:context-manage").width).toBe(label.width + 2 * 8);
  expect(box(app, "id:context-manage >> text:Manage linked pull requests").height).toBe(18);
});

test("selects widen for descriptions, never get narrower than their trigger and show inherited values on a second line", async () => {
  const app = await harness();
  await app.press("id:select-explained");
  await app.waitFor("id:select-explained-ask");
  expect(box(app, "id:select-explained-ask").width).toBe(inner(320));
  await app.keyboard.press("escape");
  await app.waitFor("id:select-explained-ask", { state: "gone" });
  expect(app.shows("id:select-inherited >> text:Default · Squash and merge")).toBe(true);
  await app.press("id:select-inherited");
  await app.waitFor("id:select-inherited-inherit");
  expect(box(app, "id:select-inherited-inherit").width).toBe(inner(box(app, "id:select-inherited").width));
  expect(app.shows("id:select-inherited-inherit >> text:Use default")).toBe(true);
  expect(app.shows("id:select-inherited-inherit >> text:Squash and merge")).toBe(true);
});

test("a submenu without room beside its menu replaces the menu in place", async () => {
  const app = await harness({ width: 600, height: 580 });
  await app.press("id:drill-menu");
  await app.waitFor("id:drill-grouping");
  const parent = box(app, "id:drill-grouping");
  await app.press("id:drill-status");
  await app.waitFor("id:drill-status-back");
  expect(app.shows("id:drill-grouping")).toBe(false);
  expect(app.shows("id:drill-read")).toBe(false);
  const child = box(app, "id:drill-attention");
  expect(child.x).toBe(parent.x);
  expect(child.width).toBe(parent.width);
  await app.press("id:drill-attention");
  expect(app.shows("id:drill-attention")).toBe(true);
  await app.press("id:drill-status-back");
  await app.waitFor("id:drill-grouping");
  expect(app.shows("id:drill-attention")).toBe(false);
  expect(app.shows("id:drill-status-back")).toBe(false);
});

test("a submenu with room cascades beside its menu", async () => {
  const app = await harness();
  await app.press("id:drill-menu");
  await app.waitFor("id:drill-status");
  await app.press("id:drill-status");
  await app.waitFor("id:drill-attention");
  const trigger = box(app, "id:drill-status");
  expect(box(app, "id:drill-attention").x).toBeGreaterThan(trigger.x + trigger.width);
  expect(app.shows("id:drill-status-back")).toBe(false);
  expect(app.shows("id:drill-grouping")).toBe(true);
});

test("an open bottom sheet is reported so background scrollbars can hide", async () => {
  const app = await harness({ width: 420, height: 820 });
  await app.waitFor("id:sheet-state >> text:none");
  await app.press("id:plain-menu");
  await app.waitFor("id:sheet-state >> text:sheet");
  await app.keyboard.press("escape");
  await app.waitFor("id:sheet-state >> text:none");
});

test("row tooltips only show what the row does not already show in full", async () => {
  const app = await open("./MenuHarness.tsx", { reducedMotion: true, platform: "macos", width: 1000, height: 720, storage: {}, clock: {} });
  await app.waitFor("id:tip-fits");
  await app.hover("id:tip-fits");
  await app.clock!.runFor(1200);
  expect(app.count("id:hint-text")).toBe(0);
  await app.hover("id:tip-explains");
  await app.waitFor("id:hint-text >> text:Calls every tool");
  await app.hover("id:tip-clipped");
  await app.waitFor("id:hint-text >> text:A model name far too long for its row");
});
