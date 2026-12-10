import { expect, open, test, type App } from "nsh/test";

const copy = {
  en: { action: "Fix checks", status: "Checks · Failed", prompt: "Investigate and fix the failing checks" },
  "zh-CN": { action: "修复检查", status: "检查 · 未通过", prompt: "排查并修复" },
};

function expectRowsStacked(app: App) {
  const checkout = app.layout("id:details-checkout")!;
  const title = app.layout("id:details-pr-open")!;
  const status = app.layout("id:details-pr-status")!;
  const action = app.layout("id:details-pr-action")!;
  const git = app.layout("id:details-git-actions")!;
  const changes = app.layout("id:details-changes")!;
  expect(title.y).toBeGreaterThanOrEqual(checkout.y + checkout.height);
  expect(status.y).toBeGreaterThanOrEqual(title.y + title.height);
  expect(action.y).toBeGreaterThanOrEqual(status.y);
  expect(action.y + action.height).toBeLessThanOrEqual(status.y + status.height);
  expect(git.y).toBeGreaterThanOrEqual(status.y + status.height);
  expect(changes.y).toBeGreaterThanOrEqual(git.y + git.height);
}

for (const locale of ["en", "zh-CN"] as const) {
  test(`a failing PR explains itself under its title and hands the fix to the composer in ${locale}`, async () => {
    const app = await open("../App.tsx", {
      width: 1280, height: 800, platform: "macos", reducedMotion: true,
      storage: { locale, "details-card": "1" },
    });
    await app.waitFor(`id:details-pr-action >> text:${copy[locale].action}`, { timeout: 10000 });
    await app.waitFor(`id:details-pr-status >> text:${copy[locale].status}`);
    expectRowsStacked(app);
    await app.screenshot(`app/shots/pr-row-${locale}.png`);
    for (const target of ["details-location", "details-branch-picker", "details-checkout-options", "details-pr-open", "details-pr-action", "git-action-primary", "git-action-menu", "details-changes"]) {
      await app.hover(`id:${target}`);
      await app.screenshot(`app/shots/pr-row-${locale}-hover-${target}.png`);
    }
    await app.setColorScheme("dark");
    await app.hover("id:git-action-menu");
    await app.screenshot(`app/shots/pr-row-${locale}-dark.png`);
    await app.press("id:details-pr-action");
    await app.waitUntil(() => app.texts().some((line) => line.includes(copy[locale].prompt)));
    expectRowsStacked(app);
  }, 30000);
}
