import { open, test } from "nsh/test";

test("a Git workspace shows status and can launch from a ref or reuse a worktree", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1280, height: 820, storage: { locale: "en", "details-card": "1" } });
  await app.waitFor("id:composer-branch-picker >> text:main", { timeout: 20000 });
  await app.screenshot("app/shots/worktree-toolbar.png");
  await app.press("id:nav-new");
  await app.waitFor("id:new-project-menu");
  await app.waitFor("id:new-worktree-toggle");
  await app.press("id:new-worktree-toggle");
  await app.waitFor("id:new-branch-menu >> text:From main");
  await app.press("id:new-branch-menu");
  await app.press("id:branch-picker-ref-alternate");
  await app.waitFor("id:new-branch-menu >> text:From alternate");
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
  await app.waitFor("id:new-branch-menu >> text:s1code/fix-parser");
  await app.waitUntil(() => app.accessibility("id:new-worktree-toggle")?.pressed === "true");
  await app.press("id:nav-new");
  await app.waitUntil(() => app.accessibility("id:new-worktree-toggle")?.pressed === "false");
  await app.press("id:new-branch-menu");
  await app.press("id:branch-picker-ref-s1code/fix-parser");
  await app.waitFor("id:new-branch-menu >> text:s1code/fix-parser");
  await app.waitUntil(() => app.accessibility("id:new-worktree-toggle")?.pressed === "true");
});

test("the workspace and base selectors fit a compact window in zh-CN", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 860, height: 760, storage: { locale: "zh-CN" } });
  await app.waitFor("id:thread-title", { timeout: 20000 });
  await app.press("id:nav-new");
  await app.waitFor("id:new-worktree-toggle");
  await app.press("id:new-worktree-toggle");
  await app.waitFor("id:new-branch-menu >> text:从 main");
  await app.screenshot("app/shots/worktree-composer-zh.png");
});
