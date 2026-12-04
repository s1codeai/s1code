import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`a removed worktree can be restored in ${locale}`, async () => {
    const app = await open("../App.tsx", { width: 1280, height: 920, storage: { locale } });
    await app.waitFor("id:git-status", { timeout: 20000 });
    await app.rightClick("id:thread-title");
    if (app.shows("id:thread-menu-move-worktree")) {
      await app.press("id:thread-menu-move-worktree");
      await app.waitFor("id:confirm-dialog");
      await app.press("id:confirm-accept");
      await app.waitUntil(() => app.texts().some((text) => text.startsWith("s1code/")));
    } else {
      await app.keyboard.press("escape");
    }

    await app.press("id:nav-settings");
    await app.press("id:settings-nav-workspaces");
    await app.waitFor("id:settings-managed-worktrees");
    await app.waitUntil(() => app.texts().some((text) => text.includes("/worktrees/sandbox/")));
    const path = app.texts().find((text) => text.includes("/worktrees/sandbox/"));
    expect(path).toBeTruthy();
    await app.press(`id:remove-worktree-${path}`);
    await app.waitFor("id:confirm-dialog");
    await app.press("id:confirm-accept");
    await app.waitFor(`id:managed-worktree-${path}`, { state: "gone" });
    await app.press("id:settings-back");
    await app.waitFor("id:worktree-removed");
    await app.waitFor("id:worktree-restore");
    await app.type("id:composer-input", "Keep this draft");
    await app.keyboard.press("enter");
    expect(app.shows("id:worktree-removed")).toBe(true);
    await app.screenshot(`app/shots/worktree-recovery-${locale}.png`);
    await app.press("id:worktree-restore");
    await app.waitFor("id:worktree-removed", { state: "gone" });
    await app.waitFor("id:git-status");
  });
}
