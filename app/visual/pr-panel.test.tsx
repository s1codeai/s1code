import { expect, open, test, type App } from "nsh/test";

function expectPullRequestRowInPlace(app: App) {
  const row = app.layout("id:details-pr-open")!;
  const checkout = app.layout("id:details-checkout")!;
  const changes = app.layout("id:details-changes")!;
  expect(row.y).toBeGreaterThanOrEqual(checkout.y + checkout.height);
  expect(row.y + row.height).toBeLessThanOrEqual(changes.y);
}

for (const locale of ["en", "zh-CN"]) {
  test(`the PR panel opens each read-only view in ${locale}`, async () => {
    const app = await open("../App.tsx", {
      width: 1280, height: 800, platform: "macos", reducedMotion: true,
      storage: { locale, "details-card": "1" },
    });
    await app.waitFor("id:thread-pr-chip", { timeout: 10000 });
    await app.press("id:thread-pr-chip");
    await app.waitFor("id:pr-description");
    await app.screenshot(`app/shots/pr-panel-after-${locale}.png`);
    await app.press("id:pr-tab-changes");
    await app.waitFor("id:pr-changes");
    await app.press("id:pr-tab-commits");
    await app.waitFor("text:Update parser");
    await app.press("id:pr-tab-checks");
    await app.waitFor("text:build");
    await app.screenshot(`app/shots/pr-panel-checks-${locale}.png`);
    await app.press("id:pr-tab-reviews");
    await app.waitFor("text:The parser handles empty keys.");
  }, 40000);
}

test("mark ready and merge only after the second click", async () => {
  const app = await open("../App.tsx", {
    width: 1280, height: 800, platform: "macos", reducedMotion: true,
    storage: { locale: "en", "details-card": "1" },
  });
  await app.waitFor("id:details-pr-action", { timeout: 10000 });
  expectPullRequestRowInPlace(app);
  await app.press("id:details-pr-open");
  await app.waitFor("id:pr-mark-ready");
  await app.press("id:pr-mark-ready");
  await app.waitFor("id:pr-merge");
  await app.press("id:pr-merge-method");
  await app.press("text:Rebase and merge");
  await app.press("id:pr-merge");
  await app.waitFor("text:Confirm merge");
  await app.press("id:pr-merge");
  await app.waitFor("text:Merged");
  await app.waitFor("id:tab-pr >> id:tab-pr-merged");
  await app.waitFor("id:pr-merge", { state: "gone" });
  await app.waitFor("id:details-pr-action", { state: "gone" });
  expectPullRequestRowInPlace(app);
}, 30000);
