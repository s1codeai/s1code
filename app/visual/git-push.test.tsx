import { open, test } from "nsh/test";

test("committing and pushing keeps the upstream and hook output visible", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1280, height: 820, storage: { locale: "en", "details-card": "1" } });
  await app.waitFor("id:details-checkout >> text:main", { timeout: 20000 });
  await app.waitFor("id:git-action-primary", { timeout: 20000 });
  await app.waitUntil(() => app.enabled("id:git-action-primary"), { timeout: 20000 });
  await app.waitFor("text:Commit & push");
  await app.press("id:git-action-primary");
  await app.waitFor("id:confirm-dialog >> text:Commit & push to default branch?");
  await app.screenshot("app/shots/git-commit-push-dialog.png");
  await app.press("id:confirm-accept");
  await app.waitFor("id:git-action-primary >> text:Committed and pushed", { timeout: 20000 });
  await app.waitUntil(() => app.enabled("id:git-action-menu"), { timeout: 20000 });
  await app.press("id:git-action-menu");
  await app.press("id:git-push-output");
  await app.waitFor("text:Upstream origin/main");
  await app.waitUntil(() => app.texts().some((text) => text.includes("local pre-push output")));
  await app.screenshot("app/shots/git-push-output.png");
});
