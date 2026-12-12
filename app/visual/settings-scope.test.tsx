import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`settings scope in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: { locale } });
    await app.waitFor("id:sidebar", { timeout: 20000 });
    await app.press("id:nav-settings");
    await app.waitFor("id:settings-nav-general");
    await app.press("id:settings-nav-general");
    await app.waitFor("id:settings-page-general");
    expect(app.shows("id:settings-scope")).toBe(false);
    for (const page of ["providers", "chat", "workspaces", "source-control", "diffs", "sharing", "archived", "about"]) {
      await app.press(`id:settings-nav-${page}`);
      await app.waitFor(`id:settings-page-${page}`);
      if (page === "chat" || page === "workspaces" || page === "source-control") await app.waitFor("id:settings-scope");
      else expect(app.shows("id:settings-scope")).toBe(false);
      if (page === "source-control") await app.waitFor("id:settings-source-control-git");
      if (page === "sharing") await app.waitFor("id:sharing-machine");
      for (const theme of ["light", "dark"] as const) {
        await app.setColorScheme(theme);
        await app.screenshot(`app/shots/settings-scope-after-${page}-${locale}-${theme}.png`);
      }
    }
    await app.press("id:settings-nav-chat");
    await app.waitFor("id:settings-chat-project");
    await app.press("id:settings-chat-project");
    await app.waitFor("text:sandbox");
    await app.press("text:sandbox");
    const inherited = locale === "en" ? "Inherit machine default" : "继承机器默认";
    await app.waitFor(`id:setting-continue-after-restart >> text:${inherited}`);
    await app.press("id:setting-continue-after-restart");
    await app.waitFor("id:setting-continue-after-restart-off");
    await app.press("id:setting-continue-after-restart-off");
    await app.waitFor(`id:setting-continue-after-restart >> text:${locale === "en" ? "Off" : "关闭"}`);
    await app.press("id:setting-continue-after-restart");
    await app.waitFor("id:setting-continue-after-restart-default");
    await app.press("id:setting-continue-after-restart-default");
    await app.waitFor(`id:setting-continue-after-restart >> text:${inherited}`);
    const steer = locale === "en" ? "Steer" : "插话";
    await app.waitFor(`id:setting-follow-up >> text:${inherited}`);
    await app.waitFor(`text:${locale === "en" ? "Machine default · Queue" : "机器默认 · 排队"}`);
    await app.press("id:setting-follow-up");
    await app.waitFor("id:setting-follow-up-steer");
    await app.press("id:setting-follow-up-steer");
    await app.waitFor(`id:setting-follow-up >> text:${steer}`);
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`app/shots/settings-scope-after-project-${locale}-${theme}.png`);
    }
    await app.press("id:settings-nav-source-control");
    await app.waitFor("id:setting-repository-scope >> text:sandbox");
    expect(app.shows("id:setting-git-fetch-interval")).toBe(false);
    await app.press("id:settings-nav-chat");
    await app.waitFor(`id:setting-follow-up >> text:${steer}`);
    await app.press("id:setting-follow-up");
    await app.waitFor("id:setting-follow-up-default");
    await app.press("id:setting-follow-up-default");
    await app.waitFor(`id:setting-follow-up >> text:${inherited}`);
    await app.press("id:settings-chat-project");
    await app.waitFor("id:settings-chat-project-default");
    await app.press("id:settings-chat-project-default");
    await app.waitFor(`id:setting-follow-up >> text:${locale === "en" ? "Queue" : "排队"}`);
  }, 60000);
}
