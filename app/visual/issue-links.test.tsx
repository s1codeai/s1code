import { expect, open, test } from "nsh/test";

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
    await app.press("id:thread-issue-chip");
    await app.waitFor(`id:linked-items >> text:${title}`);
    await app.waitUntil(() => app.texts().includes(locale === "en" ? "s1-reviewer · 2 comments" : "s1-reviewer · 2 条评论"));
    if (locale === "zh-CN") {
      await app.setColorScheme("dark");
      await app.setViewport(414, 820);
      await app.waitFor("id:open-drawer");
      await app.screenshot("app/shots/linked-items-zh-CN.png");
      await app.setViewport(1280, 800);
      await app.waitFor("id:sidebar");
      await app.setColorScheme("light");
    }
    await app.press("id:toggle-details");
    await app.waitFor("id:details-links");
    await app.press("id:details-links");
    await app.waitFor("id:details-issue-row");
    await app.press("id:details-issue-row");
    await app.waitFor("id:issue-description");
    await app.waitFor(`id:issue-panel >> text:${title}`);
    await app.waitFor("id:issue-load-older");
    await app.waitUntil(() => app.texts().some((line) => line.includes(locale === "en" ? "Closes this issue" : "合并后关闭议题")));
    await app.waitUntil(() => app.texts().some((line) => line.includes(locale === "en" ? "Mentions this issue" : "提及此议题")));
    await app.press("id:issue-load-older");
    await app.waitFor("text:Original report");
    await app.waitFor("id:issue-load-older", { state: "gone" });
    expect(app.texts().filter((line) => line.includes("Latest observation")).length).toBe(1);
    await app.screenshot(`app/shots/issue-links-after-${locale}.png`);
    await app.press("id:issue-refresh");
    await app.waitFor("id:issue-refresh-failed");
    await app.waitFor("text:Original report");
    await app.waitFor("text:Latest observation");
    await app.press("id:issue-refresh");
    await app.waitFor("id:issue-refresh-failed", { state: "gone" });
    await app.waitFor("id:issue-load-older");
    await app.waitFor("text:Original report", { state: "gone" });
    if (locale === "en") {
      const openList = async () => {
        await app.press("id:issue-panel-options");
        await app.waitFor("id:issue-view-all");
        await app.press("id:issue-view-all");
        await app.waitFor("id:issue-panel-manage", { state: "gone" });
        await app.waitFor("id:forge-scroll");
      };
      const target = `id:forge-scroll >> text:${title}`;
      await openList();
      await app.waitFor("id:forge-scroll >> text:Release checklist");
      await app.type("id:forge-search", "parser");
      await app.waitFor("id:forge-scroll >> text:Parser fixture 10");
      await app.waitFor("id:forge-scroll >> text:Release checklist", { state: "gone" });
      await app.scroll("id:forge-scroll", 5000);
      await app.waitUntil(() => app.layout("id:forge-more")?.clipped === false);
      await app.press("id:forge-more");
      await app.waitFor("id:forge-more-retry");
      await app.waitFor("id:forge-scroll >> text:Parser fixture 10");
      await app.press("id:forge-more-retry");
      await app.waitFor("id:forge-more-retry", { state: "gone" });
      await app.waitFor(target);
      await app.scroll("id:forge-scroll", 5000);
      await app.screenshot("app/shots/issue-links-scrolled.png");
      await app.waitUntil(() => app.layout(target)?.clipped === false);
      await app.press(target);
      await app.waitFor("id:forge-open-thread");
      await app.press("id:forge-refresh");
      await app.waitFor("id:forge-partial-error");
      await app.waitFor("id:forge-detail >> id:issue-description");
      await app.waitFor(target);
      await app.press("id:forge-refresh");
      await app.waitFor("id:forge-partial-error", { state: "gone" });
      await app.waitFor("id:forge-open-thread");
      await app.press("id:forge-open-thread");
      await app.waitFor("id:search-dialog >> text:fix parser");
      await app.press("id:search-dialog >> text:fix parser");
      await app.waitFor("id:issue-description");
      await openList();
      await app.waitUntil(() => app.layout(target)?.clipped === false);
      await app.press(target);
      await app.waitFor("id:forge-detail >> id:issue-description");
      await app.screenshot("app/shots/issue-links-return.png");
      await app.waitUntil(() => app.layout(target)?.clipped === false);
      await app.press("id:forge-open-thread");
      await app.waitFor("id:search-dialog >> text:fix parser");
      await app.press("id:search-dialog >> text:fix parser");
      await app.waitFor("id:issue-state-menu");
    }
    const completed = locale === "en" ? "Completed" : "已完成";
    const openState = locale === "en" ? "Open" : "打开";
    const alternateState = `text:${locale === "en" ? "Not planned" : "不计划处理"}`;
    await app.press("id:issue-state-menu");
    await app.press(`text:${completed}`);
    await app.waitFor(alternateState, { state: "gone" });
    await app.waitUntil(() => app.texts().includes(completed));
    await app.press("id:tab-linked");
    const source = locale === "en" ? ", Linked by you" : "，由你关联";
    await app.waitFor(`id:linked-items >> text:s1-test/demo #2 · ${completed}${source}`);
    await app.press(`id:linked-items >> text:${title}`);
    await app.waitFor("id:issue-state-menu");
    await app.press("id:issue-state-menu");
    await app.press(`text:${openState}`);
    await app.waitFor(alternateState, { state: "gone" });
    await app.waitUntil(() => app.texts().includes(openState));
    await manageIssues();
    await app.press("id:thread-issue-unlink");
    await app.waitFor("id:thread-issue-row", { state: "gone" });
    await app.press("id:dialog-close");
    await app.waitFor("id:thread-issue-chip", { state: "gone" });
  }, 60000);
}
