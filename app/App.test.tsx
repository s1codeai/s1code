import { expect, open, test, type App } from "nsh/test";

const wide = { width: 1200, height: 800 };

function missingKeys(texts: string[]): string[] {
  return texts.filter((text) => text.startsWith("en.") || text.startsWith("zh-CN."));
}

async function newChatInSandbox(app: App, zh: boolean) {
  const command = zh ? "在 sandbox 中新建对话" : "New chat in sandbox";
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await app.press("id:nav-search");
  await app.type("id:search-command", "sandbox");
  await app.press(`id:search-dialog >> text:${command}`);
  await app.waitFor("id:search-dialog", { state: "gone" });
}

test("a completed fake turn ends with a collapsed turn and the answer, without a file card", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.waitFor("id:copy-answer");
  const texts = app.texts();
  expect(texts).toContain("fix parser");
  expect(texts).not.toContain("1 file changed");
  expect(app.count("id:file-list")).toBe(0);
  expect(app.count("id:working")).toBe(0);
  expect(app.shows("id:context-ring")).toBe(true);
  const ring = app.layout("id:context-ring")!;
  const sendButton = app.layout("id:send")!;
  const bar = app.layout("id:composer-bar")!;
  expect(Math.abs(ring.x + ring.width / 2 - (sendButton.x + sendButton.width / 2))).toBeLessThanOrEqual(1);
  expect(ring.y).toBeGreaterThanOrEqual(bar.y + bar.height);
  expect(app.layout("id:composer-controls")!.y).toBeGreaterThanOrEqual(bar.y + bar.height);
  expect(texts).not.toContain("Approvals");
  expect(texts.some((text) => text.includes("Fixed."))).toBe(true);
  expect(texts).not.toContain("Allow once");
  expect(texts).not.toContain("Explored");
  expect(app.shows("id:approval-dock")).toBe(false);
  expect(app.shows("id:toggle-details")).toBe(true);
  expect(app.shows("id:toggle-workbench")).toBe(true);
  expect(missingKeys(texts)).toEqual([]);
});

test("expanding the turn shows prose between segment summaries, and each summary opens its steps", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: {} });
  await app.waitFor("id:worked");
  await app.press("id:worked");
  await app.waitFor("text:Read 1 file, Searched 1 time");
  expect(app.count("id:trace-segment")).toBe(2);
  const folded = app.texts();
  for (const expected of ["Thought", "Tasks 3/3", "Edited 1 file, Ran 1 command"]) {
    expect(folded).toContain(expected);
  }
  expect(folded.some((text) => text.includes("The test expects keys and values to be trimmed"))).toBe(true);
  expect(folded).not.toContain("cargo test");
  await app.press("text:Read 1 file, Searched 1 time");
  await app.waitFor("text:2 matches in 2 files");
  expect(app.texts()).toContain("Searched");
  await app.press("text:Edited 1 file, Ran 1 command");
  await app.waitFor("text:cargo test");
  const texts = app.texts();
  for (const expected of ["Edited", "parser.rs", "Ran", "+1", "−1"]) {
    expect(texts).toContain(expected);
  }
  expect(texts.filter((text) => /^\d+ steps?$/.test(text)).length).toBe(0);
  expect(texts).not.toContain("+0");
  await app.press("text:cargo test");
  await app.waitUntil(() => app.texts().some((text) => text.includes("trims_key_and_value")), { timeout: 3000 });
  expect(missingKeys(app.texts())).toEqual([]);
});

test("the sidebar lists workspaces with their chats and folds them", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  const texts = app.texts();
  for (const expected of ["New chat", "Search", "Workspaces", "sandbox"]) {
    expect(texts).toContain(expected);
  }
  expect(app.accessibility("id:nav-settings")?.label).toBe("Settings");
  expect(app.count("id:sidebar >> text:fix parser")).toBe(1);
  await app.press("id:sidebar >> text:sandbox");
  await app.waitUntil(() => app.count("id:sidebar >> text:fix parser") === 0);
  await app.press("id:sidebar >> text:sandbox");
  await app.waitUntil(() => app.count("id:sidebar >> text:fix parser") === 1);
  await app.press("id:workspaces-toggle");
  await app.waitFor("id:sidebar >> text:sandbox", { state: "gone" });
  await app.press("id:workspaces-toggle");
  await app.waitFor("id:sidebar >> text:sandbox");
  expect(missingKeys(app.texts())).toEqual([]);
});

test("hovering a row reveals its actions and a right click opens its menu", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.shows("label:New chat in sandbox")).toBe(false);
  await app.hover("id:sidebar >> text:sandbox");
  await app.waitFor("label:New chat in sandbox");
  expect(app.enabled("label:New chat in sandbox")).toBe(true);
  await app.rightClick("id:sidebar >> text:fix parser");
  await app.waitFor("id:thread-menu-archive");
  expect(app.enabled("id:thread-menu-archive")).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("id:thread-menu-archive", { state: "gone" });
});

test("search opens from the sidebar and the shortcut, and jumps to a chat", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:nav-search");
  await app.waitFor("id:search-dialog");
  for (const expected of ["Chats", "Workspaces", "Actions", "Add environment", "Open workspace"]) {
    expect(app.texts()).toContain(expected);
  }
  await app.type("id:search-command", "sandbox");
  await app.waitFor("text:New chat in sandbox");
  await app.clear("id:search-command");
  await app.type("id:search-command", "pars");
  await app.waitFor("text:Open workspace", { state: "gone" });
  expect(app.shows("text:Chats")).toBe(true);
  await app.keyboard.press("enter");
  await app.waitFor("id:search-dialog", { state: "gone" });
  expect(app.shows("id:thread-title")).toBe(true);
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  expect(app.shows("text:Open workspace")).toBe(true);
  await app.type("id:search-command", "zzzz");
  await app.waitFor("text:No results");
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog", { state: "gone" });
});

test("the live conversation is translated", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: { locale: "zh-CN" } });
  await app.waitFor("text:用时", { timeout: 10000 });
  const texts = app.texts();
  for (const expected of ["sandbox", "新对话", "搜索", "工作区"]) {
    expect(texts).toContain(expected);
  }
  expect(app.accessibility("id:nav-settings")?.label).toBe("设置");
  expect(texts).not.toContain("Worked for");
  expect(texts).not.toContain("审批");
  expect(missingKeys(texts)).toEqual([]);
  await app.press("id:worked");
  await app.waitFor("text:读取 1 个文件，搜索 1 次");
  await app.press("text:读取 1 个文件，搜索 1 次");
  await app.press("text:编辑 1 个文件，运行 1 条命令");
  await app.waitFor("text:2 个文件 2 处匹配");
  for (const expected of ["已思考", "任务 3/3", "编辑", "运行", "2 个文件 2 处匹配"]) {
    expect(app.texts()).toContain(expected);
  }
  expect(missingKeys(app.texts())).toEqual([]);
});

test("settings switch the language at run time", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-page-general");
  expect(app.shows("id:sidebar")).toBe(false);
  await app.press("id:setting-locale");
  await app.press("id:setting-locale-zh-CN");
  await app.waitFor("text:界面语言");
  expect(app.storage().locale).toBe("zh-CN");
  await app.press("id:settings-nav-environment");
  await app.waitFor("id:settings-page-environment");
  await app.waitFor("text:智能体运行时保持唤醒");
  await app.press("id:settings-nav-general");
  await app.press("id:setting-locale");
  await app.press("id:setting-locale-en");
  await app.waitFor("text:Interface language");
  await app.press("id:settings-back");
  await app.waitFor("text:Worked for");
  expect(app.shows("id:settings")).toBe(false);
});

