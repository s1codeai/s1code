import { open, test } from "nsh/test";
import { showGitActions } from "./GitTestKit";

for (const locale of ["en", "zh-CN"]) {
  test(`reports the fetched upstream after pulling in ${locale}`, async () => {
    const english = locale === "en";
    const app = await open("../App.tsx", { reducedMotion: true,
      platform: "macos", width: 1280, height: 820, storage: { locale, theme: "light", "details-card": "1" },
    });
    const title = `id:sidebar >> text:Pull ${locale}`;
    await app.waitFor(title, { timeout: 20000 });
    await app.press(title);
    await showGitActions(app);
    const action = "id:changes-git-action-primary";
    await app.waitUntil(() => app.accessibility(action)?.label === (english ? "Pull" : "拉取"));
    await app.press(action);
    await app.waitUntil(() => app.accessibility(action)?.label === (english ? "Pulled" : "已拉取"));
    await app.hover(action);
    await app.waitFor(`text:${english ? "Updated main from origin/release" : "已从 origin/release 更新 main"}`);
    await app.screenshot(`app/shots/git-pull-after-${locale}.png`);
  });
}
