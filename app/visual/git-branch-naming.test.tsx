import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`find worktree branch naming and edit its mode in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true,
      platform: "macos", width: 1200, height: 860, storage: { locale },
    });
    const label = locale === "en" ? "Worktree branch naming" : "Worktree 分支命名";
    const mode = "id:setting-branch-naming-mode";
    const prefix = "id:setting-branch-name-prefix";
    await app.waitFor("id:nav-search");
    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog");
    await app.type("id:search-command", label);
    await app.press(`id:search-dialog >> text:${label}`);
    await app.waitFor(prefix);
    await app.waitUntil(() => app.value(prefix) === "s1code");
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`app/shots/git-branch-naming-after-${locale}-${theme}.png`);
    }
    await app.press(mode);
    await app.press("id:setting-branch-naming-mode-custom");
    await app.waitFor("id:setting-branch-name-instructions");
    await app.screenshot(`app/shots/git-branch-naming-custom-${locale}.png`);
    await app.press(mode);
    await app.press("id:setting-branch-naming-mode-static");
    await app.waitFor(prefix);
  });
}