const settingsPages = ["general", "providers", "usage", "chat", "workspaces", "source-control", "archived", "shortcuts", "environment", "about"];

for (const locale of ["en", "zh-CN"]) {
  test(`every settings page renders in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: { locale } });
    await app.waitFor("id:sidebar", { timeout: 10000 });
    await app.press("id:nav-settings");
    for (const page of settingsPages) {
      await app.press(`id:settings-nav-${page}`);
      await app.waitFor(page === "usage" ? "id:usage-page" : `id:settings-page-${page}`);
      expect(missingKeys(app.texts())).toEqual([]);
      if (page === "shortcuts") {
        expect(app.texts()).toContain(locale === "en" ? "Terminal" : "终端");
      }
      if (page === "source-control") {
        await app.waitFor("id:settings-source-control-git");
        await app.waitFor("id:settings-source-control-github");
        await app.press("id:settings-source-control-github");
        await app.waitFor("id:github-app-sign-in");
      }
    }
    await app.press("id:settings-back");
    await app.waitFor("id:settings", { state: "gone" });
    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog");
    const sourceControl = locale === "en" ? "Source control" : "源码托管";
    await app.type("id:search-command", sourceControl);
    await app.waitFor(`id:search-dialog >> text:${sourceControl}`);
    await app.keyboard.press("enter");
    await app.waitFor("id:settings-page-source-control");
    await app.waitFor("id:settings-source-control-github");
  });
}

for (const [locale, reason] of [
  ["en", "This daemon was started by hand, so restart it where you started it"],
  ["zh-CN", "这个 Daemon 是手动启动的，请在启动它的地方重启"],
] as const) {
  test(`a daemon that cannot restart itself disables Restart and says why in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: { locale } });
    await app.waitFor("id:sidebar", { timeout: 10000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-environment");
    await app.waitFor("id:env-map");
    await app.press("id:env-local-menu");
    await app.waitFor(`text:${reason}`);
    expect(app.enabled("id:env-restart")).toBe(false);
  });
}

test("without a local environment the environments page lists only remote machines and the empty state offers a way back", async () => {
  const app = await open("./RemoteOnlyHarness.tsx", { reducedMotion: true, ...wide, storage: { locale: "en" } });
  await app.waitFor("id:env-map");
  await app.waitFor("id:env-map-details >> id:env-remote-studio");
  expect(app.shows("id:env-map-node-local")).toBe(false);
  expect(app.shows("id:harness-local-details")).toBe(false);
  await app.press("id:env-show-list");
  await app.waitFor("id:env-list");
  expect(app.shows("id:harness-local-details")).toBe(false);
  await app.waitFor("id:computer-off >> text:Local environment is off");
  expect(app.shows("id:computer-off-settings")).toBe(true);
  expect(app.shows("id:computer-off-add")).toBe(true);
});

test("the environment map shows route states and opens the selected environment details", async () => {
  const app = await open("./EnvironmentHarness.tsx", { reducedMotion: true, ...wide, storage: { locale: "en" } });
  await app.waitFor("id:env-map");
  const routes = [
    ["studio-tailnet-in-use", "In use"],
    ["studio-lan-standby", "Standby"],
    ["studio-internet-refused", "Sign-in refused"],
    ["build-build-lan-trying", "Connecting"],
    ["unlinked-relay-down", "Not connected"],
    ["lab-lab-lan-idle", "Not in use"],
    ["spare-offer-offered", "Not added"],
  ];
  for (const [id, label] of routes) await app.waitFor(`id:env-map-wire-${id} >> text:${label}`);
  await app.waitFor("id:connect-env-status-spare");
  expect(app.texts()).toContain("Not added · Online");
  expect(app.accessibility("id:env-show-map")?.selected).toBe(true);
  await app.press("id:env-map-node-build");
  const details = "id:env-map-details";
  await app.waitFor(`${details} >> id:env-diagnosis-build`);
  await app.waitFor(`${details} >> id:env-route-build-lan`);
  await app.waitFor(`${details} >> text:/retrying in \\d+s · attempt 3/`);
  expect(app.shows(`${details} >> id:env-remote-retry-build`)).toBe(true);
  expect(app.shows(`${details} >> id:env-route-add-build`)).toBe(true);
  expect(app.layout(details)!.y).toBeGreaterThan(app.layout("id:env-map")!.y);
  await app.press("id:env-show-list");
  await app.waitFor("id:env-list");
  await app.waitFor("id:env-map", { state: "gone" });
  await app.press("id:env-show-map");
  await app.waitFor(`${details} >> id:env-diagnosis-build`);
  await app.setViewport(480, 900);
  await app.waitFor("id:env-list");
  expect(app.shows("id:env-show-map")).toBe(false);
  await app.setViewport(wide.width, wide.height);
  await app.waitFor(`${details} >> id:env-diagnosis-build`);
});

test("an unlinked relay-only environment offers removal without a reconnect spinner", async () => {
  const app = await open("./EnvironmentHarness.tsx", { reducedMotion: true, width: 480, height: 900, storage: { locale: "en" } });
  const row = "id:env-remote-unlinked";
  const status = `${row} >> id:env-remote-status-unlinked`;
  const remove = `${row} >> id:env-remote-remove-unlinked-unlinked`;
  await app.waitFor(status);
  expect(app.texts()).toContain("This environment is no longer linked to the account");
  expect(app.shows("id:env-show-map")).toBe(false);
  expect(app.shows(`${row} >> id:env-status-glyph-spin`)).toBe(false);
  expect(app.shows(`${row} >> id:env-status-glyph-destructive`)).toBe(true);
  expect(app.shows(remove)).toBe(true);
  await app.press(remove);
  await app.waitFor("id:confirm-dialog >> text:Remove Old workstation from this device?");
  expect(app.texts().some((text) => text.includes("It’s no longer on your S1 Connect account."))).toBe(true);
  await app.press("id:confirm-cancel");
  await app.waitFor("id:confirm-dialog", { state: "gone" });
  expect(app.shows(row)).toBe(true);
});

test("turning a cleanup rule on saves the number it shows without a toast", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-workspaces");
  await app.press("id:worktree-cache-idle");
  await app.waitFor("id:worktree-cache-idle-days");
  await app.press("id:settings-nav-general");
  await app.waitFor("id:settings-page-general");
  await app.press("id:settings-nav-workspaces");
  await app.waitUntil(() => app.value("id:worktree-cache-idle-days") === "8");
  expect(app.shows("id:toast")).toBe(false);
  await app.press("id:worktree-cache-idle");
  await app.waitFor("id:worktree-cache-idle-days", { state: "gone" });
  await app.press("id:settings-nav-general");
  await app.press("id:settings-nav-workspaces");
  await app.waitFor("id:worktree-cache-idle");
  expect(app.shows("id:worktree-cache-idle-days")).toBe(false);
});

