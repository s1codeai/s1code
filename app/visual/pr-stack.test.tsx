import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`the pull request panel shows its native stack in ${locale}`, async () => {
    const app = await open("../App.tsx", {
      width: 1280, height: 800, platform: "macos", reducedMotion: true,
      storage: { locale, "details-card": "1" },
    });
    await app.waitFor("id:thread-pr-chip", { timeout: 10000 });
    await app.press("id:thread-pr-chip");
    await app.waitFor("id:pr-description");
    await app.waitFor("id:pr-stack-layer-2");
    await app.waitFor("id:pr-stack-layer-1");
    await app.waitFor("id:pr-stack-rebase");
    await app.waitFor("id:pr-merge");
    await app.screenshot(`app/shots/pr-stack-after-${locale}.png`);
    await app.press("id:pr-stack-rebase");
    await app.waitFor(locale === "en" ? "text:Confirm rebase" : "text:确认变基");
    await app.press("id:pr-stack-layer-2");
    await app.waitFor("text:Normalize parser input");
    await app.waitFor("id:pr-stack-rebase", { state: "gone" });
    await app.press("id:pr-stack-layer-1");
    await app.waitFor("id:pr-stack-rebase");
  }, 30000);
}

test("one chat can navigate and unlink individual PRs and issues", async () => {
  const app = await open("../App.tsx", {
    width: 1280, height: 800, platform: "macos", reducedMotion: true,
    storage: { locale: "en", "details-card": "1" },
  });
  const second = "Normalize parser input";
  await app.waitFor("id:thread-pr-chip", { timeout: 10000 });
  await app.press("id:thread-pr-chip");
  await app.waitFor("id:pr-panel-options");
  await app.press("id:pr-panel-options");
  await app.waitFor("id:pr-panel-manage");
  await app.press("id:pr-panel-manage");
  await app.waitFor("id:thread-pr-url");
  await app.type("id:thread-pr-url", "https://github.com/s1-test/demo/pull/2");
  await app.press("id:thread-pr-link");
  await app.waitFor(`id:thread-pr-dialog >> text:${second}`);
  await app.press("id:dialog-close");
  await app.waitFor("id:thread-pr-dialog", { state: "gone" });
  await app.waitFor("id:thread-pr-chip >> text:2 PRs");
  await app.press("id:thread-pr-chip");
  await app.waitFor("id:linked-items");
  await app.press("id:linked-add-issue");
  await app.waitFor("id:thread-issue-dialog");
  for (const [number, title] of [[3, "Reject empty keys"], [4, "Preserve escaped delimiters"]] as const) {
    await app.type("id:thread-issue-url", `https://github.com/s1-test/demo/issues/${number}`);
    await app.press("id:thread-issue-link");
    await app.waitFor(`id:thread-issue-dialog >> text:${title}`);
  }
  await app.press("id:dialog-close");
  await app.waitFor("id:thread-issue-dialog", { state: "gone" });
  await app.waitFor("id:thread-issue-chip >> text:2 issues");
  await app.waitFor("id:linked-items >> text:Preserve escaped delimiters");
  await app.waitUntil(() => app.texts().some((line) => line.includes("Checks · Passed · Approved")));
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "s1-test/demo#4");
  await app.waitFor("id:search-dialog >> text:fix parser");
  await app.press("id:search-dialog >> text:fix parser");
  await app.waitFor("id:search-dialog", { state: "gone" });
  const watch = async (number: number, action: "watch" | "unwatch") => {
    const item = `id:pr-${action}-s1-test/demo-${number}`;
    await app.press(`id:linked-options-pr-s1-test/demo-${number}`);
    await app.waitFor(item);
    await app.press(item);
    await app.waitFor(item, { state: "gone" });
  };
  await watch(2, "watch");
  await app.waitFor("id:linked-watching");
  await watch(1, "watch");
  await watch(1, "unwatch");
  await app.waitFor("id:linked-watching");
  await app.press("id:toggle-details");
  await app.waitFor("id:details-links");
  await app.press("id:details-links");
  await app.waitFor("id:details-linked-summary");
  await app.press("id:details-all-links");
  await app.waitFor("id:details-card", { state: "gone" });
  await app.press("id:linked-filter-pr");
  await app.waitFor("id:linked-items >> text:Reject empty keys", { state: "gone" });
  await app.press(`id:linked-items >> text:${second}`);
  await app.waitFor(`id:pr-panel >> text:${second}`);
  await app.press("id:pr-panel-options");
  await app.press("id:pr-unwatch-s1-test/demo-2");
  await app.waitFor("id:pr-unwatch-s1-test/demo-2", { state: "gone" });
  await app.press("id:pr-panel-options");
  await app.waitFor("id:pr-watch-s1-test/demo-2");
  await app.keyboard.press("escape");
  await app.waitFor("id:pr-watch-s1-test/demo-2", { state: "gone" });
  await app.press("id:tab-linked");
  await app.waitFor("id:linked-items");
  await app.waitFor("id:linked-items >> text:Reject empty keys", { state: "gone" });
  await app.press("id:linked-filter-all");
  await app.waitFor("id:linked-items >> text:Preserve escaped delimiters");
  await app.press("id:linked-items >> text:Preserve escaped delimiters");
  await app.waitFor("id:issue-panel >> text:Preserve escaped delimiters");
  await app.press("id:tab-linked");
  await app.waitFor("id:linked-items");
  await app.press("id:linked-options-issue-s1-test/demo-4");
  await app.waitFor("id:linked-unlink");
  await app.press("id:linked-unlink");
  await app.waitFor("id:linked-items >> text:Preserve escaped delimiters", { state: "gone" });
  await app.waitFor("id:linked-items >> text:Reject empty keys");
  await app.press("id:linked-options-pr-s1-test/demo-2");
  await app.waitFor("id:linked-unlink");
  await app.press("id:linked-unlink");
  await app.waitFor(`id:linked-items >> text:${second}`, { state: "gone" });
  await app.waitFor("id:linked-items >> text:Repair parser");
  await app.press("id:thread-pr-chip");
  await app.waitFor("id:pr-panel >> text:Repair parser");
}, 45000);

test("a native stack merge requires a second click", async () => {
  const app = await open("../App.tsx", {
    width: 1280, height: 800, platform: "macos", reducedMotion: true,
    storage: { locale: "en", "details-card": "1" },
  });
  await app.waitFor("id:thread-pr-chip", { timeout: 10000 });
  await app.press("id:thread-pr-chip");
  await app.waitFor("text:Merge through this PR");
  await app.press("id:pr-merge");
  await app.waitFor("text:Confirm merge");
  await app.press("id:pr-merge");
  await app.waitFor("id:pr-merge", { state: "gone" });
  await app.waitFor("id:pr-stack-layer-2");
  await app.waitFor("text:Merged");
}, 30000);
