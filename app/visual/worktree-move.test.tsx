import { open, test } from "nsh/test";

test("the thread menu can move a local checkout to a worktree", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1280, height: 820, storage: { locale: "en", "details-card": "1" } });
  await app.waitFor("id:composer-branch-picker >> text:main", { timeout: 20000 });
  await app.rightClick("id:thread-title");
  await app.waitFor("text:New thread on branch");
  await app.screenshot("app/shots/move-worktree-menu.png");
  await app.waitFor("id:thread-menu-move-worktree");
  await app.keyboard.press("escape");
  await app.keyboard.press("mod+k");
  await app.type("id:search-command", "Move to new worktree");
  await app.waitFor("text:Move to new worktree");
  await app.keyboard.press("enter");
  await app.waitFor("id:confirm-dialog");
  await app.press("id:confirm-cancel");
  await app.rightClick("id:thread-title");
  await app.press("id:thread-menu-move-worktree");
  await app.waitFor("id:confirm-dialog");
  await app.press("id:confirm-accept");
  await app.waitUntil(() => app.texts().some((text) => text.startsWith("s1code/")));
});