test("client preferences persist, reset, and search jumps to a specific row", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.press("id:nav-settings");
  await app.press("id:setting-notify-done");
  await app.waitUntil(() => JSON.parse(app.storage().prefs ?? "{}").notifyDone === true);
  await app.press("id:settings-nav-chat");
  await app.press("id:send-mod-enter");
  await app.waitUntil(() => JSON.parse(app.storage().prefs ?? "{}").sendKey === "mod-enter");
  await app.press("id:settings-row-settings.sendKey-reset");
  await app.waitUntil(() => JSON.parse(app.storage().prefs ?? "{}").sendKey === "enter");
  expect(app.shows("id:toast")).toBe(false);
  await app.press("id:settings-nav-shortcuts");
  await app.waitFor("id:settings-page-shortcuts");
  await app.type("id:settings-search", "keep awake");
  await app.waitFor("id:settings-results");
  await app.press("id:settings-result-settings.env.keepAwake");
  await app.waitFor("id:settings-page-environment");
  expect(app.shows("id:setting-keep-awake")).toBe(true);
  await app.type("id:settings-search", "侧聊");
  await app.press("id:settings-result-settings.key.newSideChat");
  await app.waitFor("id:settings-row-settings.key.newSideChat");
  await app.type("id:settings-search", "launch arguments");
  await app.press("id:settings-result-settings.agent.launchArgs-fake");
  await app.waitFor("id:provider-detail-fake >> id:settings-row-settings.agent.launchArgs-fake");
  await app.type("id:settings-search", "默认模型");
  await app.press("id:settings-result-settings.model.default-fake");
  await app.waitFor("id:settings-row-settings.model.default-fake");
});

test("the narrow layout moves the sidebar into a drawer", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, width: 420, height: 820, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.shows("id:sidebar")).toBe(false);
  await app.press("id:open-drawer");
  await app.waitFor("id:sidebar");
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-nav");
  await app.press("id:settings-nav-providers");
  await app.waitFor("id:settings-page-providers");
  await app.press("id:settings-narrow-back");
  await app.waitFor("id:settings-nav");
  await app.type("id:settings-search", "terminal");
  await app.waitFor("id:settings-search");
  await app.press("id:settings-result-settings.key.toggleTerminal");
  await app.waitFor("id:settings-row-settings.key.toggleTerminal");
});

test("the compact layout keeps a narrower sidebar and the workbench overlays", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, width: 760, height: 800, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.layout("id:sidebar")?.width).toBe(240);
  await app.press("id:toggle-workbench");
  await app.waitFor("id:workbench-launcher");
  await app.press("id:launch-changes");
  await app.waitFor("id:diff-panel");
  const panel = app.layout("id:workbench");
  await app.keyboard.press("mod+b");
  await app.waitFor("id:sidebar", { state: "gone" });
  expect(app.layout("id:workbench")).toEqual(panel);
  await app.press("id:close-workbench");
  await app.waitFor("id:workbench", { state: "gone" });
});

test("dragging the sidebar edge resizes it, keeps the width, and moves its window controls along", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.layout("id:sidebar")?.width).toBe(260);
  const before = app.layout("id:toggle-sidebar")!.x;
  await app.drag("label:Resize sidebar", { x: 80 });
  await app.waitUntil(() => app.layout("id:sidebar")?.width === 340);
  expect(app.layout("id:toggle-sidebar")!.x - before).toBe(80);
  expect(app.layout("id:main")!.x).toBeGreaterThanOrEqual(340);
  await app.drag("label:Resize sidebar", { x: -400 });
  await app.waitUntil(() => app.layout("id:sidebar")?.width === 240);
  const reopened = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { "sidebar.width": "300" } });
  await reopened.waitFor("text:Worked for", { timeout: 10000 });
  expect(reopened.layout("id:sidebar")?.width).toBe(300);
});

test("the sidebar omits cross-thread approval inbox and the workbench resizes and maximizes", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: { "workbench-width": "520" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.keyboard.press("mod+shift+d");
  await app.waitFor("id:workbench");
  await app.waitUntil(() => app.layout("id:workbench-pane")?.width === 520);
  expect(app.layout("id:main")?.width).toBeGreaterThan(0);
  await app.press("id:maximize-workbench");
  await app.waitFor("id:main", { state: "gone" });
  expect(app.layout("id:workbench")?.width).toBeGreaterThan(800);
  await app.press("id:maximize-workbench");
  await app.waitFor("id:main");
  expect(app.shows("id:workbench-pane")).toBe(true);
  expect(missingKeys(app.texts())).toEqual([]);
});

test("the right panel and its tabs come back after a reload", async () => {
  const first = await open("./App.tsx", { reducedMotion: true, ...wide, storage: {} });
  await first.waitFor("id:worked", { timeout: 10000 });
  await first.press("id:toggle-workbench");
  await first.waitFor("id:workbench-launcher");
  await first.press("id:launch-changes");
  await first.waitFor("id:diff-panel");
  await first.waitUntil(() => (first.storage()["workbench-by-thread"] ?? "").includes('"open":true'));
  const reloaded = await open("./App.tsx", { reducedMotion: true, ...wide, storage: first.storage() });
  await reloaded.waitFor("id:diff-panel", { timeout: 10000 });
  expect(reloaded.shows("id:tab-changes")).toBe(true);
  await reloaded.press("id:close-workbench");
  await reloaded.waitFor("id:workbench", { state: "gone" });
  await reloaded.waitUntil(() => !(reloaded.storage()["workbench-by-thread"] ?? "").includes('"open":true'));
  const closed = await open("./App.tsx", { reducedMotion: true, ...wide, storage: reloaded.storage() });
  await closed.waitFor("text:Worked for", { timeout: 10000 });
  expect(closed.shows("id:workbench")).toBe(false);
});

test("the right panel opens tabs from the launcher, previews files, and remembers its tabs", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.shows("id:workbench")).toBe(false);
  expect(app.shows("id:details-card")).toBe(false);
  await app.keyboard.press("mod+shift+b");
  await app.waitFor("id:details-card");
  expect(app.storage()["details-card"]).toBe("1");
  await app.keyboard.press("mod+shift+b");
  await app.waitFor("id:details-card", { state: "gone" });
  await app.keyboard.press("mod+shift+b");
  await app.waitFor("id:details-card");
  await app.keyboard.press("mod+alt+b");
  await app.waitFor("id:workbench-launcher");
  expect(app.shows("id:details-card")).toBe(true);
  expect(app.enabled("id:launch-pr")).toBe(false);
  await app.keyboard.press("d");
  await app.waitFor("id:diff-panel");
  expect(app.shows("id:tab-changes")).toBe(true);
  await app.keyboard.press("mod+shift+f");
  await app.waitFor("id:files-panel");
  expect(app.shows("id:tab-files")).toBe(true);
  await app.waitFor("id:file-dir-src", { timeout: 10000 });
  await app.press("id:file-dir-src");
  await app.waitFor("id:file-tree-src/parser.rs");
  expect(app.shows("id:files-home")).toBe(true);
  expect(app.enabled("id:files-back")).toBe(false);
  await app.press("id:file-tree-src/parser.rs");
  await app.waitFor("id:tab-file-src/parser.rs");
  expect(app.shows("id:tab-files")).toBe(false);
  await app.waitFor("id:file-viewer");
  await app.waitFor("id:file-text");
  expect(app.shows("id:files-tree")).toBe(true);
  await app.press("id:files-back");
  await app.waitFor("id:files-home");
  expect(app.shows("id:tab-files")).toBe(true);
  expect(app.shows("id:tab-file-src/parser.rs")).toBe(false);
  await app.waitFor("id:files-recent-src/parser.rs");
  await app.press("id:files-forward");
  await app.waitFor("id:tab-file-src/parser.rs");
  await app.press("id:files-tree-toggle");
  await app.waitFor("id:files-tree", { state: "gone" });
  await app.press("id:files-tree-toggle");
  await app.waitFor("id:files-tree");
  await app.keyboard.press("mod+w");
  await app.waitFor("id:tab-file-src/parser.rs", { state: "gone" });
  await app.keyboard.press("mod+shift+t");
  await app.waitFor("id:tab-file-src/parser.rs");
  await app.keyboard.press("mod+alt+b");
  await app.waitFor("id:workbench", { state: "gone" });
  await app.keyboard.press("mod+alt+b");
  await app.waitFor("id:tab-file-src/parser.rs");
  expect(app.shows("id:tab-changes")).toBe(true);
  await app.rightClick("id:tab-changes");
  await app.waitFor("id:tab-menu-close");
  await app.keyboard.press("escape");
  await app.press("id:close-workbench");
  await app.waitFor("id:workbench", { state: "gone" });
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "show right panel");
  await app.waitFor("id:search-dialog >> text:Show right panel");
  await app.keyboard.press("enter");
  await app.waitFor("id:workbench");
  expect(missingKeys(app.texts())).toEqual([]);
});

