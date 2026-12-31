import { expect, open, test } from "nsh/test";
import { showGitActions } from "./GitTestKit";

const words = {
  en: { action: "Sync branch", handed: "Added to the message box" },
  "zh-CN": { action: "同步分支", handed: "已写进输入框" },
};

for (const locale of ["en", "zh-CN"] as const) {
  test(`a diverged branch is handed to the agent in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1100, height: 740, storage: { locale, "details-card": "1" } });
    await showGitActions(app);
    await app.waitFor(`id:changes-git-action-primary >> text:${words[locale].action}`, { timeout: 20000 });
    expect(app.enabled("id:changes-git-action-primary")).toBe(true);
    await app.press("id:changes-git-action-primary");
    await app.waitFor(`id:changes-git-action-primary >> text:${words[locale].handed}`);
    expect(app.shows("id:history-panel")).toBe(false);
    await app.screenshot(`app/shots/git-diverged-${locale}.png`);
  });
}
