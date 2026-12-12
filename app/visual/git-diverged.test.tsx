import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`a diverged branch identifies the disabled sync action in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1100, height: 740, storage: { locale, "details-card": "1" } });
    const action = locale === "en" ? "Sync branch" : "同步分支";
    await app.waitFor(`id:git-action-primary >> text:${action}`, { timeout: 20000 });
    expect(app.enabled("id:git-action-primary")).toBe(false);
    await app.screenshot(`app/shots/git-diverged-${locale}.png`);
  });
}
