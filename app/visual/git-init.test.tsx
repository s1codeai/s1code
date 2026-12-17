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
    await app.waitFor(`id:new-git-menu >> text:${zh ? "未使用 Git" : "Not using Git"}`);
    await shot("new-before");
    await app.press("id:nav-search");
    await app.waitFor(`id:search-dialog >> text:${label}`);
    await app.keyboard.press("escape");
    await app.waitFor("id:search-dialog", { state: "gone" });
    await app.press("id:new-git-menu");
    await app.waitFor(`id:new-git-initialize >> text:${label}`);
    await app.press("id:new-git-initialize");
    await app.waitFor("id:new-git-menu", { state: "gone" });
    await app.waitFor("id:new-worktree-toggle");
    expect(app.enabled("id:new-worktree-toggle")).toBe(false);
    await shot("new-after");
  });
}
