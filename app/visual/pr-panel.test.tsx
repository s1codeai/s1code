import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`the PR panel opens each detail tab in ${locale}`, async () => {
    const app = await open("../App.tsx", {
      width: 1280, height: 800, platform: "macos", reducedMotion: true,
      storage: { locale, "details-card": "1" },
    });
    await app.waitFor("id:details-links", { timeout: 10000 });
    await app.press("id:details-links");
    await app.waitFor("id:details-pr-open");
    await app.press("id:details-pr-open");
    await app.waitFor("id:pr-description");
    await app.screenshot(`app/shots/pr-panel-after-${locale}.png`);
    await app.waitFor("text:Update parser");
    await app.waitFor("text:The parser handles empty keys.");
    await app.press("id:pr-checks-toggle");
    await app.waitFor("id:pr-checks >> text:build");
    await app.screenshot(`app/shots/pr-panel-checks-${locale}.png`);
    await app.press("id:pr-tab-changes");
    await app.waitFor("id:pr-changes");
    await app.screenshot(`app/shots/pr-panel-changes-${locale}.png`);
  }, 40000);
}

test("mark ready immediately and merge after confirmation", async () => {
  const app = await open("../App.tsx", {
    width: 1280, height: 800, platform: "macos", reducedMotion: true,
    storage: { locale: "en", "details-card": "1" },
  });
  await app.waitFor("id:details-links", { timeout: 10000 });
  await app.press("id:details-links");
  await app.waitFor("id:details-pr-open");
  expect(app.shows("id:pr-mark-ready")).toBe(false);
  expect(app.shows("id:pr-merge")).toBe(false);
  await app.press("id:details-pr-open");
  await app.waitUntil(() => app.enabled("id:pr-mark-ready"));
  await app.press("id:pr-mark-ready");
  await app.waitUntil(() => app.enabled("id:pr-merge"));
  await app.press("id:pr-merge-method");
  await app.press("text:Rebase and merge");
  await app.press("id:pr-merge");
  await app.waitFor("id:pr-merge >> text:Merge into main?");
  await app.press("id:pr-refresh");
  expect(app.shows("id:pr-merge >> text:Merge into main?")).toBe(true);
  await app.press("id:pr-merge");
  await app.waitFor("text:Merged");
  await app.waitFor("id:tab-pr >> id:tab-pr-merged");
  await app.waitFor("id:pr-merge", { state: "gone" });
  await app.press("id:close-workbench");
  await app.waitFor("id:toggle-workbench");
  expect(app.shows("id:details-links")).toBe(true);
  expect(app.shows("id:details-pr-open")).toBe(false);
}, 30000);
