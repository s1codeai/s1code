import { expect, open, test } from "nsh/test";
import { appReady } from "../LiveTestKit";

for (const action of ["Recovery", "Terminal"]) {
  for (const locale of ["en", "zh-CN"]) {
    test(`${action} automatically restores a removed checkout in ${locale}`, async () => {
      const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1280, height: 920, storage: { locale, "details-card": "1" } });
      await appReady(app);
      await app.press(`id:sidebar >> text:${action} ${locale}`);
      await app.waitFor("id:thread-title", { timeout: 20000 });
      await app.rightClick("id:thread-title");
      await app.waitFor("id:thread-menu-move-worktree");
      await app.press("id:thread-menu-move-worktree");
      await app.waitFor("id:confirm-dialog");
      await app.press("id:confirm-accept");
      await app.waitUntil(() => app.texts().some((text) => text.startsWith("s1code/")));

      await app.press("id:nav-settings");
      await app.press("id:settings-nav-worktrees");
      await app.press("id:worktree-list-open");
      await app.waitFor("id:settings-managed-worktrees");
      await app.waitUntil(() => app.texts().some((text) => text.includes("/worktrees/sandbox/")));
      const path = app.texts().find((text) => text.includes("/worktrees/sandbox/") && app.enabled(`id:remove-worktree-${text}`));
      expect(path).toBeTruthy();
      await app.press(`id:remove-worktree-${path}`);
      await app.waitFor("id:confirm-dialog");
      await app.press("id:confirm-accept");
      await app.waitFor(`id:managed-worktree-${path}`, { state: "gone" });
      await app.press("id:settings-back");
      expect(app.shows("id:worktree-restore")).toBe(false);

      if (action === "Terminal") {
        await app.keyboard.press("mod+j");
        await app.waitFor("id:terminal-view", { timeout: 20000 });
        await app.screenshot(`app/shots/worktree-auto-terminal-${locale}.png`);
        return;
      }
      await app.type("id:composer-input", "Keep this draft");
      await app.keyboard.press("enter");
      await app.waitFor("text:Keep this draft", { timeout: 20000 });
      await app.waitFor("id:thread-title");
      await app.screenshot(`app/shots/worktree-auto-send-${locale}.png`);
    });
  }
}
