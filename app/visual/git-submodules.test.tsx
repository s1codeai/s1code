import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`select a worktree submodule mode in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true,
      platform: "macos", width: 1280, height: 950, storage: { locale, theme: "light" },
    });
    const english = locale === "en";
    const label = english ? "Submodules" : "子模块";
    const setting = "id:setting-worktree-submodules";
    const recursive = english ? "Recursive" : "递归初始化";
    await app.waitFor("id:nav-search");
    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog");
    await app.type("id:search-command", label);
    await app.press(`id:search-dialog >> text:${label}`);
    await app.waitFor(`${setting} >> text:${recursive}`);
    await app.screenshot(`app/shots/git-submodules-after-${locale}.png`);
    await app.press(setting);
    await app.waitFor("id:setting-worktree-submodules-none");
    await app.screenshot(`app/shots/git-submodules-modes-${locale}.png`);
    await app.press("id:setting-worktree-submodules-topLevel");
    await app.waitFor(`${setting} >> text:${english ? "Top level only" : "仅顶层"}`);
    await app.press(setting);
    await app.press("id:setting-worktree-submodules-recursive");
    await app.waitFor(`${setting} >> text:${recursive}`);
  });
}
