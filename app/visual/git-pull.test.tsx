import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`reports the fetched upstream after pulling in ${locale}`, async () => {
    const english = locale === "en";
    const app = await open("../App.tsx", {
      platform: "macos", width: 1280, height: 820, storage: { locale, theme: "light", "details-card": "1" },
    });
    const title = `id:sidebar >> text:Pull ${locale}`;
    await app.waitFor(title, { timeout: 20000 });
    await app.press(title);
    const action = "id:git-action-primary";
    await app.waitFor(`${action} >> text:${english ? "Pull" : "拉取"}`);
    await app.press(action);
    await app.waitFor(`id:toast >> text:${english ? "Pulled" : "已拉取"}`);
    await app.waitFor(`id:toast >> text:${english ? "Updated main from origin/release" : "已从 origin/release 更新 main"}`);
    await app.waitFor(`${action} >> text:${english ? "Commit" : "提交"}`);
    await app.screenshot(`app/shots/git-pull-after-${locale}.png`);
  });
}
