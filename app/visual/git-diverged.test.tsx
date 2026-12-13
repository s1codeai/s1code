import { expect, open, test } from "nsh/test";
import { showGitActions } from "./GitTestKit";

for (const locale of ["en", "zh-CN"]) {
  test(`a diverged branch opens its commit graph in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1100, height: 740, storage: { locale, "details-card": "1" } });
    await showGitActions(app);
    const action = locale === "en" ? "Commit graph" : "提交图";
    await app.waitFor(`id:changes-git-action-primary >> text:${action}`, { timeout: 20000 });
    expect(app.enabled("id:changes-git-action-primary")).toBe(true);
    await app.press("id:changes-git-action-primary");
    await app.waitFor("id:history-panel");
    await app.screenshot(`app/shots/git-diverged-${locale}.png`);
  });
}
