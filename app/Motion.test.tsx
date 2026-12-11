import { expect, open, test } from "nsh/test";

test("notices, reveals and swaps land in their end state with motion on", async () => {
  const app = await open("./MotionHarness.tsx", { reducedMotion: false, clock: {}, width: 480, height: 420 });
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
  await app.clock?.runFor(1000);
  await app.waitFor("id:details", { state: "gone" });
  await app.press("id:bump");
  await app.clock?.runFor(1000);
  await app.waitUntil(() => app.texts().includes("1"));
  expect(app.shows("id:count")).toBe(true);
});
