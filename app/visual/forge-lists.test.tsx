import { open, test } from "nsh/test";

const shots = "app/shots/forge-lists";
const pr = "Repair parser";
const issue = "Investigate the parser regression";

for (const scenario of [
  { locale: "en", width: 1280, height: 800, theme: "light", pr: "Pull requests", issues: "Issues", filters: "Filters", state: "Closed" },
  { locale: "zh-CN", width: 414, height: 820, theme: "dark", pr: "拉取请求", issues: "议题", filters: "筛选", state: "已关闭" },
]) {
  test(`browse GitHub pull requests and issues in ${scenario.locale} at ${scenario.width}px`, async () => {
    const app = await open("../App.tsx", {
      width: scenario.width, height: scenario.height, platform: "macos", reducedMotion: true,
      storage: { locale: scenario.locale, "details-card": "1" },
    });
    await app.setViewport(scenario.width, scenario.height);
    if (scenario.theme === "dark") await app.setColorScheme("dark");
    await app.waitFor("id:thread-pr-chip", { timeout: 10000 });
    await app.press("id:thread-pr-chip");
    await app.waitFor("id:pr-description");
    await app.screenshot(`${shots}-pr-entry-${scenario.locale}.png`);
    await app.press("id:pr-panel-options");
    await app.press("id:pr-view-all");
    await app.waitFor("id:forge-page-pullRequests");
    await app.waitFor(`id:forge-row >> text:${pr}`);
    await app.screenshot(`${shots}-pr-list-${scenario.locale}.png`);

    await app.press("id:forge-row-checks");
    await app.waitFor("id:forge-checks-popover >> text:build");
    await app.screenshot(`${shots}-checks-${scenario.locale}.png`);
    await app.keyboard.press("escape");
    await app.waitFor("id:forge-checks-popover", { state: "gone" });
    await app.press("id:forge-open-row");
    await app.waitFor("id:forge-detail >> id:pr-description");
    if (scenario.width > 1000) {
      await app.keyboard.press("mod+alt+b");
      await app.waitFor("id:forge-detail", { state: "gone" });
      await app.keyboard.press("mod+alt+b");
      await app.waitFor("id:forge-detail >> id:pr-description");
    }
    await app.press("id:forge-open-thread");
    await app.waitFor("id:search-dialog >> text:fix parser");
    await app.press("id:search-dialog >> text:fix parser");
    await app.waitFor("id:pr-panel");
    await app.waitFor("id:forge-page-pullRequests", { state: "gone" });
    await app.press("id:pr-panel-options");
    await app.waitFor("id:pr-view-all");
    await app.press("id:pr-view-all");
    await app.waitFor("id:forge-open-row");
    await app.press("id:forge-open-row");
    await app.waitFor("id:forge-detail >> id:pr-description");
    await app.press("id:forge-detail-close");
    await app.waitFor("id:forge-detail", { state: "gone" });

    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog");
    await app.type("id:search-command", scenario.issues);
    await app.press(`id:search-dialog >> text:${scenario.issues}`);
    await app.waitFor("id:forge-page-issues");
    await app.waitFor(`id:forge-row >> text:${issue}`);
    await app.screenshot(`${shots}-issues-list-${scenario.locale}.png`);
    await app.press("id:forge-filters");
    await app.waitFor("id:forge-state");
    await app.screenshot(`${shots}-filters-${scenario.locale}.png`);
    await app.press("id:forge-state");
    await app.press(`text:${scenario.state}`);
    if (scenario.width < 600) await app.press("id:forge-close-filters");
    else await app.keyboard.press("escape");
    await app.waitFor("id:forge-state", { state: "gone" });
    await app.waitFor("id:forge-empty-filtered");
    await app.screenshot(`${shots}-filtered-${scenario.locale}.png`);
  }, 60000);
}

test("save a view and retry a failed GitHub search", async () => {
  const app = await open("../App.tsx", { width: 1280, height: 800, platform: "macos", reducedMotion: true });
  await app.waitFor("id:thread-pr-chip", { timeout: 10000 });
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "Pull requests");
  await app.screenshot(`${shots}-command-en.png`);
  await app.press("id:search-dialog >> text:Pull requests");
  await app.waitFor(`id:forge-row >> text:${pr}`);
  await app.press("id:forge-views");
  await app.press("text:Save current view");
  await app.waitFor("id:forge-view-dialog");
  await app.type("id:forge-view-name", "Parser work");
  await app.press("id:forge-save-view");
  await app.waitFor("id:forge-view-dialog", { state: "gone" });
  await app.type("id:forge-search", "fixture-error");
  await app.submit("id:forge-search");
  await app.waitFor("id:forge-empty-error");
  await app.screenshot(`${shots}-error-en.png`);
  await app.press("id:forge-retry");
  await app.waitFor("id:forge-empty-results");
  await app.screenshot(`${shots}-empty-en.png`);
  await app.press("id:forge-views");
  await app.press("id:forge-saved-view >> text:Parser work");
  await app.waitFor(`id:forge-row >> text:${pr}`);
  await app.press("id:forge-open-row");
  await app.waitFor("id:forge-detail");
  await app.press("id:forge-start-thread");
  await app.press("id:forge-checkout-worktree");
  await app.waitFor("id:pr-thread-dialog");
  await app.waitFor("id:pr-thread-preview");
  await app.press("id:dialog-close");
  await app.waitFor("id:pr-thread-dialog", { state: "gone" });
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "Issues");
  await app.press("id:search-dialog >> text:Issues");
  await app.waitFor(`id:forge-row >> text:${issue}`);
  await app.press("id:forge-detail-close");
  await app.press("id:forge-open-row");
  await app.waitFor("id:forge-detail >> id:issue-description");
  await app.press("id:issue-load-older");
  await app.waitFor("id:forge-detail >> text:Original report");
  await app.press("id:forge-start-thread");
  await app.waitFor("id:forge-draft-issue");
  await app.type("id:new-input", "Review the parser issue");
  await app.submit("id:new-input");
  await app.waitFor("id:thread-issue-chip", { timeout: 10000 });
  await app.press("id:thread-issue-chip");
  await app.waitFor(`id:linked-items >> text:${issue}`);
  await app.press(`id:linked-items >> text:${issue}`);
  await app.waitFor("id:issue-panel");
  await app.press("id:issue-panel-options");
  await app.press("id:issue-view-all");
  await app.waitFor("id:forge-page-issues");
  await app.waitFor(`id:forge-row >> text:${issue}`);
}, 70000);
