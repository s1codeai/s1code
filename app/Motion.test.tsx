import { expect, open, test } from "nsh/test";

test("notices, reveals and swaps land in their end state with motion on", async () => {
  const app = await open("./MotionHarness.tsx", { reducedMotion: false, platform: "macos", clock: {}, width: 480, height: 420 });
  await app.waitFor("id:toggle-notice");
  await app.press("id:toggle-notice");
  await app.waitFor("id:notice >> text:Branch changed from main");
  await app.clock?.runFor(1000);
  expect(app.shows("id:notice")).toBe(true);
  await app.press("id:toggle-notice");
  await app.clock?.runFor(1000);
  await app.waitFor("id:notice", { state: "gone" });
  await app.press("id:toggle-details");
  await app.waitFor("id:details");
  await app.press("id:toggle-details");
  await app.clock?.runFor(50);
  await app.press("id:toggle-details");
  await app.clock?.runFor(200);
  await app.waitFor("id:details");
  await app.press("id:toggle-details");
  await app.clock?.runFor(1000);
  await app.waitFor("id:details", { state: "gone" });
  await app.press("id:bump");
  await app.clock?.runFor(1000);
  await app.waitUntil(() => app.texts().includes("1"));
  expect(app.shows("id:count")).toBe(true);
});

test("a wait shows once it lasts, and at once when its view comes back later", async () => {
  const app = await open("./MotionHarness.tsx", { reducedMotion: true, platform: "macos", clock: {}, width: 480, height: 420 });
  await app.waitFor("id:toggle-waiting");
  await app.press("id:toggle-waiting");
  await app.clock?.runFor(600);
  expect(app.shows("id:waiting")).toBe(false);
  await app.clock?.runFor(300);
  expect(app.shows("id:waiting")).toBe(true);
  await app.press("id:toggle-waiting");
  expect(app.shows("id:waiting")).toBe(false);
  await app.press("id:toggle-waiting");
  expect(app.shows("id:waiting")).toBe(true);
});

test("the sidebar drops a press on a row something else just moved, and only for a moment", async () => {
  const app = await open("./ShiftHarness.tsx", { reducedMotion: true, platform: "macos", clock: {}, width: 420, height: 360 });
  await app.waitFor("id:row-a");
  await app.clock?.runFor(1100);
  await app.press("id:row-a");
  expect(app.texts()).not.toContain("a");
  await app.clock?.runFor(500);
  await app.press("id:row-a");
  await app.waitUntil(() => app.texts().includes("a"));
  await app.clock?.runFor(600);
  await app.press("id:shuffle");
  await app.press("id:row-c");
  await app.waitUntil(() => app.texts().includes("c"));
});

test("a notice chip handed an equal chip again keeps its button and its press", async () => {
  const app = await open("./MotionHarness.tsx", { reducedMotion: true, platform: "macos", clock: {}, width: 480, height: 420 });
  await app.press("id:toggle-chip");
  await app.waitFor("id:harness-chip");
  await app.clock!.runFor(100);
  const before = app.workCounts();
  await app.clock!.runFor(1000);
  const after = app.workCounts();
  expect(after.ops - before.ops).toBeGreaterThan(0);
  expect(after.mountItems - before.mountItems).toBe(0);
  await app.press("id:harness-chip");
  await app.waitFor("id:chip-presses >> text:1");
});

test("chips that no longer fit fold the background count first and never the one waiting for an answer", async () => {
  const app = await open("./MotionHarness.tsx", { reducedMotion: true, platform: "macos", width: 480, height: 640 });
  const width = (id: string) => app.layout(`id:${id}`)!.width;
  await app.press("id:room-445");
  await app.waitFor("id:crowd-background");
  await app.waitUntil(() => width("crowd-background") > 100);
  const [reply, worktree] = [width("crowd-reply"), width("crowd-worktree")];
  await app.press("id:room-330");
  await app.waitUntil(() => width("crowd-background") < 60);
  expect(width("crowd-reply")).toBe(reply);
  expect(width("crowd-worktree")).toBe(worktree);
  await app.press("id:room-240");
  await app.waitUntil(() => width("crowd-worktree") < worktree);
  expect(width("crowd-reply")).toBe(reply);
  await app.press("id:room-445");
  await app.waitUntil(() => width("crowd-background") > 100);
  expect(width("crowd-worktree")).toBe(worktree);
});

test("a chip something else just pushed aside ignores a press for a moment", async () => {
  const app = await open("./MotionHarness.tsx", { reducedMotion: true, platform: "macos", clock: {}, width: 480, height: 640 });
  await app.press("id:toggle-tasks");
  await app.press("id:room-445");
  await app.waitFor("id:crowd-reply");
  await app.press("id:crowd-reply");
  await app.waitFor("id:crowd-presses >> text:1");
  await app.press("id:toggle-tasks");
  await app.waitFor("id:crowd-background");
  await app.press("id:crowd-reply");
  await app.clock!.runFor(400);
  expect(app.shows("id:crowd-presses >> text:1")).toBe(true);
  await app.clock!.runFor(200);
  await app.press("id:crowd-reply");
  await app.waitFor("id:crowd-presses >> text:2");
});

test("an arriving chip starts as a circle, opens to its text and folds away when it leaves", async () => {
  const app = await open("./MotionHarness.tsx", { reducedMotion: false, platform: "macos", clock: {}, width: 480, height: 640 });
  const width = () => app.layout("id:crowd-background")!.width;
  await app.press("id:toggle-tasks");
  await app.press("id:room-445");
  await app.waitFor("id:crowd-reply");
  await app.clock!.runFor(600);
  await app.press("id:toggle-tasks");
  await app.waitFor("id:crowd-background");
  await app.clock!.runFor(40);
  expect(width()).toBe(28);
  await app.clock!.runFor(400);
  expect(width()).toBeGreaterThan(100);
  await app.press("id:toggle-tasks");
  await app.clock!.runFor(100);
  expect(width()).toBe(28);
  await app.clock!.runFor(300);
  expect(app.count("id:crowd-background")).toBe(0);
});
