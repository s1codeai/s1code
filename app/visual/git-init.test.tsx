import { expect, open, test } from "nsh/test";
import { showGitActions } from "./GitTestKit";

for (const locale of ["en", "zh-CN"]) {
  test(`initializes Git from the changes panel, the command palette, and new chat in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const label = zh ? "初始化 Git" : "Initialize Git";
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1280, height: 820, storage: { locale, "details-card": "1" } });
    const shot = async (name: string) => {
      if (!zh) await app.screenshot(`app/shots/git-init-${name}.png`);
    };
    const search = async (query: string) => {
      await app.keyboard.press("mod+k");
      await app.waitFor("id:search-dialog");
      await app.type("id:search-command", query);
    };

    await app.waitFor(`id:sidebar >> text:Plain details ${locale}`, { timeout: 20000 });
    await app.press(`id:sidebar >> text:Plain details ${locale}`);
    await showGitActions(app);
    await app.waitFor("id:changes-git-action-initialize");
    expect(app.shows(`id:changes-git-action-initialize >> text:${label}`)).toBe(true);
    await shot("details-before");
    await app.press("id:changes-git-action-initialize");
    await app.waitUntil(() => app.enabled("id:changes-git-action-menu"));
    await app.waitFor("id:changes-git-action-initialize", { state: "gone" });
    await shot("details-after");

    await app.press(`id:sidebar >> text:Plain search ${locale}`);
    await showGitActions(app);
    await app.waitFor("id:changes-git-action-initialize");
    await search(label);
    await app.waitFor(`id:search-dialog >> text:${label}`);
    await shot("search-before");
    await app.press(`id:search-dialog >> text:${label}`);
    await app.waitFor("id:search-dialog", { state: "gone" });
    await app.waitUntil(() => app.enabled("id:changes-git-action-menu"));
    await search(label);
    await app.waitFor(`id:search-dialog >> text:${zh ? "没有结果" : "No results"}`);
    await shot("search-after");
    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog", { state: "gone" });

    const folder = `plain-new-${locale}`;
    await search(folder);
    await app.press(`id:search-dialog >> text:${zh ? `在 ${folder} 中新建对话` : `New chat in ${folder}`}`);
    await app.waitFor("id:new-git-initialize");
    expect(app.shows(`id:new-git-initialize >> text:${label}`)).toBe(true);
    await shot("new-before");
    await app.press("id:nav-search");
    await app.waitFor(`id:search-dialog >> text:${label}`);
    await app.keyboard.press("escape");
    await app.waitFor("id:search-dialog", { state: "gone" });
    await app.press("id:new-git-initialize");
    await app.waitFor("id:new-git-initialize", { state: "gone" });
    await app.waitFor(`text:${zh
      ? "创建首个 Git 提交后即可使用 Worktree。你可以先在当前检出目录开始。"
      : "Create an initial Git commit to use a worktree. You can start in the current checkout."}`);
    await shot("new-after");
  });
}