test("closing the window keeps the app running until it is reopened", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:fix parser");
  expect(app.windowIds()).toEqual(["main"]);
  await app.window("main").pressClose();
  expect(app.windowIds()).toEqual([]);
  expect(app.quit()).toBe(false);
  await app.reopen();
  await app.waitFor("text:fix parser");
  expect(app.windowIds()).toEqual(["main"]);
});

for (const locale of ["en", "zh-CN"]) {
  test(`a starter fills the roomy new chat composer in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: { locale } });
    await app.waitFor("id:worked", { timeout: 10000 });
    await app.press("id:nav-new");
    await app.waitFor("id:new-starters");
    await app.waitFor("id:new-git-initialize");
    expect(app.texts()).toContain(locale === "en" ? "What should we work on?" : "这次要做什么？");
    expect(app.texts()).toContain(locale === "en" ? "Review my uncommitted changes" : "审查未提交的改动");
    expect(missingKeys(app.texts())).toEqual([]);
    expect(app.enabled("id:new-send")).toBe(false);
    const bar = app.layout("id:new-composer-bar");
    if (!bar) throw new Error("New chat composer missing");
    expect(bar.height).toBe(100);
    expect(app.shows("id:new-status-line >> text:sandbox")).toBe(true);
    await app.press("id:new-starter-review");
    await app.waitFor("id:new-starters", { state: "gone" });
    expect(app.enabled("id:new-send")).toBe(true);
    expect(app.layout("id:new-composer-bar")?.y).toBe(bar.y);
    const prompt = locale === "en" ? "Review my uncommitted changes. Point out" : "审查我未提交的改动";
    expect(app.texts().some((text) => text.includes(prompt))).toBe(true);
  });
}

async function openParserFile(app: App) {
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "fix parser");
  await app.press("id:search-dialog >> text:fix parser");
  await app.waitFor("id:thread-title >> text:fix parser");
  await app.keyboard.press("mod+shift+f");
  await app.waitFor("id:file-dir-src");
  await app.press("id:file-dir-src");
  await app.waitFor("id:file-tree-src/parser.rs");
  await app.press("id:file-tree-src/parser.rs");
}

async function selectParserFile(app: App) {
  await app.waitFor("id:file-text");
  await app.type("id:file-text", "");
  await app.keyboard.press("mod+a");
  await app.waitUntil(() => app.accessibility("id:file-more-trigger")?.description === "Lines 1–4 selected");
}

test("selected file lines reach both drafts and reuse the last focused side chat", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await openParserFile(app);
  type FileSelection = { kind: string; filePath: string; diff: string };
  const drafts = () => JSON.parse(app.storage()["composer-drafts"] ?? "{}") as Record<string, { context?: { records: FileSelection[] } }>;
  const count = (id: string) => drafts()[id]?.context?.records.length ?? 0;

  await selectParserFile(app);
  await app.press("id:file-more-trigger");
  await app.press("id:file-add-to-chat");
  await app.waitUntil(() => Object.keys(drafts()).length === 1);
  const parentId = Object.keys(drafts())[0]!;
  expect(drafts()[parentId]?.context?.records[0]).toMatchObject({ kind: "review-comment", filePath: "src/parser.rs" });
  expect(drafts()[parentId]?.context?.records[0]?.diff.includes("parse_line")).toBe(true);

  const openNewSideChat = async (oldIds: string[]) => {
    await selectParserFile(app);
    await app.keyboard.press("mod+shift+s");
    await app.waitFor("id:side-chat-context");
    await app.waitUntil(() => Object.keys(drafts()).some((id) => !oldIds.includes(id)));
    const id = Object.keys(drafts()).find((id) => !oldIds.includes(id))!;
    await app.waitFor(`id:tab-chat-${id}`);
    await app.press("id:tab-file-src/parser.rs");
    return id;
  };

  const first = await openNewSideChat([parentId]);
  const second = await openNewSideChat([parentId, first]);
  await app.press(`id:tab-chat-${first}`);
  await app.press("id:tab-file-src/parser.rs");
  await selectParserFile(app);
  await app.keyboard.press("left");
  await app.waitUntil(() => app.accessibility("id:file-more-trigger")?.description == null);
  await app.keyboard.press("shift+down");
  await app.waitUntil(() => app.accessibility("id:file-more-trigger")?.description === "Line 1 selected");
  await app.press("id:file-more-trigger");
  await app.press("id:file-add-to-side-chat");
  await app.waitFor("id:side-chat");
  await app.waitUntil(() => count(first) === 2);
  expect(Object.keys(drafts()).length).toBe(3);
  expect(count(second)).toBe(1);
  expect(drafts()[first]?.context?.records[1]).toMatchObject({ kind: "review-comment", filePath: "src/parser.rs" });
  expect(drafts()[first]?.context?.records[1]?.diff).not.toContain("split_once");
});

test("the new side chat shortcut carries selected file lines and closing the unsent chat clears them", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { "details-card": "1" } });
  await openParserFile(app);
  await selectParserFile(app);
  await app.keyboard.press("mod+shift+s");
  await app.waitFor("id:side-chat");
  await app.waitUntil(() => (app.storage()["composer-drafts"] ?? "").includes('"kind":"review-comment"'));
  const drafts = JSON.parse(app.storage()["composer-drafts"] ?? "{}") as Record<string, { context?: { records: { kind: string }[] } }>;
  const sideId = Object.keys(drafts).find((id) => drafts[id]?.context?.records.some((record) => record.kind === "review-comment"));
  if (!sideId) throw new Error("Side chat draft missing");
  const detailsRow = `id:details-session-${sideId}`;
  await app.waitFor(detailsRow);
  await app.hover(`id:tab-chat-${sideId}`);
  await app.press(`id:tab-chat-${sideId}-close`);
  await app.waitFor("id:side-chat", { state: "gone" });
  await app.waitFor(detailsRow, { state: "gone" });
  await app.waitUntil(() => !(app.storage()["composer-drafts"] ?? "").includes('"kind":"review-comment"'));
});

for (const locale of ["en", "zh-CN"]) {
  test(`a real fake turn accepts or denies an approval in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: { locale } });
    await app.waitFor("id:copy-answer", { timeout: 10000 });
    if (locale === "en") await app.setViewport(360, 720);
    const answer = app.layout("id:answer-row");
    if (locale === "en") await app.press("id:open-drawer");
    await app.press("id:nav-new");
    await app.type("id:new-input", "Check the parser again");
    await app.press("id:new-send");
    await app.waitFor("id:approval-dock", { timeout: 12000 });
    const panel = app.layout("id:approval-dock");
    const composer = app.layout("id:composer-bar");
    if (!panel || !answer || !composer) throw new Error("Review panel missing");
    expect(panel.x).toBe(answer.x);
    expect(panel.width).toBe(answer.width);
    expect(composer.x).toBe(answer.x - 13);
    expect(composer.width).toBe(answer.width + 26);
    const deny = locale === "zh-CN";
    expect(app.texts()).toContain(deny ? "拒绝" : "Allow once");
    await app.press(deny ? "id:approval-deny" : "id:approval-once");
    await app.waitFor("id:approval-dock", { state: "gone" });
    await app.waitFor("id:worked", { timeout: 10000 });
    expect(app.texts().some(line => line.includes(deny ? "denied" : "Fixed."))).toBe(true);
  });
}

