import { expect, open, test } from "nsh/test";

test("selected Git changes can be committed with a generated message", async () => {
  const app = await open("../App.tsx", { width: 1280, height: 820, storage: { locale: "en", "details-card": "1" } });
  await app.waitFor("id:details-checkout >> text:main", { timeout: 20000 });
  await app.waitUntil(() => app.enabled("id:git-action-primary"), { timeout: 20000 });
  await app.press("id:git-action-primary");
  await app.waitFor("id:git-include-src/parser.rs");
  await app.press("id:git-include-src/parser.rs");
  expect(app.enabled("id:git-commit-confirm")).toBe(false);
  await app.press("id:git-include-src/parser.rs");
  await app.press("id:git-commit-generate");
  await app.waitFor("text:Update selected files");
  await app.screenshot("app/shots/git-commit-dialog.png");
  await app.press("id:git-commit-confirm");
  await app.waitFor("text:Commit to default branch?");
  await app.press("id:git-commit-confirm");
  await app.waitFor("id:git-commit-dialog", { state: "gone" });
  await app.waitUntil(() => !app.enabled("id:git-action-primary"), { timeout: 20000 });
});
