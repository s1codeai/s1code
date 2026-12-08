import { open, test } from "nsh/test";

const url = "https://github.com/s1-test/demo/issues/2";
const title = "Investigate the parser regression";

for (const locale of ["en", "zh-CN"]) {
  test(`link, read, and unlink a GitHub issue in an existing chat in ${locale}`, async () => {
    const app = await open("../App.tsx", {
      width: 1280, height: 800, platform: "macos", reducedMotion: true,
      storage: { locale, "details-card": "1" },
    });
    const manage = locale === "en" ? "Manage linked issues" : "管理关联议题";
    async function manageIssues() {
      await app.keyboard.press("mod+k");
      await app.waitFor("id:search-dialog");
      await app.type("id:search-command", manage);
      await app.press(`id:search-dialog >> text:${manage}`);
      await app.waitFor("id:thread-issue-dialog");
    }
    await app.waitFor("id:details-card");
    await app.screenshot(`app/shots/issue-links-before-${locale}.png`);
    await manageIssues();
    await app.type("id:thread-issue-url", url);
    await app.press("id:thread-issue-link");
    await app.waitFor("id:thread-issue-row");
    await app.press("id:dialog-close");
    await app.waitFor("id:thread-issue-dialog", { state: "gone" });
    await app.waitFor("id:thread-issue-chip");
    await app.press("id:details-issue-row");
    await app.waitFor("id:issue-description");
    await app.waitFor(`id:issue-panel >> text:${title}`);
    await app.screenshot(`app/shots/issue-links-after-${locale}.png`);
    const completed = locale === "en" ? "Completed" : "已完成";
    const openState = locale === "en" ? "Open" : "打开";
    const alternateState = `text:${locale === "en" ? "Not planned" : "不计划处理"}`;
    await app.press("id:issue-state-menu");
    await app.press(`text:${completed}`);
    await app.waitFor(alternateState, { state: "gone" });
    await app.waitUntil(() => app.texts().includes(completed));
    await app.press("id:issue-state-menu");
    await app.press(`text:${openState}`);
    await app.waitFor(alternateState, { state: "gone" });
    await app.waitUntil(() => app.texts().includes(openState));
    await manageIssues();
    await app.press("id:thread-issue-unlink");
    await app.waitFor("id:thread-issue-row", { state: "gone" });
    await app.press("id:dialog-close");
    await app.waitFor("id:thread-issue-chip", { state: "gone" });
  }, 40000);
}