test("a parent folds its subagents from the leading chevron without opening and keeps urgent children visible", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.type("id:picker-search", "delegate");
  await app.press("id:model-delegate");
  await app.type("id:new-input", "Delegate the review");
  await app.press("id:new-send");
  await app.waitFor("id:sidebar >> text:Sandbox approvals", { timeout: 15000 });
  await app.waitFor("id:sidebar >> label:Needs attention", { timeout: 15000 });
  await app.press("id:sidebar >> text:fix parser");
  await app.waitFor("id:thread-title >> text:fix parser");
  expect(app.shows("label:Collapse subagents")).toBe(false);
  await app.hover("id:sidebar >> text:Delegate the review");
  await app.press("label:Collapse subagents");
  await app.waitFor("id:sidebar >> text:Sandbox approvals", { state: "gone" });
  expect(app.shows("id:thread-title >> text:fix parser")).toBe(true);
  await app.waitUntil(() => JSON.parse(app.storage()["sidebar.folded"] ?? "[]").length === 1);
  await app.hover("id:sidebar >> text:fix parser");
  await app.waitFor("id:sidebar >> label:Needs attention");
  await app.rightClick("id:sidebar >> text:Delegate the review");
  await app.press("id:thread-menu-fold");
  await app.waitFor("id:sidebar >> text:Sandbox approvals");
  await app.waitUntil(() => JSON.parse(app.storage()["sidebar.folded"] ?? "[]").length === 0);
  await app.press("id:sidebar >> text:Sandbox approvals");
  await app.waitFor("id:side-chat");
  await app.waitFor("id:side-composer");
  expect(missingKeys(app.texts())).toEqual([]);
});

test("the details card summarizes the agent crew and expands it into a tree in both locales", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { "details-card": "1" } });
  await app.waitFor("id:details-card", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.type("id:picker-search", "delegate");
  await app.press("id:model-delegate");
  await app.type("id:new-input", "Coordinate the crew");
  await app.press("id:new-send");
  await app.waitFor("id:crew-headline", { timeout: 15000 });
  await app.waitUntil(() => app.texts().some((line) => line.includes("need you")), { timeout: 15000 });
  expect(app.shows("id:crew-bar")).toBe(true);
  expect(app.shows("id:crew-tree")).toBe(false);
  await app.press("id:details-crew-toggle");
  await app.waitFor("id:crew-tree");
  expect(app.storage()["details-crew-open"]).toBe("1");
  expect(app.shows("id:crew-lead")).toBe(true);
  expect(app.texts()).toContain("Needs you");
  await app.hover("id:crew-tree >> text:Sandbox approvals");
  await app.waitFor("text:Click to open its chat");
  await app.press("id:crew-tree >> text:Sandbox approvals");
  await app.waitFor("id:side-chat");
  expect(missingKeys(app.texts())).toEqual([]);

  const zh = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { locale: "zh-CN", "details-card": "1", "details-crew-open": "1" } });
  await zh.waitFor("id:crew-tree", { timeout: 10000 });
  await zh.waitUntil(() => zh.texts().some((line) => line.includes("个待你处理")), { timeout: 15000 });
  expect(zh.texts()).toContain("待你处理");
  expect(zh.texts()).toContain("主 Agent");
  expect(missingKeys(zh.texts())).toEqual([]);
});

for (const locale of ["en", "zh-CN"]) {
  test(`a chat with no workspace lands under Chats in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: { locale } });
    const zh = locale === "zh-CN";
    const none = zh ? "无工作区" : "No workspace";
    const prompt = zh ? "随便聊聊旅行计划" : "Chat about weekend plans";
    await newChatInSandbox(app, zh);
    await app.waitFor("id:new-starters");
    await app.waitFor("id:new-git-initialize");
    await app.press("id:new-project-menu");
    await app.press("id:new-no-workspace-local");
    await app.waitFor(`id:new-status-line >> text:${none}`);
    expect(app.shows("id:new-starters")).toBe(false);
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor(`id:chats-section >> text:${prompt}`, { timeout: 10000 });
    expect(app.shows(`id:chats-section >> text:${zh ? "对话" : "Chats"}`)).toBe(true);
    await app.waitFor("id:toggle-details", { timeout: 10000 });
    await app.press("id:toggle-details");
    await app.waitFor(`id:details-checkout >> text:${none}`);
    expect(app.shows("id:details-branch")).toBe(false);
    expect(app.shows("id:details-checkout-place")).toBe(false);
    expect(app.count(`id:sidebar >> text:${none}`)).toBe(0);
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

test("a new chat starts in the project of the chat being viewed", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: { locale: "en" } });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-project-menu");
  await app.press("id:new-no-workspace-local");
  await app.waitFor("id:new-status-line >> text:No workspace");
  await app.type("id:new-input", "Scratch question");
  await app.press("id:new-send");
  await app.waitFor("id:thread-title >> text:Scratch question", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.waitFor("id:new-project-menu >> text:No workspace");
  await app.press("id:sidebar >> text:fix parser");
  await app.waitFor("id:thread-title >> text:fix parser");
  await app.press("id:nav-new");
  await app.waitFor("id:new-project-menu >> text:sandbox");
});

for (const locale of ["en", "zh-CN"]) {
  test(`rewinding to a message returns its prompt to the composer in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const prompt = zh ? "回退测试的问题" : "Question to rewind";
    const entry = `label:${zh ? "从这里编辑" : "Edit from here"}`;
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: { locale } });
    const ready = () => app.shows(entry) && app.enabled(entry);
    await newChatInSandbox(app, zh);
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor("id:approval-dock", { timeout: 15000 });
    await app.press("id:approval-once");
    await app.waitFor("id:approval-dock", { state: "gone" });
    await app.waitUntil(ready, { timeout: 15000 });
    await app.press(entry);
    await app.waitFor("id:confirm-dialog");
    expect(app.shows("id:confirm-secondary")).toBe(false);
    expect(app.texts()).toContain(zh ? "回退并保留改动" : "Revert and keep changes");
    expect(missingKeys(app.texts())).toEqual([]);
    await app.press("id:confirm-accept");
    await app.waitFor(`id:composer >> text:${prompt}`, { timeout: 10000 });
    await app.waitUntil(() => !app.shows(entry), { timeout: 10000 });
  });
}

