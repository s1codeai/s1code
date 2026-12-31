import { expect, open, test } from "nsh/test";
import { showGitActions } from "./GitTestKit";

for (const locale of ["en", "zh-CN"]) {
  test(`the merge commit uses the complete staging area in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1280, height: 820, storage: { locale, "details-card": "1" } });
    await showGitActions(app);
    await app.waitFor("id:changes-git-action-primary", { timeout: 20000 });
    await app.waitUntil(() => app.enabled("id:changes-git-action-menu"));
    await app.press("id:changes-git-action-menu");
    await app.press("id:changes-git-action-commit-only");
    await app.waitFor("id:git-commit-dialog");
    await app.waitFor(locale === "en"
      ? "text:The merge commit includes all staged changes."
      : "text:合并提交将包含所有已暂存的改动。");
    expect(app.shows("id:git-include-merge.txt")).toBe(false);
    expect(app.shows("id:git-commit-on-branch")).toBe(false);
    await app.screenshot(`app/shots/git-merge-${locale}.png`);
  });
}
