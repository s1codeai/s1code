import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`open a PR checkout in a new chat in ${locale}`, async () => {
    const english = locale === "en";
    const app = await open("../App.tsx", {
      platform: "macos", width: english ? 1280 : 860, height: 800,
      storage: { locale, "details-card": "1" }, reducedMotion: true,
    });
    await app.waitFor("id:details-branch-picker", { timeout: 10000 });
    if (english) {
      await app.press("id:details-branch-picker");
      await app.type("id:branch-picker-commands", "#1");
      await app.waitFor("id:branch-picker-pull-request");
      await app.screenshot("app/shots/pr-thread-picker-en.png");
      await app.press("id:branch-picker-pull-request");
    } else {
      await app.keyboard.press("mod+k");
      await app.waitFor("id:search-dialog");
      await app.type("id:search-command", "从拉取请求新建对话");
      await app.press("id:search-dialog >> text:从拉取请求新建对话");
      await app.waitFor("id:pr-thread-reference");
      await app.type("id:pr-thread-reference", "gh pr checkout https://github.com/s1-test/demo/pull/1");
    }
    await app.waitFor("id:pr-thread-preview");
    await app.screenshot(`app/shots/pr-thread-after-${locale}.png`);
    await app.press("id:pr-thread-worktree");
    await app.waitFor("id:pr-thread-draft", { timeout: 10000 });
    await app.waitFor("id:pr-thread-dialog", { state: "gone" });
    await app.screenshot(`app/shots/pr-thread-draft-${locale}.png`);
    await app.type("id:new-input", english ? "Review the pull request" : "评审这个拉取请求");
    await app.keyboard.press("enter");
    await app.waitFor("id:thread-pr-chip", { timeout: 10000 });
    await app.waitFor("id:composer-branch-picker >> text:review/parser");
  }, 40000);
}
