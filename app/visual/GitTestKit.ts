import type { open } from "nsh/test";

export async function showGitActions(app: Awaited<ReturnType<typeof open>>, scope?: string) {
  await app.waitFor("id:details-changes", { timeout: 20000 });
  await app.press("id:details-changes");
  await app.waitFor("id:changes-summary");
  if (scope) await app.waitUntil(() => app.texts().some((line) => line.startsWith(`${scope} · `)));
  await app.press("id:toggle-workbench");
  await app.waitFor("id:diff-panel");
  await app.waitFor("id:changes-summary", { state: "gone" });
}
