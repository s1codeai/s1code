import { expect, open, test } from "nsh/test";

type App = Awaited<ReturnType<typeof open>>;
type Item = "commit-only" | "push-only" | "create-pr" | "publish";
type Expected = { primary: string; enabled: boolean; menu?: Partial<Record<Item, boolean>>; notice?: boolean; changes?: string };

const local = "Uncommitted";
const remote = "vs origin/main";
const expected: Record<string, Expected> = {
  plain: { primary: "Initialize Git", enabled: true },
  unborn: { primary: "Commit", enabled: true, menu: { "commit-only": true, publish: true }, changes: local },
  "local-clean": { primary: "Publish repository", enabled: true, menu: { "commit-only": false, publish: true }, changes: local },
  "local-dirty": { primary: "Commit", enabled: true, menu: { "commit-only": true, publish: true }, changes: local },
  "local-untracked": { primary: "Commit", enabled: true, menu: { "commit-only": true, publish: true }, changes: local },
  "local-staged": { primary: "Commit", enabled: true, menu: { "commit-only": true, publish: true }, changes: local },
  "local-slow-hook": { primary: "Commit", enabled: true, menu: { "commit-only": true, publish: true }, changes: local },
  "detached-clean": { primary: "Commit", enabled: false, menu: { "commit-only": false }, notice: true, changes: "vs main" },
  "detached-dirty": { primary: "Commit", enabled: false, menu: { "commit-only": false }, notice: true, changes: "vs main" },
  "merge-conflict": { primary: "Commit", enabled: false, menu: { "commit-only": true }, changes: local },
  "merge-resolved": { primary: "Commit", enabled: true, menu: { "commit-only": true }, changes: local },
  "main-synced": { primary: "Commit", enabled: false, changes: remote },
  "main-dirty": { primary: "Commit & push", enabled: true, menu: { "commit-only": true, "push-only": false, "create-pr": false }, changes: remote },
  "main-ahead": { primary: "Push", enabled: true, menu: { "commit-only": false, "push-only": true, "create-pr": false }, changes: remote },
  "main-behind": { primary: "Pull", enabled: true, menu: { "commit-only": false, "push-only": false, "create-pr": false }, notice: true, changes: remote },
  "main-diverged": { primary: "Sync branch", enabled: false, changes: remote },
  "main-dirty-behind": { primary: "Commit", enabled: true, menu: { "commit-only": true, "push-only": false, "create-pr": false }, changes: remote },
  "main-dirty-ahead": { primary: "Commit & push", enabled: true, menu: { "commit-only": true, "push-only": true, "create-pr": false }, changes: remote },
  "feat-new": { primary: "Push", enabled: false, changes: remote },
  "feat-ahead": { primary: "Push", enabled: true, menu: { "commit-only": false, "push-only": true, "create-pr": false }, changes: remote },
  "feat-dirty": { primary: "Commit & push", enabled: true, menu: { "commit-only": true, "push-only": false, "create-pr": false }, changes: remote },
  "feat-pushed": { primary: "Commit", enabled: false, changes: remote },
  "feat-behind": { primary: "Pull", enabled: true, menu: { "commit-only": false, "push-only": false, "create-pr": false }, notice: true, changes: remote },
  "gh-main-synced": { primary: "Commit", enabled: false, changes: remote },
  "gh-main-dirty": { primary: "Commit & push", enabled: true, menu: { "commit-only": true, "push-only": false, "create-pr": false }, changes: remote },
  "gh-main-ahead": { primary: "Push", enabled: true, menu: { "commit-only": false, "push-only": true, "create-pr": false }, changes: remote },
  "gh-feat-new": { primary: "Push", enabled: false, changes: remote },
  "gh-feat-ahead": { primary: "Push & create PR", enabled: true, menu: { "commit-only": false, "push-only": true, "create-pr": true }, changes: remote },
  "gh-feat-dirty": { primary: "Commit, push & create PR", enabled: true, menu: { "commit-only": true, "push-only": false, "create-pr": false }, changes: remote },
  "gh-feat-pushed": { primary: "Create PR", enabled: true, menu: { "commit-only": false, "push-only": false, "create-pr": true }, changes: remote },
  "gh-feat-pushed-ahead": { primary: "Push & create PR", enabled: true, menu: { "commit-only": false, "push-only": true, "create-pr": true }, changes: remote },
  "gh-feat-level": { primary: "Commit", enabled: false, changes: remote },
  "gh-feat-behind": { primary: "Pull", enabled: true, menu: { "commit-only": false, "push-only": false, "create-pr": false }, notice: true, changes: remote },
  "gh-feat-diverged": { primary: "Sync branch", enabled: false, changes: remote },
  "gh-pr-synced": { primary: "Commit", enabled: false, changes: remote },
  "gh-pr-dirty": { primary: "Commit & push", enabled: true, menu: { "commit-only": true, "push-only": false }, changes: remote },
  "gh-pr-ahead": { primary: "Push", enabled: true, menu: { "commit-only": false, "push-only": true }, changes: remote },
  "gh-pr-behind": { primary: "Pull", enabled: true, menu: { "commit-only": false, "push-only": false }, notice: true, changes: remote },
};
const items: Item[] = ["commit-only", "push-only", "create-pr", "publish"];
const reasons: Record<string, string> = {
  "main-synced": "Branch is up to date. No action needed.",
  "main-diverged": "Branch has diverged from upstream. Rebase/merge first.",
  "feat-new": "No local commits to push.",
  "detached-dirty": "Check out a branch before committing or pushing.",
  "merge-conflict": "Resolve and stage all conflicts before committing.",
  "local-dirty": "Commit all changes, message generated",
  "local-clean": "Create a GitHub repository and push",
  "main-dirty": "Commit all changes, then push",
  "main-ahead": "Push local commits to the remote",
  "main-behind": "Fast-forward to the upstream branch",
  "gh-feat-dirty": "Commit all, push, and open a PR",
  "gh-feat-ahead": "Push this branch and open a PR",
  "gh-feat-pushed": "Open a PR for this branch",
};

