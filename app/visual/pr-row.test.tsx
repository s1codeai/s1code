import { expect, open, test } from "nsh/test";

const copy = {
  en: { status: "1 of 1 checks failed", prompt: "Investigate and fix the failing checks" },
  "zh-CN": { status: "1 项检查中 1 项失败", prompt: "排查并修复" },
};

for (const locale of ["en", "zh-CN"] as const) {
  test(`a failing PR links to its checks and hands the fix to the composer in ${locale}`, async () => {
    const app = await open("../App.tsx", {
      width: 1280, height: 800, platform: "macos", reducedMotion: true,
      storage: { locale, "details-card": "1" },
    });
    await app.waitFor("id:details-links", { timeout: 10000 });
    await app.press("id:details-links");
    await app.waitFor(`id:pull-gate-checks >> text:${copy[locale].status}`);
    expect(app.shows("id:pr-merge")).toBe(false);
    expect(app.shows("id:pr-fix")).toBe(false);
    const title = app.layout("id:details-pr-open")!;
    expect(app.layout("id:pull-gate-checks")!.y).toBeGreaterThanOrEqual(title.y + title.height);
    await app.screenshot(`app/shots/pr-row-${locale}.png`);
    await app.setColorScheme("dark");
    await app.hover("id:pull-gate-checks");
    await app.screenshot(`app/shots/pr-row-${locale}-dark.png`);
    await app.waitFor("id:pull-failed-check >> text:build");
    expect(app.enabled("id:details-pr-fix")).toBe(true);
    await app.press("id:details-pr-open");
    await app.waitFor("id:pr-panel");
    await app.waitFor("id:details-pr-open", { state: "gone" });
    expect(app.shows("id:pr-merge")).toBe(false);
    await app.press("id:pr-panel-options");
    await app.press("id:pr-ask-in-chat");
    await app.press("id:pr-fix-findings");
    await app.waitUntil(() => app.texts().some((line) => line.includes(copy[locale].prompt)));
  }, 30000);
}
