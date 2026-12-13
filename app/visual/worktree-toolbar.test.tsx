import { open, test } from "nsh/test";

test("a Git workspace shows status and can launch from a ref or reuse a worktree", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1280, height: 820, storage: { locale: "en", "details-card": "1" } });
  await app.waitFor("id:composer-branch-picker >> text:main", { timeout: 20000 });
  await app.waitFor("id:details-checkout-options");
  await app.screenshot("app/shots/worktree-toolbar.png");
  await app.press("id:nav-new");
  await app.waitFor("id:new-project-menu");
  await app.waitFor("text:Current checkout");
  await app.press("id:new-worktree-mode");
  await app.press("id:new-mode-worktree");
  await app.waitFor("text:From main");
  await app.press("id:new-worktree-base");
  await app.press("id:new-worktree-ref-alternate");
  await app.waitFor("text:From alternate");
  await app.screenshot("app/shots/worktree-composer.png");
  await app.type("id:new-input", "Fix the parser separately");
  await app.press("id:new-send");
  await app.waitFor("id:composer-input", { timeout: 20000 });
  await app.waitFor("id:approval-once", { timeout: 20000 });
  await app.press("id:approval-once");
  await app.waitFor("id:composer-branch-picker >> text:s1code/fix-parser", { timeout: 20000 });
  await app.screenshot("app/shots/worktree-sidebar-en.png");
  await app.rightClick("id:thread-title");
  await app.press("id:thread-menu-new-on-branch");
  await app.waitFor("text:Current worktree");
  await app.press("id:nav-new");
  await app.waitFor("text:Current checkout");
  await app.press("id:new-worktree-mode");
  await app.waitFor("text:Previous worktree (s1code/fix-parser)");
  await app.press("id:new-mode-existing");
  await app.waitFor("text:Current worktree");
});

test("the workspace and base selectors fit a compact window in zh-CN", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 860, height: 760, storage: { locale: "zh-CN" } });
  await app.waitFor("id:thread-title", { timeout: 20000 });
  await app.press("id:nav-new");
  await app.waitFor("text:当前检出");
  await app.press("id:new-worktree-mode");
  await app.press("id:new-mode-worktree");
  await app.waitFor("text:从 main 创建");
  await app.screenshot("app/shots/worktree-composer-zh.png");
});
