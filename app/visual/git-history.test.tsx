import { expect, open, test } from "nsh/test";

type App = Awaited<ReturnType<typeof open>>;

async function showThread(app: App, state: string) {
  const title = `Graph ${state}`;
  await app.waitFor(`id:sidebar >> text:${title}`, { timeout: 20000 });
  await app.press(`id:sidebar >> text:${title}`);
  await app.waitFor(`id:thread-title >> text:${title}`);
}

async function openFromLauncher(app: App) {
  await app.keyboard.press("mod+alt+b");
  await app.waitFor("id:launch-history");
  await app.press("id:launch-history");
  await app.waitFor("id:history-panel");
}

test("commit graph opens from the workbench, shows files, and loads an older page on scroll", async () => {
  const app = await open("../App.tsx", { width: 1280, height: 800, platform: "macos", reducedMotion: true,
    storage: { theme: "light", "details-card": "1", "workbench-width": "400" } });
  await showThread(app, "linear");
  await app.keyboard.press("mod+shift+d");
  await app.waitFor("id:diff-panel");
  await app.press("id:workbench-add-trigger");
  await app.waitFor("id:add-history");
  await app.screenshot("app/shots/history-entry-light.png");
  await app.press("id:add-history");
  await app.waitFor("text:Finish the parser cleanup");
  await app.screenshot("app/shots/history-linear-light.png");
  await app.hover("text:Finish the parser cleanup");
  await app.waitFor("id:history-commit-card");
  await app.waitUntil(() => app.texts().some((text) => text.includes("The thread now reports the input it could not read.")));
  await app.waitFor("id:history-copy-sha");
  await app.screenshot("app/shots/history-hover-light.png");
  await app.hover("id:history-toolbar");
  await app.waitFor("id:history-commit-card", { state: "gone" });
  await app.press("text:Finish the parser cleanup");
  await app.waitFor("id:history-file-head.txt");
  await app.screenshot("app/shots/history-expanded-light.png");
  await app.press("id:history-file-head.txt");
  await app.waitFor("id:workbench-diff");
  await app.waitFor("id:diff-file-head.txt");
  await app.press("id:tab-history");
  await app.waitFor("text:Finish the parser cleanup");
  expect(app.shows("text:Format the parser")).toBe(false);
  await app.scroll("id:history-scroll", 3500);
  await app.waitFor("text:Linear commit 6");
  await app.scroll("id:history-scroll", 600);
  await app.waitFor("text:Format the parser");
}, 45000);

test("a compact Chinese graph distinguishes merges, divergence, dirty, empty, and plain checkouts", async () => {
  const app = await open("../App.tsx", { width: 1080, height: 760, platform: "macos", reducedMotion: true,
    storage: { theme: "dark", locale: "zh-CN", "details-card": "1", "workbench-width": "360" } });
  await showThread(app, "merge");
  await app.waitFor("id:details-changes");
  await app.press("id:details-checkout-options");
  await app.waitFor("id:details-open-history");
  await app.press("id:details-open-history");
  await app.waitFor("text:Merge retry metrics");
  await app.waitFor("text:v0.9.0");
  await app.screenshot("app/shots/history-merge-dark.png");

  await showThread(app, "diverged");
  await openFromLauncher(app);
  await app.waitFor("id:history-incoming");
  await app.waitFor("id:history-outgoing");
  await app.waitFor("text:Document upstream defaults");
  await app.screenshot("app/shots/history-diverged-dark.png");

  await showThread(app, "dirty");
  await openFromLauncher(app);
  await app.waitFor("id:history-uncommitted");
  await app.press("id:history-uncommitted");
  await app.waitFor("id:history-file-draft.md");
  await app.screenshot("app/shots/history-dirty-dark.png");

  await showThread(app, "empty");
  await openFromLauncher(app);
  await app.waitFor("id:history-empty >> text:还没有提交。");
  await app.screenshot("app/shots/history-empty-dark.png");

  await showThread(app, "plain");
  await openFromLauncher(app);
  await app.waitFor("text:此工作区不是 Git 仓库。");
  await app.screenshot("app/shots/history-plain-dark.png");
}, 60000);