async function show(app: App, state: string) {
  const title = `State ${state}`;
  await app.press(`id:sidebar >> text:${title}`);
  await app.waitFor(`id:thread-title >> text:${title}`);
  await app.waitFor("id:details-card");
}

async function settle(app: App, label: string) {
  await app.waitFor(`id:git-action-primary >> text:${label}`, { timeout: 15000 });
}

async function check(app: App, state: string, want: Expected) {
  await show(app, state);
  if (want.primary === "Initialize Git") {
    await app.waitFor("id:git-action-initialize >> text:Initialize Git", { timeout: 15000 });
    expect(app.shows("id:git-action-primary")).toBe(false);
    expect(app.shows("id:details-changes")).toBe(false);
    await app.screenshot(`app/shots/git-state-${state}.png`);
    return;
  }
  await settle(app, want.primary);
  expect(app.enabled("id:git-action-primary")).toBe(want.enabled);
  expect(app.shows(`id:details-changes >> text:${want.changes}`)).toBe(true);
  expect(app.enabled("id:git-action-menu")).toBe(want.menu !== undefined);
  const reason = reasons[state];
  if (reason) {
    await app.hover("id:git-action-primary");
    await app.waitFor(`text:${reason}`);
    await app.screenshot(`app/shots/git-state-${state}-reason.png`);
  }
  if (want.menu) {
    await app.press("id:git-action-menu");
    await app.waitFor("id:git-action-commit-only");
    const shown = Object.fromEntries(items.filter((item) => app.shows(`id:git-action-${item}`))
      .map((item) => [item, app.enabled(`id:git-action-${item}`)]));
    expect(shown).toEqual(want.menu);
    expect(app.shows("id:git-action-notice")).toBe(want.notice === true);
    const row = app.layout("id:details-git-actions")!;
    const item = app.layout("id:git-action-commit-only")!;
    expect(Math.abs(item.x - 5 - row.x)).toBeLessThanOrEqual(1);
    expect(Math.abs(item.width + 10 - row.width)).toBeLessThanOrEqual(1);
  }
  await app.screenshot(`app/shots/git-state-${state}.png`);
  if (want.menu) {
    await app.keyboard.press("escape");
    await app.waitFor("id:git-action-commit-only", { state: "gone" });
  }
}

