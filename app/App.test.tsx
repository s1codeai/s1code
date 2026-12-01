import { expect, open, test } from "nsh/test";

const wide = { width: 1200, height: 800 };

function missingKeys(texts: string[]): string[] {
  return texts.filter((text) => text.startsWith("en.") || text.startsWith("zh-CN."));
}

test("english replay ends with a collapsed turn, the answer and its files", async () => {
  const app = await open("./App.tsx", { ...wide, storage: { scene: "live" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.waitFor("id:file-list");
  const texts = app.texts();
  expect(texts).toContain("fix parser");
  expect(texts).toContain("Fix the failing parser test");
  expect(texts).toContain("1 file changed");
  expect(texts).toContain("src/parser.rs");
  expect(texts).toContain("sandbox · This Mac");
  expect(texts).toContain("sandbox");
  expect(texts).not.toContain("Approvals");
  expect(texts.some((text) => text.includes("Fixed."))).toBe(true);
  expect(texts).not.toContain("Allow once");
  expect(texts).not.toContain("Explored");
  expect(app.shows("id:approval-dock")).toBe(false);
  expect(app.shows("id:nav-approvals")).toBe(false);
  expect(app.shows("id:chip-changes")).toBe(true);
  expect(missingKeys(texts)).toEqual([]);
});

test("expanding the turn shows separate disclosures on either side of prose", async () => {
  const app = await open("./App.tsx", { ...wide, storage: { scene: "final" } });
  await app.waitFor("id:worked");
  await app.press("id:worked");
  await app.waitFor("text:1 failed");
  await app.press("id:explored-itm_01M8NRCKGS8R16BSWT7K74Y04K");
  await app.press("id:explored-itm_01M8NRCM19SQ9PB9HEHEFVCYHF");
  const texts = app.texts();
  for (const expected of ["Thought", "Plan", "3 items, 2 done", "Edited", "parser.rs", "Ran", "cargo test", "+1", "−1"]) {
    expect(texts).toContain(expected);
  }
  expect(texts.some((text) => text.includes("The test expects keys and values to be trimmed"))).toBe(true);
  await app.waitFor("text:Read");
  expect(app.texts()).toContain("Searched");
  expect(app.texts()).toContain("2 matches in 2 files");
  await app.press("id:step-itm_01M8NRCM56PSATGAFTK4M4CP98");
  await app.waitUntil(() => app.texts().some((text) => text.includes("parser::trims_keys")), { timeout: 3000 });
  expect(missingKeys(app.texts())).toEqual([]);
});

test("the live replay docks the approval above the composer, then clears it", async () => {
  const app = await open("./App.tsx", { ...wide, storage: { scene: "live" } });
  await app.waitFor("id:approval-dock", { timeout: 6000 });
  const texts = app.texts();
  expect(texts).toContain("Fake Agent wants to run a command");
  expect(texts).toContain("Deny");
  expect(texts).toContain("Allow cargo test for session");
  expect(texts).toContain("Allow once");
  expect(texts).toContain("/work/sandbox $");
  expect(texts).toContain("Waiting for your approval to run");
  expect(texts).toContain("cargo test");
  await app.waitFor("id:approval-dock", { state: "gone", timeout: 6000 });
  await app.waitFor("text:Worked for", { timeout: 6000 });
});

test("the manual scene waits at the approval and continues after allow once", async () => {
  const app = await open("./App.tsx", { ...wide, clock: {}, storage: { scene: "manual" } });
  await app.waitFor("id:approval-once", { timeout: 6000 });
  await app.wait(10000);
  expect(app.shows("id:approval-dock")).toBe(true);
  expect(app.shows("text:Worked for")).toBe(false);
  await app.press("id:approval-deny");
  await app.waitFor("text:The recorded session only has an approval, so Deny cannot be replayed");
  expect(app.shows("id:approval-dock")).toBe(true);
  await app.press("id:approval-once");
  await app.waitFor("id:approval-dock", { state: "gone", timeout: 4000 });
  await app.waitFor("text:Worked for", { timeout: 6000 });
});

test("the sidebar lists workspaces with their chats and folds them", async () => {
  const app = await open("./App.tsx", { ...wide, storage: { scene: "final" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  const texts = app.texts();
  for (const expected of ["New Chat", "Search", "Workspaces", "sandbox", "Settings"]) {
    expect(texts).toContain(expected);
  }
  expect(app.count("text:fix parser")).toBe(2);
  await app.press("text:sandbox");
  await app.waitUntil(() => app.count("text:fix parser") === 1);
  await app.press("text:sandbox");
  await app.waitUntil(() => app.count("text:fix parser") === 2);
  await app.press("id:workspaces-toggle");
  await app.waitFor("text:sandbox", { state: "gone" });
  await app.press("id:workspaces-toggle");
  await app.waitFor("text:sandbox");
  expect(missingKeys(app.texts())).toEqual([]);
});

test("hovering a row reveals its actions and a right click opens its menu", async () => {
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: { scene: "final" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.shows("label:New chat in sandbox")).toBe(false);
  await app.hover("text:sandbox");
  await app.waitFor("label:New chat in sandbox");
  expect(app.enabled("label:New chat in sandbox")).toBe(false);
  await app.rightClick("id:sidebar >> text:fix parser");
  await app.waitFor("id:thread-menu-archive");
  expect(app.enabled("id:thread-menu-archive")).toBe(false);
  await app.keyboard.press("escape");
  await app.waitFor("id:thread-menu-archive", { state: "gone" });
});

test("search opens from the sidebar and the shortcut, and jumps to a chat", async () => {
  const app = await open("./App.tsx", { ...wide, storage: { scene: "final" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:nav-search");
  await app.waitFor("id:search-dialog");
  for (const expected of ["Chats", "Workspaces", "Actions", "New chat in sandbox", "Open Workspace"]) {
    expect(app.texts()).toContain(expected);
  }
  await app.type("id:search-command", "pars");
  await app.waitFor("text:Open Workspace", { state: "gone" });
  expect(app.shows("text:Chats")).toBe(true);
  await app.keyboard.press("enter");
  await app.waitFor("id:search-dialog", { state: "gone" });
  expect(app.shows("id:thread-title")).toBe(true);
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  expect(app.shows("text:Open Workspace")).toBe(true);
  await app.type("id:search-command", "zzzz");
  await app.waitFor("text:No results");
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog", { state: "gone" });
});

test("chinese replay is fully translated", async () => {
  const app = await open("./App.tsx", { ...wide, storage: { locale: "zh-CN", scene: "final" } });
  await app.waitFor("text:工作了", { timeout: 10000 });
  const texts = app.texts();
  for (const expected of ["sandbox · 本机", "设置", "1 个文件已更改", "新对话", "搜索", "工作区"]) {
    expect(texts).toContain(expected);
  }
  expect(texts).not.toContain("Worked for");
  expect(texts).not.toContain("审批");
  expect(missingKeys(texts)).toEqual([]);
  await app.press("id:worked");
  await app.press("id:explored-itm_01M8NRCKGS8R16BSWT7K74Y04K");
  await app.press("id:explored-itm_01M8NRCM19SQ9PB9HEHEFVCYHF");
  for (const expected of ["思考", "计划", "3 项，已完成 2 项", "编辑", "运行"]) {
    expect(app.texts()).toContain(expected);
  }
  expect(missingKeys(app.texts())).toEqual([]);
});

test("chinese approval dock", async () => {
  const app = await open("./App.tsx", { ...wide, storage: { locale: "zh-CN", scene: "manual" } });
  await app.waitFor("id:approval-once", { timeout: 6000 });
  const texts = app.texts();
  for (const expected of ["Fake Agent 请求运行命令", "拒绝", "本会话允许 cargo test", "允许一次", "等待你的审批后运行", "cargo test"]) {
    expect(texts).toContain(expected);
  }
  expect(missingKeys(texts)).toEqual([]);
});

test("settings switch the language at run time", async () => {
  const app = await open("./App.tsx", { ...wide, storage: { scene: "final" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-page-general");
  expect(app.shows("id:sidebar")).toBe(false);
  await app.press("id:setting-locale");
  await app.press("id:setting-locale-zh-CN");
  await app.waitFor("text:界面语言");
  expect(app.storage().locale).toBe("zh-CN");
  await app.press("id:settings-nav-environment");
  await app.waitFor("text:正在回放录制的会话");
  await app.press("id:settings-nav-general");
  await app.press("id:setting-locale");
  await app.press("id:setting-locale-en");
  await app.waitFor("text:Interface language");
  await app.press("id:settings-back");
  await app.waitFor("text:Worked for");
  expect(app.shows("id:settings")).toBe(false);
});

const settingsPages = ["general", "agents", "models", "chat", "workspaces", "archived", "shortcuts", "environment", "about"];

for (const locale of ["en", "zh-CN"]) {
  test(`every settings page renders in ${locale}`, async () => {
    const app = await open("./App.tsx", { ...wide, storage: { scene: "final", locale } });
    await app.waitFor("id:sidebar", { timeout: 10000 });
    await app.press("id:nav-settings");
    for (const page of settingsPages) {
      await app.press(`id:settings-nav-${page}`);
      await app.waitFor(`id:settings-page-${page}`);
      expect(missingKeys(app.texts())).toEqual([]);
    }
  });
}

test("client preferences persist and the settings search jumps to a page", async () => {
  const app = await open("./App.tsx", { ...wide, storage: { scene: "final" } });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.press("id:nav-settings");
  await app.press("id:setting-notify-done");
  await app.waitUntil(() => JSON.parse(app.storage().prefs ?? "{}").notifyDone === true);
  await app.press("id:settings-nav-chat");
  await app.press("id:send-mod-enter");
  await app.waitUntil(() => JSON.parse(app.storage().prefs ?? "{}").sendKey === "mod-enter");
  await app.press("id:settings-nav-shortcuts");
  await app.waitFor("id:settings-page-shortcuts");
  await app.type("id:settings-search", "keep awake");
  await app.waitFor("id:settings-results");
  await app.press("id:settings-result-settings.env.keepAwake");
  await app.waitFor("id:settings-page-environment");
  expect(app.shows("id:setting-keep-awake")).toBe(true);
});

test("the narrow layout moves the sidebar into a drawer", async () => {
  const app = await open("./App.tsx", { width: 420, height: 820, storage: { scene: "final" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.shows("id:sidebar")).toBe(false);
  await app.press("id:open-drawer");
  await app.waitFor("id:sidebar");
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-nav");
  await app.press("id:settings-nav-models");
  await app.waitFor("id:settings-page-models");
  await app.press("id:settings-narrow-back");
  await app.waitFor("id:settings-nav");
});

test("the compact layout keeps a narrower sidebar and the workbench overlays", async () => {
  const app = await open("./App.tsx", { width: 760, height: 800, storage: { scene: "final" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.layout("id:sidebar")?.width).toBe(220);
  await app.press("id:chip-changes");
  await app.waitFor("id:workbench");
  await app.waitFor("id:workbench-diff");
  expect(app.texts()).toContain("@@ -1,4 +1,4 @@");
  await app.press("id:close-workbench");
  await app.waitFor("id:workbench", { state: "gone" });
});

test("sending is refused politely while replaying", async () => {
  const app = await open("./App.tsx", { ...wide, storage: { scene: "final" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.enabled("id:send")).toBe(false);
  await app.type("id:composer-input", "Run the tests again");
  expect(app.enabled("id:send")).toBe(true);
  await app.press("id:send");
  await app.waitFor("text:This build replays a recorded session, so it cannot send or change anything");
  expect(app.value("id:composer-input")).toBe("Run the tests again");
});

test("closing the window keeps the app running until it is reopened", async () => {
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: { scene: "final" } });
  await app.waitFor("text:fix parser");
  expect(app.windowIds()).toEqual(["main"]);
  await app.window("main").pressClose();
  expect(app.windowIds()).toEqual([]);
  expect(app.quit()).toBe(false);
  await app.reopen();
  await app.waitFor("text:fix parser");
  expect(app.windowIds()).toEqual(["main"]);
});
