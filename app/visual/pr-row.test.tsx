import { expect, open, test } from "nsh/test";

const copy = {
  en: { action: "Fix checks", status: "Checks · Failed", prompt: "Investigate and fix the failing checks" },
  "zh-CN": { action: "修复检查", status: "检查 · 未通过", prompt: "排查并修复" },
};

for (const locale of ["en", "zh-CN"] as const) {
  test(`a failing PR links to its checks and hands the fix to the composer in ${locale}`, async () => {
    const app = await open("../App.tsx", {
      width: 1280, height: 800, platform: "macos", reducedMotion: true,
      storage: { locale, "details-card": "1" },
    });
    await app.waitFor("id:details-links", { timeout: 10000 });
    await app.press("id:details-links");
    await app.waitFor(`id:details-pr-status >> text:${copy[locale].status}`);
    expect(app.shows("id:pr-merge")).toBe(false);
    expect(app.shows("id:pr-fix")).toBe(false);
    const title = app.layout("id:details-pr-open")!;
    expect(app.layout("id:details-pr-status")!.y).toBeGreaterThanOrEqual(title.y + title.height);
    await app.screenshot(`app/shots/pr-row-${locale}.png`);
    await app.setColorScheme("dark");
    await app.hover("id:details-pr-status");
    await app.screenshot(`app/shots/pr-row-${locale}-dark.png`);
    await app.press("id:details-pr-status");
    await app.waitFor("id:pr-panel >> text:build");
    await app.waitFor("id:details-links", { state: "gone" });
    expect(app.shows("id:pr-merge")).toBe(false);
    await app.waitFor(`id:pr-fix >> text:${copy[locale].action}`);
    await app.waitUntil(() => app.enabled("id:pr-fix"));
    await app.press("id:pr-fix");
    await app.waitUntil(() => app.texts().some((line) => line.includes(copy[locale].prompt)));
    await app.press("id:close-workbench");
    await app.waitFor("id:details-links");
    await app.press("id:details-links");
    await app.waitFor("id:details-pr-open");
    await app.press("id:details-pr-open");
    await app.waitFor("id:pr-panel >> text:build");
  }, 30000);
}
