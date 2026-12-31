import { expect, open, test, type App } from "nsh/test";

const harness = (size = { width: 1000, height: 720 }) =>
  open("./MenuHarness.tsx", { reducedMotion: true, platform: "macos", ...size, storage: {} });

const box = (app: App, selector: string) => {
  const found = app.layout(selector);
  if (!found) throw new Error(`no layout for ${selector}`);
  return found;
};

const lit = (app: App, ...ids: string[]) => ids.filter((id) => app.count(`id:${id}-lit`) > 0);
const filled = (app: App, id: string) => Boolean(app.viewStyle(`id:${id}`)?.backgroundColor);

const timed = () => open("./MenuHarness.tsx", { reducedMotion: true, platform: "macos", width: 1000, height: 720, storage: {}, clock: {} });

test("one row is lit, whichever of the pointer and the keys moved last", async () => {
  const app = await harness();
  await app.press("id:plain-menu");
  await app.waitFor("id:plain-first");
  const shown = () => lit(app, "plain-first", "plain-second").join();
  await app.hover("id:plain-first");
  await app.waitUntil(() => shown() === "plain-first");
  await app.keyboard.press("down");
  await app.waitUntil(() => shown() === "plain-second");
  await app.keyboard.press("up");
  await app.waitUntil(() => shown() === "plain-first");
  await app.hover("id:plain-second");
  await app.waitUntil(() => shown() === "plain-second");
  await app.hover("id:sheet-state");
  await app.waitUntil(() => shown() === "");
});

test("rows are 2 apart and the last row stays lit between them, on a separator and nowhere else", async () => {
  const app = await harness();
  await app.press("id:steady-menu");
  await app.waitFor("id:steady-read");
  const [done, read, off] = [box(app, "id:steady-done"), box(app, "id:steady-read"), box(app, "id:steady-off")];
  expect(off.y - (read.y + read.height)).toBe(2);
  expect(read.y - (done.y + done.height)).toBe(9);
  const shown = () => lit(app, "steady-grouping", "steady-done", "steady-read", "steady-off").join();
  await app.hover("id:steady-read");
  await app.waitUntil(() => shown() === "steady-read");
  await app.hover("id:steady-rule");
  expect(shown()).toBe("steady-read");
  await app.hover("id:steady-off");
  await app.waitUntil(() => shown() === "");
});

test("the first submenu waits, the next one opens at once and a plain row closes it at once", async () => {
  const app = await timed();
  await app.press("id:steady-menu");
  await app.waitFor("id:steady-read");
  const shown = () => lit(app, "steady-grouping", "steady-done", "steady-read").join();
  await app.hover("id:steady-grouping");
  await app.clock!.runFor(100);
  expect(app.count("id:steady-fake")).toBe(0);
  await app.clock!.runFor(40);
  await app.waitFor("id:steady-fake");
  await app.hover("id:steady-done");
  await app.waitFor("id:steady-longer");
  expect(app.count("id:steady-fake")).toBe(0);
  expect(shown()).toBe("steady-done");
  await app.hover("id:steady-longer");
  await app.waitUntil(() => lit(app, "steady-longer").length === 1);
  expect(shown()).toBe("steady-done");
  await app.hover("id:steady-read");
  await app.waitFor("id:steady-longer", { state: "gone" });
  expect(shown()).toBe("steady-read");
});

test("the keys open and leave a submenu with one lit row on each level", async () => {
  const app = await harness();
  await app.press("id:steady-menu");
  await app.waitFor("id:steady-read");
  await app.keyboard.press("down");
  await app.waitUntil(() => lit(app, "steady-grouping").length === 1);
  await app.keyboard.press("right");
  await app.waitUntil(() => lit(app, "steady-fake").length === 1);
  expect(lit(app, "steady-grouping", "steady-done", "steady-read")).toEqual(["steady-grouping"]);
  await app.keyboard.press("left");
  await app.waitFor("id:steady-fake", { state: "gone" });
  expect(lit(app, "steady-grouping", "steady-done", "steady-read")).toEqual(["steady-grouping"]);
});

test("an open menu keeps its width and place when a value gets longer", async () => {
  const app = await harness();
  await app.press("id:steady-menu");
  await app.waitFor("id:steady-done");
  const before = box(app, "id:steady-done");
  await app.press("id:steady-done");
  await app.waitFor("id:steady-longer");
  const child = box(app, "id:steady-longer");
  await app.press("id:steady-longer");
  await app.waitFor("id:steady-done >> text:Default · Squash and merge");
  expect(box(app, "id:steady-done").width).toBe(before.width);
  expect(box(app, "id:steady-longer").x).toBe(child.x);
});

test("a submenu value keeps room for its longest text", async () => {
  const app = await harness();
  const longest = box(app, "id:select-inherited >> text:Default · Squash and merge").width;
  await app.press("id:reserved-menu");
  await app.waitFor("id:reserved-grouping");
  const [label, value] = [box(app, "id:reserved-grouping >> text:Grouping"), box(app, "id:reserved-grouping >> text:Fake")];
  expect(value.x + value.width - (label.x + label.width)).toBeGreaterThanOrEqual(longest + 16);
});

test("a select box takes the width of its longest option", async () => {
  const app = await harness();
  const before = box(app, "id:select-inherited").width;
  await app.press("id:select-inherited");
  await app.press("id:select-inherited-squash");
  await app.waitFor("id:select-inherited-squash", { state: "gone" });
  expect(box(app, "id:select-inherited").width).toBe(before);
});

test("a row stays lit while its menu is open", async () => {
  const app = await harness();
  for (const [row, item] of [["held-row", "held-item"], ["held-press", "held-press-item"]] as const) {
    await app.rightClick(`id:${row}`);
    await app.waitFor(`id:${item}`);
    await app.hover(`id:${item}`);
    await app.waitUntil(() => lit(app, item).length === 1);
    expect(filled(app, row)).toBe(true);
    await app.keyboard.press("escape");
    await app.waitFor(`id:${item}`, { state: "gone" });
    await app.hover("id:sheet-state");
    await app.waitUntil(() => !filled(app, row));
  }
  await app.hover("id:held-row");
  await app.press("id:held-more");
  await app.waitFor("id:held-more-item");
  await app.hover("id:held-more-item");
  await app.waitUntil(() => lit(app, "held-more-item").length === 1);
  expect(filled(app, "held-row")).toBe(true);
});

test("separators without an item on both sides collapse", async () => {
  const app = await harness();
  await app.press("id:rules-menu");
  await app.waitFor("id:rules-first");
  const trigger = box(app, "id:rules-menu");
  await app.waitUntil(() => ["rule-lead", "rule-double", "rule-trail"].every((id) => (app.layout(`id:${id}`)?.height ?? 0) === 0));
  expect(box(app, "id:rule-keep").height).toBe(1);
  const first = box(app, "id:rules-first");
  expect(first.y - (trigger.y + trigger.height)).toBe(6 + 4);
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

const inner = (outer: number) => outer - 2 * 4;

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
  const label = box(app, "id:value-long >> text:Default agent");
  expect(label.width).toBe(box(app, "id:value-short >> text:Default agent").width);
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
