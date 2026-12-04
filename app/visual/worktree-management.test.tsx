import { open, test } from "nsh/test";

test("Worktrees lists linked checkouts and reports why cleanup keeps them", async () => {
  const app = await open("../App.tsx", { width: 1280, height: 920, storage: { locale: "en" } });
  await app.waitFor("id:git-status", { timeout: 20000 });
  await app.press("id:nav-new");
  await app.waitFor("text:Current checkout");
  await app.press("id:new-worktree-mode");
  await app.press("id:new-mode-worktree");
  await app.type("id:new-input", "A managed worktree");
  await app.press("id:new-send");
  await app.waitFor("id:approval-once", { timeout: 20000 });
  await app.press("id:approval-once");
  await app.waitFor("text:s1code/fix-parser · Clean", { timeout: 20000 });
  await app.keyboard.press("mod+k");
  await app.type("id:search-command", "Worktrees");
  await app.waitFor("text:Worktrees");
  await app.keyboard.press("enter");
  await app.waitFor("id:settings-managed-worktrees");
  await app.waitFor("text:Provider session is still open");
  await app.screenshot("app/shots/managed-worktrees.png");
  await app.scroll("id:settings-page-scroll", 650);
  await app.press("id:worktree-cleanup-run");
  await app.scroll("id:settings-page-scroll", 700);
  await app.waitFor("text:0 removed, 1 kept, 0 failed");
  await app.screenshot("app/shots/worktree-cleanup-report.png");
});