test("every checkout state offers the git action its repository allows", async () => {
  const app = await open("../App.tsx", { width: 1280, height: 2600, platform: "macos", reducedMotion: true,
    storage: { locale: "en", "details-card": "1" } });
  await app.waitFor("id:sidebar >> text:State plain", { timeout: 20000 });
  for (const [state, want] of Object.entries(expected)) {
    await check(app, state, want);
  }
}, 400000);

test("git actions stay available and report on one line while a turn runs", async () => {
  const app = await open("../App.tsx", { width: 1280, height: 2600, platform: "macos", reducedMotion: true,
    storage: { locale: "en", "details-card": "1" } });
  await app.waitFor("id:sidebar >> text:State plain", { timeout: 20000 });
  const oneLine = () => expect(app.layout("id:details-git-actions")!.height).toBe(32);

  await show(app, "main-behind");
  await settle(app, "Pull");
  await app.type("id:composer-input", "Check the parser again");
  await app.press("id:send");
  await app.waitFor("id:approval-dock", { timeout: 15000 });
  expect(app.enabled("id:git-action-primary")).toBe(true);
  await app.press("id:git-action-primary");
  await app.waitFor("id:git-action-primary >> text:Pulled", { timeout: 20000 });
  expect(app.shows("id:approval-dock")).toBe(true);
  oneLine();
  await app.screenshot("app/shots/git-flow-running-pulled.png");

  await show(app, "local-slow-hook");
  await settle(app, "Commit");
  await app.type("id:composer-input", "Check the parser again");
  await app.press("id:send");
  await app.waitFor("id:approval-dock", { timeout: 15000 });
  expect(app.enabled("id:git-action-primary")).toBe(true);
  await app.hover("id:git-action-primary");
  await app.waitFor("text:Commit all changes, message generated");
  await app.screenshot("app/shots/git-flow-hover-primary.png");
  await app.hover("id:git-action-menu");
  await app.waitFor("text:Git action options");
  await app.screenshot("app/shots/git-flow-hover-menu.png");
  await app.press("id:git-action-primary");
  await app.waitFor("id:git-action-primary >> text:Committing...", { timeout: 20000 });
  expect(app.shows("id:git-action-menu")).toBe(false);
  oneLine();
  await app.screenshot("app/shots/git-flow-committing.png");
  await app.waitFor("id:git-action-primary >> text:Committed", { timeout: 20000 });
  expect(app.shows("id:approval-dock")).toBe(true);
  oneLine();
  await app.screenshot("app/shots/git-flow-committed.png");
  await app.hover("id:details-changes");
  await settle(app, "Publish repository");
  expect(app.enabled("id:git-action-primary")).toBe(true);
}, 120000);

test("the Chinese labels cover the same states", async () => {
  const app = await open("../App.tsx", { width: 1280, height: 2600, platform: "macos", reducedMotion: true,
    storage: { locale: "zh-CN", "details-card": "1" } });
  await app.waitFor("id:sidebar >> text:State plain", { timeout: 20000 });
  await show(app, "gh-feat-ahead");
  await settle(app, "推送并创建 PR");
  await app.screenshot("app/shots/git-state-zh-push-create-pr.png");
  await show(app, "local-clean");
  await settle(app, "发布仓库");
  await app.waitFor("id:details-changes >> text:未提交");
  await show(app, "detached-dirty");
  await settle(app, "提交");
  await app.press("id:git-action-menu");
  await app.waitFor("id:git-action-notice >> text:HEAD 处于游离状态：请先检出分支，再提交、推送或创建拉取请求。");
  await app.screenshot("app/shots/git-state-zh-detached.png");
}, 60000);