for (const locale of ["en", "zh-CN"]) {
  test(`clear arms a fresh session that the next message starts in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: { locale } });
    await newChatInSandbox(app, zh);
    await app.type("id:new-input", zh ? "清空前的问题" : "Question before clearing");
    await app.press("id:new-send");
    await app.waitFor("id:approval-dock", { timeout: 15000 });
    await app.press("id:approval-once");
    await app.waitFor("id:worked", { timeout: 15000 });
    await app.type("id:composer-input", "/clear");
    await app.press("id:send");
    await app.waitFor("id:fresh-session");
    expect(app.texts()).toContain(zh ? "下一条消息将开启新会话" : "Your next message starts a fresh session");
    await app.press("id:fresh-session-keep");
    await app.waitFor("id:fresh-session", { state: "gone" });
    await app.type("id:composer-input", "/clear");
    await app.press("id:send");
    await app.waitFor("id:fresh-session");
    await app.type("id:composer-input", zh ? "从头再查一遍解析器" : "Check the parser from scratch");
    await app.press("id:send");
    await app.waitFor("id:fresh-session", { state: "gone" });
    await app.waitFor(`text:${zh ? "新上下文" : "New context"}`, { timeout: 10000 });
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

for (const locale of ["en", "zh-CN"]) {
  test(`archiving a parent with running subagents explains the refusal in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const prompt = zh ? "归档前委派的任务" : "Delegate before archiving";
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { locale } });
    await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.type("id:picker-search", "delegate");
    await app.waitFor("id:model-delegate", { timeout: 10000 });
    await app.press("id:model-delegate");
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor("id:conversation >> text:Sandbox approvals", { timeout: 15000 });
    await app.waitFor(`id:sidebar >> text:${prompt}`);
    await app.rightClick(`id:sidebar >> text:${prompt}`);
    await app.press("id:thread-menu-archive");
    if (app.shows("id:confirm-dialog")) await app.press("id:confirm-accept");
    await app.waitFor(`text:${zh ? "这个对话还有运行中的子任务。请等它们结束或先停止，再归档。" : "This chat has running subagents. Wait for them or stop them before archiving."}`, { timeout: 10000 });
    expect(app.count(`id:sidebar >> text:${prompt}`)).toBe(1);
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

for (const locale of ["en", "zh-CN"]) {
  test(`a subagent question shows a banner that opens the child in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const prompt = zh ? "委派并等待提问" : "Delegate and wait for a question";
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { locale } });
    await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.type("id:picker-search", "delegate");
    await app.press("id:model-delegate");
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor(`id:child-waiting >> text:${zh ? "子任务「Sandbox questions」需要回答" : "Subagent “Sandbox questions” needs input"}`, { timeout: 15000 });
    expect(app.texts()).toContain(zh ? "打开提问" : "Open question");
    await app.press("id:child-waiting");
    await app.waitFor("id:side-question-dock", { timeout: 10000 });
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

test("a grandchild approval docks in the root thread and is approved there", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.type("id:picker-search", "delegate-nested");
  await app.press("id:model-delegate-nested");
  await app.type("id:new-input", "Relay the review");
  await app.press("id:new-send");
  await app.waitFor("id:approval-dock >> text:Nested approvals", { timeout: 15000 });
  await app.waitUntil(() => app.enabled("id:approval-once"), { timeout: 10000 });
  expect(app.texts()).toContain("Allow once");
  await app.press("id:approval-once");
  await app.waitUntil(() => !app.shows("id:approval-dock") || app.enabled("id:approval-once"), { timeout: 10000 });
  expect(missingKeys(app.texts())).toEqual([]);
});

test("a file tree mention starts an unsent side draft and becomes a transcript chip", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "fix parser");
  await app.press("id:search-dialog >> text:fix parser");
  await app.waitFor("id:thread-title >> text:fix parser");
  await app.keyboard.press("mod+shift+f");
  await app.waitFor("id:file-dir-src");
  await app.press("id:file-dir-src");
  await app.waitFor("id:file-tree-src/parser.rs");
  await app.rightClick("id:file-tree-src/parser.rs");
  await app.waitFor("id:file-tree-add-to-chat");
  expect(app.enabled("id:file-tree-add-to-chat")).toBe(true);
  await app.press("id:file-tree-add-to-side-chat");
  await app.waitFor("id:side-composer-input >> text:parser.rs");
  expect(app.shows("id:composer-input >> text:parser.rs")).toBe(false);
  expect(app.shows("id:side-chat >> id:selection-context-chip")).toBe(false);
  await app.waitUntil(() => (app.storage()["composer-drafts"] ?? "").includes("src/parser.rs"));

  await app.press("id:side-send");
  await app.waitFor("id:side-chat >> id:selection-context-chip");
  await app.press("id:side-chat >> id:selection-context-chip");
  await app.waitFor("id:selection-context-preview >> text:src/parser.rs");
});

test("removing a file context chip drops its persisted payload", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.keyboard.press("mod+shift+f");
  await app.waitFor("id:file-dir-src");
  await app.press("id:file-dir-src");
  await app.waitFor("id:file-tree-src/parser.rs");
  await app.rightClick("id:file-tree-src/parser.rs");
  await app.press("id:file-tree-add-to-chat");
  await app.waitFor("id:composer-input >> text:parser.rs");
  await app.waitUntil(() => (app.storage()["composer-drafts"] ?? "").includes("src/parser.rs"));
  await app.keyboard.press("mod+a");
  await app.keyboard.press("backspace");
  await app.waitFor("id:composer-input >> text:parser.rs", { state: "gone" });
  await app.waitUntil(() => !(app.storage()["composer-drafts"] ?? "").includes("src/parser.rs"));
});

test("the first-message title, search result and jump label show context labels", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { locale: "en" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.type("id:picker-search", "profile");
  await app.press("id:model-profile");
  const prompt = "Review [parser.rs +6](s1-context://v1/review-comment/ctx_parser)";
  const label = "Review parser.rs +6";
  await app.type("id:new-input", prompt);
  await app.press("id:new-send");
  await app.waitFor(`id:thread-title >> text:${label}`);
  await app.waitFor(`id:sidebar >> text:${label}`);
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", label);
  await app.waitFor(`id:search-dialog >> text:${label}`);
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog", { state: "gone" });
  await app.waitUntil(() => app.texts().some((text) => text.includes('"profile":"fake"')));
  await app.type("id:composer-input", "Check the surrounding code");
  await app.waitFor("id:send");
  await app.press("id:send");
  await app.waitFor(`label:Jump to “${label}”`);
});

for (const locale of ["en", "zh-CN"]) {
  test(`the context section opens the details card, which compacts the chat and toggles auto-compact in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { locale, "details-card": "0" } });
    const prompt = zh ? "压缩前先修解析器" : "Fix the parser before compacting";
    await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.type("id:picker-search", "context");
    await app.waitFor("id:model-context", { timeout: 10000 });
    await app.press("id:model-context");
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor(`id:thread-title >> text:${prompt}`, { timeout: 10000 });
    await app.waitFor("text:Context: 42000 / 200000 tokens", { timeout: 15000 });
    await app.waitFor("id:context-ring", { timeout: 10000 });
    await app.press("id:context-ring");
    expect(app.shows("id:details-card")).toBe(false);
    await app.hover("id:context-ring");
    await app.waitFor("id:usage-card-context");
    await app.hover("id:usage-card-context");
    await app.press("id:usage-card-context");
    await app.waitFor("id:details-card");
    expect(app.shows("id:usage-card")).toBe(false);
    await app.waitFor("id:context-compact-now", { timeout: 10000 });
    expect(app.storage()["details-context-open"]).toBe("1");
    expect(app.texts()).toContain(zh ? "压缩对话" : "Compact conversation");
    await app.waitUntil(() => app.enabled("id:context-compact-now"), { timeout: 10000 });
    const before = app.accessibility("id:context-ring")?.label;
    await app.press("id:context-compact-now");
    await app.waitFor("text:/compact");
    await app.waitUntil(() => {
      const after = app.accessibility("id:context-ring")?.label;
      return after != null && after !== before;
    }, { timeout: 15000 });
    expect(app.accessibility("id:context-auto-compact")?.checked).toBe("true");
    await app.press("id:context-auto-compact");
    await app.waitUntil(() => app.accessibility("id:context-auto-compact")?.checked === "false", { timeout: 10000 });
    await app.press("id:context-auto-compact");
    await app.waitUntil(() => app.accessibility("id:context-auto-compact")?.checked === "true", { timeout: 10000 });
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

