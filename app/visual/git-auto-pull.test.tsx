import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`find automatic pull settings and project overrides in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true,
      platform: "macos", width: 1200, height: 860, storage: { locale, theme: "light" },
    });
    const workspace = "id:sidebar >> text:auto-pull-demo";
    const label = locale === "en" ? "Automatically pull" : "自动拉取";
    await app.waitFor(workspace);
    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog");
    await app.type("id:search-command", label);
    await app.press(`id:search-dialog >> text:${label}`);
    await app.waitFor("id:settings-auto-pull");
    await app.screenshot(`app/shots/git-auto-pull-after-${locale}.png`);
    await app.press("id:settings-back");
    await app.waitFor(workspace);
    await app.rightClick(workspace);
    await app.waitFor("id:workspace-menu-auto-pull");
    await app.hover("id:workspace-menu-auto-pull");
    await app.waitFor("id:workspace-auto-pull-default");
    await app.waitFor("id:workspace-auto-pull-on");
    await app.waitFor("id:workspace-auto-pull-off");
    await app.screenshot(`app/shots/git-auto-pull-menu-after-${locale}.png`);
  });
}
