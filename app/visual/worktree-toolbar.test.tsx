import { open, test } from "nsh/test";

test("a Git workspace shows its branch and local changes", async () => {
  const app = await open("../App.tsx", { width: 1280, height: 820, storage: { locale: "en", "details-card": "1" } });
  await app.waitFor("text:main · 1 changed file", { timeout: 20000 });
  await app.waitFor("id:details-branch");
  await app.screenshot("app/shots/worktree-toolbar.png");
  await app.press("id:nav-new");
  await app.waitFor("id:new-project-menu");
  await app.screenshot("app/shots/worktree-composer.png");
});