test("the details card scrolls inside the window when its sections outgrow it", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, width: 1200, height: 420, storage: { "details-card": "1", "details-context-open": "1" } });
  await app.waitFor("id:details-card", { timeout: 10000 });
  await app.waitFor("id:context-compact", { timeout: 10000 });
  await app.waitUntil(() => app.layout("id:context-breakdown") !== null);
  const card = app.layout("id:details-card");
  expect(card).not.toBeNull();
  expect(card!.y + card!.height).toBeLessThanOrEqual(420 - 12 + 1);
  expect(app.layout("id:details-scroll")!.height).toBeLessThanOrEqual(420 - 44 - 12);
  expect(app.layout("id:context-compact")!.clipped).toBe(false);
  expect(app.layout("id:context-breakdown")!.clipped).toBe(true);
});

for (const locale of ["en", "zh-CN"]) {
  test(`the usage card survives a turn update and opens settings without Fake usage in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: zh ? "web" : "macos", storage: { locale, "details-card": "0" } });
    const prompt = zh ? "看看用量" : "Check usage";
    await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.type("id:picker-search", "context");
    await app.waitFor("id:model-context", { timeout: 10000 });
    await app.press("id:model-context");
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor("text:Context: 42000 / 200000 tokens", { timeout: 15000 });
    await app.waitFor("id:context-ring", { timeout: 10000 });
    await app.hover("id:context-ring");
    await app.waitFor("id:usage-card-context");
    await app.type("id:composer-input", zh ? "再看看用量" : "Check usage again");
    await app.hover("id:thread-title");
    await app.press("id:send");
    await app.hover("id:context-ring");
    await app.waitFor("id:usage-card-context");
    await app.waitFor("text:Context: 65600 / 200000 tokens", { timeout: 15000 });
    await app.waitFor(`text:${zh ? "已用 33%" : "33% used"}`, { timeout: 5000 });
    await app.waitFor("id:usage-card-limit-weekly");
    for (const text of zh ? ["已用 33%", "本周", "已用 34%"] : ["33% used", "This week", "34% used"]) {
      expect(app.texts()).toContain(text);
    }
    expect(missingKeys(app.texts())).toEqual([]);
    expect(app.shows("id:usage-card-speed")).toBe(false);
    await app.hover("id:usage-card-limits");
    await app.press("id:usage-card-limits");
    await app.waitFor("id:usage-page");
    await app.waitFor("id:usage-total-cost", { timeout: 10000 });
    expect(app.shows("id:usage-agent-fake")).toBe(false);
    expect(app.shows("id:usage-limits")).toBe(false);
    expect(app.shows("id:usage-empty")).toBe(true);
    await app.press("id:usage-period-1");
    await app.waitFor("id:usage-total-cost");
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

test("Usage follows Providers and saves and removes a price override", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.press("id:nav-settings");
  expect(app.layout("id:settings-nav-providers")!.y).toBeLessThan(app.layout("id:settings-nav-usage")!.y);
  expect(app.layout("id:settings-nav-usage")!.y).toBeLessThan(app.layout("id:settings-nav-chat")!.y);
  await app.type("id:settings-search", "price overrides");
  await app.press("id:settings-result-usage.group.prices");
  await app.waitUntil(() => app.enabled("id:usage-price-add"));
  await app.press("id:usage-price-add");
  await app.type("id:usage-price-model", "example-test-model");
  await app.type("id:usage-price-input", "1.25");
  await app.type("id:usage-price-output", "5");
  await app.type("id:usage-price-cache_read", "0");
  await app.press("id:usage-price-save");
  await app.waitFor("id:usage-price-edit");
  await app.waitFor("id:usage-price-editor", { state: "gone" });
  await app.press("id:usage-price-edit");
  await app.press("id:usage-price-remove");
  await app.waitFor("id:usage-price-edit", { state: "gone" });
  await app.press("id:settings-back");
  await app.keyboard.press("mod+k");
  await app.type("id:search-command", "Open usage");
  await app.keyboard.press("enter");
  await app.waitFor("id:usage-page");
});

test("keyboard activation closes the usage card", async () => {
  const app = await open("./visual/UsageKeyboardFixture.tsx", { reducedMotion: true, width: 540, height: 420, platform: "web" });
  await app.keyboard.press("tab");
  await app.keyboard.press("enter");
  await app.waitFor("id:usage-card-context");
  await app.waitFor("id:keyboard-usage-focused");
  await app.keyboard.press("enter");
  await app.waitFor("id:keyboard-usage-activated");
  expect(app.shows("id:usage-card")).toBe(false);
});

test("the overview toggles a provider and a first instance skips the account step", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: { locale: "en" } });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-providers");
  await app.waitFor("id:provider-toggle-fake");
  const enabled = app.accessibility("id:provider-toggle-fake")?.checked;
  await app.press("id:provider-toggle-fake");
  await app.waitUntil(() => app.accessibility("id:provider-toggle-fake")?.checked !== enabled);
  await app.press("id:provider-toggle-fake");
  await app.waitUntil(() => app.accessibility("id:provider-toggle-fake")?.checked === enabled);
  await app.press("id:provider-add");
  await app.press("id:provider-driver-pi");
  await app.waitFor("id:provider-setup-check");
  expect(app.shows("id:provider-account-form")).toBe(false);
  await app.press("id:provider-wizard-finish");
  await app.waitFor("id:provider-detail-pi");
  await app.press("id:provider-menu");
  await app.press("id:provider-remove");
  await app.press("id:confirm-accept");
  await app.waitFor("id:provider-row-pi", { state: "gone" });
});

test("provider pages retain the add draft and manage a custom ACP instance", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: { locale: "en" } });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-providers");
  await app.waitFor("id:provider-row-fake");
  expect(app.shows("id:provider-detail-fake")).toBe(false);
  await app.press("id:setting-health-interval");
  await app.press("id:setting-health-interval-0");
  await app.waitFor("id:setting-health-interval >> text:Off");
  await app.press("id:setting-health-interval");
  await app.press("id:setting-health-interval-5");
  await app.waitFor("id:setting-health-interval >> text:5 min");
  await app.press("id:provider-row-fake");
  await app.waitFor("id:provider-detail-fake");
  expect(app.accessibility("id:provider-fake-auto-compact")?.checked).toBe("true");
  await app.press("id:provider-fake-auto-compact");
  await app.waitUntil(() => app.accessibility("id:provider-fake-auto-compact")?.checked === "false");
  await app.press("id:provider-fake-auto-compact");
  await app.waitUntil(() => app.accessibility("id:provider-fake-auto-compact")?.checked === "true");
  await app.press("id:provider-back");
  await app.press("id:provider-add");
  await app.press("id:provider-driver-codex");
  await app.waitFor("id:provider-setup-check");
  await app.press("id:provider-wizard-finish");
  await app.waitFor("id:provider-detail-codex");
  await app.press("id:provider-back");
  await app.press("id:provider-add");
  await app.press("id:provider-driver-codex");
  await app.clear("id:provider-wizard-name");
  await app.type("id:provider-wizard-name", "Codex Work");
  await app.waitFor("text:codex_work");
  expect(app.shows("id:provider-wizard-shadowHomePath")).toBe(false);
  await app.press("id:provider-advanced");
  await app.waitFor("id:provider-wizard-shadowHomePath");
  await app.press("id:provider-edit-id");
  await app.clear("id:provider-wizard-id");
  await app.type("id:provider-wizard-id", "!");
  expect(app.enabled("id:provider-wizard-create")).toBe(false);
  await app.press("id:provider-wizard-back");
  await app.press("id:provider-registry-custom");
  expect(app.enabled("id:provider-wizard-create")).toBe(false);
  await app.press("id:provider-wizard-back");
  await app.press("id:provider-driver-codex");
  await app.waitFor("text:!");
  expect(app.enabled("id:provider-wizard-create")).toBe(false);
  await app.press("id:provider-wizard-back");
  await app.press("id:provider-registry-custom");
  await app.clear("id:provider-wizard-name");
  await app.type("id:provider-wizard-name", "ACP Fixture");
  await app.waitFor("text:acp_fixture");
  await app.type("id:provider-wizard-binaryPath", "/usr/bin/false");
  await app.press("id:provider-wizard-back");
  await app.press("id:provider-registry-custom");
  expect(app.value("id:provider-wizard-binaryPath")).toBe("/usr/bin/false");
  await app.press("id:provider-wizard-create");
  await app.waitFor("id:provider-setup-check");
  await app.press("id:provider-wizard-finish");
  await app.waitFor("id:provider-detail-acp_fixture");
  await app.press("id:provider-enabled-acp_fixture");
  await app.waitFor("id:provider-detail-acp_fixture >> text:Disabled");
  await app.press("id:provider-models");
  await app.type("id:models-acp_fixture-search", "fixture-model");
  await app.press("id:provider-enabled-acp_fixture");
  await app.press("id:models-acp_fixture-add");
  await app.waitFor("id:model-acp_fixture-fixture-model");
  await app.press("id:model-acp_fixture-fixture-model-more");
  await app.press("id:provider-models");
  await app.waitFor("text:0 main · 1 in More · 0 off");
  await app.press("id:provider-models");
  await app.press("id:model-acp_fixture-fixture-model-off");
  await app.press("id:provider-models");
  await app.waitFor("text:0 main · 0 in More · 1 off");
  await app.press("id:provider-menu");
  await app.press("id:provider-remove");
  await app.press("id:confirm-accept");
  await app.waitFor("id:provider-row-fake");
  expect(app.shows("id:provider-row-acp_fixture")).toBe(false);
});

test("the registry confirms installation and opens an installed ACP provider", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: { locale: "en" } });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-providers");
  await app.press("id:provider-add");
  await app.waitFor("id:provider-registry-agent-cline");
  await app.press("id:provider-registry-show-all");
  await app.waitFor("id:provider-registry-agent-vtcode");
  await app.type("id:provider-registry-search", "cline");
  await app.waitFor("id:provider-registry-agent-vtcode", { state: "gone" });
  await app.press("id:provider-registry-agent-cline");
  await app.waitFor("id:provider-registry-confirmation");
  await app.press("id:provider-registry-cancel-install");
  await app.waitFor("id:provider-registry-agent-cline >> text:Install…");
  await app.press("id:provider-registry-agent-cline");
  await app.press("id:provider-registry-install");
  await app.waitFor("id:provider-wizard-name");
  expect(app.value("id:provider-wizard-name")).toBe("Cline");
  await app.press("id:provider-wizard-back");
  expect(app.value("id:provider-registry-search")).toBe("cline");
  await app.waitFor("id:provider-registry-agent-cline >> text:Add");
  await app.press("id:provider-registry-agent-cline");
  await app.waitFor("id:provider-wizard-create");
  await app.press("id:provider-wizard-create");
  await app.waitFor("id:provider-wizard-finish");
  await app.press("id:provider-wizard-finish");
  await app.waitFor("id:provider-detail-acp_cline");
  await app.press("id:provider-back");
  await app.press("id:provider-add");
  await app.waitFor("id:provider-registry-agent-cline >> text:Added");
  await app.press("id:provider-back");
  await app.press("id:provider-row-acp_cline");
  await app.press("id:provider-menu");
  await app.press("id:provider-remove");
  await app.press("id:confirm-accept");
  await app.waitFor("id:provider-row-acp_cline", { state: "gone" });
});

test("a queued approval waits for a fresh decision", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: {}, clock: {} });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.type("id:picker-search", "inbox");
  await app.press("id:model-inbox");
  await app.type("id:new-input", "Review the pending requests");
  await app.press("id:new-send");
  await app.waitFor("id:conversation >> text:echo fake-inbox", { timeout: 15000 });
  await app.waitFor("label:Inbox child approval >> label:Needs attention", { timeout: 15000 });
  const child = "id:approval-dock >> text:Inbox child approval";
  const childFirst = app.shows(child);
  await app.press("id:approval-once");
  await app.waitFor(child, { state: childFirst ? "gone" : "shown" });
  expect(app.shows("id:approval-dock")).toBe(true);
  expect(app.enabled("id:approval-once")).toBe(false);
  expect(app.enabled("id:approval-deny")).toBe(false);
  expect(app.enabled("id:approval-session")).toBe(false);
  await expect(app.press("id:approval-once")).rejects.toThrow(/disabled/);
  await app.clock!.runFor(200);
  expect(app.enabled("id:approval-once")).toBe(false);
  await app.clock!.runFor(300);
  await app.waitUntil(() => app.enabled("id:approval-deny"));
  await app.press("id:approval-deny");
  await app.waitFor("id:approval-dock", { state: "gone" });
});

test("question drafts belong to the displayed request", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, storage: {} });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  for (const prompt of ["Review first parser", "Review second parser"]) {
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.type("id:picker-search", "question");
    await app.press("id:model-question");
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor("id:question-dock", { timeout: 15000 });
  }
  const notes = "id:question-custom >> nth=1";
  await app.press("text:Unicode");
  await app.type(notes, "Second parser only");
  await app.waitUntil(() => app.enabled("id:question-submit"));
  await app.press("id:sidebar >> text:Review first parser");
  await app.waitFor("id:thread-title >> text:Review first parser");
  await app.waitFor("id:question-dock");
  expect(app.value(notes)).toBe("");
  expect(app.enabled("id:question-submit")).toBe(false);
});
