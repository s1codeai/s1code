import { open, test } from "nsh/test";
import { appReady } from "../LiveTestKit";

for (const locale of ["en", "zh-CN"]) {
  test(`find the project sparse checkout setting in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true,
      platform: "macos", width: 1200, height: 860, storage: { locale, theme: "light" },
    });
    await appReady(app);
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-projects");
    await app.waitFor("id:settings-page-projects >> text:sparse-demo");
    const name = locale === "en" ? "Sparse checkout pattern file" : "稀疏检出模式文件";
    await app.type("id:settings-search", name);
    await app.waitFor(`text:${name}`);
    await app.press(`text:${name}`);
    const field = "id:setting-worktree-sparse-patterns";
    await app.waitFor(field);
    await app.screenshot(`app/shots/git-sparse-after-${locale}.png`);
  });
}
