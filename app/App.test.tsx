import { expect, open, test } from "nsh/test";

const wide = { width: 1200, height: 800 };

function missingKeys(texts: string[]): string[] {
  return texts.filter((text) => text.startsWith("en.") || text.startsWith("zh-CN."));
}

test("a completed fake turn ends with a collapsed turn, the answer and its files", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.waitFor("id:file-list");
  const texts = app.texts();
  expect(texts).toContain("fix parser");
  expect(texts).toContain("fix parser");
  expect(texts).toContain("1 file changed");
  expect(texts).toContain("src/parser.rs");
  expect(app.shows("id:env-menu >> text:sandbox")).toBe(true);
  expect(texts).not.toContain("Approvals");
  expect(texts.some((text) => text.includes("Fixed."))).toBe(true);
  expect(texts).not.toContain("Allow once");
  expect(texts).not.toContain("Explored");
  expect(app.shows("id:approval-dock")).toBe(false);
  expect(app.shows("id:nav-approvals")).toBe(false);
  expect(app.shows("id:chip-changes")).toBe(true);
  expect(missingKeys(texts)).toEqual([]);
});

test("expanding the turn shows individual tool rows on either side of prose", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("id:worked");
  await app.press("id:worked");
  expect(app.count("id:trace-segment")).toBe(0);
  const texts = app.texts();
  for (const expected of ["Thought", "Plan", "3 items, 3 done", "Edited", "parser.rs", "Ran", "cargo test", "+1", "−1"]) {
    expect(texts).toContain(expected);
  }
  expect(texts.some((text) => text.includes("The test expects keys and values to be trimmed"))).toBe(true);
  expect(texts.filter((text) => /^\d+ steps?$/.test(text)).length).toBe(0);
  expect(texts).not.toContain("+0");
  await app.waitFor("text:Read");
  expect(app.texts()).toContain("Searched");
  expect(app.texts()).toContain("2 matches in 2 files");
  await app.press("text:cargo test");
  await app.waitUntil(() => app.texts().some((text) => text.includes("trims_key_and_value")), { timeout: 3000 });
  expect(missingKeys(app.texts())).toEqual([]);
});

test("the sidebar lists workspaces with their chats and folds them", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  const texts = app.texts();
  for (const expected of ["New Chat", "Search", "Workspaces", "sandbox", "Settings"]) {
    expect(texts).toContain(expected);
  }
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
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: {} });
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
  const app = await open("./App.tsx", { ...wide, storage: {} });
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

test("the live conversation is translated", async () => {
  const app = await open("./App.tsx", { ...wide, storage: { locale: "zh-CN" } });
  await app.waitFor("text:用时", { timeout: 10000 });
  const texts = app.texts();
  for (const expected of ["sandbox", "设置", "1 个文件已更改", "新对话", "搜索", "工作区"]) {
    expect(texts).toContain(expected);
  }
  expect(texts).not.toContain("Worked for");
  expect(texts).not.toContain("审批");
  expect(missingKeys(texts)).toEqual([]);
  await app.press("id:worked");
  expect(app.count("id:trace-segment")).toBe(0);
  for (const expected of ["已思考", "计划", "已完成 3 / 3 项", "编辑", "运行", "2 个文件 2 处匹配"]) {
    expect(app.texts()).toContain(expected);
  }
  expect(missingKeys(app.texts())).toEqual([]);
});

test("settings switch the language at run time", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-page-general");
  expect(app.shows("id:sidebar")).toBe(false);
  await app.press("id:setting-locale");
  await app.press("id:setting-locale-zh-CN");
  await app.waitFor("text:界面语言");
  expect(app.storage().locale).toBe("zh-CN");
  await app.press("id:settings-nav-environment");
  await app.waitFor("id:env-path-home");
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
    const app = await open("./App.tsx", { ...wide, storage: { locale } });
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
  const app = await open("./App.tsx", { ...wide, storage: {} });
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
  const app = await open("./App.tsx", { width: 420, height: 820, storage: {} });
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
  const app = await open("./App.tsx", { width: 760, height: 800, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.layout("id:sidebar")?.width).toBe(220);
  await app.press("id:chip-changes");
  await app.waitFor("id:workbench");
  await app.waitFor("id:workbench-diff");
  expect(app.texts()).toContain("@@ -1,4 +1,4 @@");
  const panel = app.layout("id:workbench");
  await app.keyboard.press("mod+b");
  await app.waitFor("id:sidebar", { state: "gone" });
  expect(app.layout("id:workbench")).toEqual(panel);
  await app.press("id:close-workbench");
  await app.waitFor("id:workbench", { state: "gone" });
});

test("the workbench keeps its remembered width and can maximize", async () => {
  const app = await open("./App.tsx", { ...wide, storage: { "workbench-width": "520" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:chip-changes");
  await app.waitFor("id:workbench");
  await app.waitUntil(() => app.layout("id:workbench-pane")?.width === 520);
  expect(app.layout("id:main")?.width).toBeGreaterThan(0);
  await app.press("id:maximize-workbench");
  await app.waitFor("id:main", { state: "gone" });
  expect(app.layout("id:workbench")?.width).toBeGreaterThan(800);
  await app.press("id:maximize-workbench");
  await app.waitFor("id:main");
  expect(app.shows("id:workbench-pane")).toBe(true);
  await app.waitUntil(() => app.layout("id:workbench-pane")?.width === 520);
  expect(missingKeys(app.texts())).toEqual([]);
});

test("the workbench tab strip switches surfaces and remembers the thread's choice", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:chip-changes");
  await app.waitFor("id:tab-changes");
  await app.press("id:tab-subagents");
  await app.waitFor("text:No subagents in this chat");
  await app.press("id:close-workbench");
  await app.press("id:toggle-workbench");
  await app.waitFor("text:No subagents in this chat");
});

test("the layout presets cycle from the shortcut and the command palette", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.shows("id:workbench")).toBe(false);
  await app.keyboard.press("mod+shift+b");
  await app.waitFor("id:workbench");
  expect(app.shows("id:main")).toBe(true);
  await app.keyboard.press("mod+shift+b");
  await app.waitFor("id:main", { state: "gone" });
  await app.keyboard.press("mod+shift+b");
  await app.waitFor("id:workbench", { state: "gone" });
  await app.waitFor("id:main");
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "workbench only");
  await app.waitFor("id:search-dialog >> text:Workbench only");
  await app.keyboard.press("enter");
  await app.waitFor("id:search-dialog", { state: "gone" });
  await app.waitFor("id:main", { state: "gone" });
  expect(missingKeys(app.texts())).toEqual([]);
});

test("a tool step opens its typed view", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("id:worked", { timeout: 10000 });
  await app.press("id:worked");
  await app.press("text:cargo test");
  await app.waitFor("id:tool-terminal", { timeout: 5000 });
  expect(app.shows("id:tool-terminal")).toBe(true);
  expect(missingKeys(app.texts())).toEqual([]);
});

test("the context ring opens a context panel with the same readout", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("id:context-ring", { timeout: 10000 });
  await app.press("id:context-ring");
  await app.waitFor("id:context-panel");
  expect(app.shows("id:context-readout")).toBe(true);
  expect(app.texts()).toContain("Context window");
  expect(missingKeys(app.texts())).toEqual([]);
});

test("the inbox lists waiting approvals and clears once handled", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.type("id:new-input", "Check the parser again");
  await app.press("id:new-send");
  await app.waitFor("id:approval-dock", { timeout: 12000 });
  await app.press("id:nav-inbox");
  await app.waitFor("id:inbox-panel");
  expect(app.shows("id:inbox-empty")).toBe(false);
  expect(app.shows("id:inbox-group-local")).toBe(true);
  expect(app.texts()).toContain("This Mac");
  expect(app.texts()).not.toContain("local");
  expect(app.texts()).toContain("Deny");
  expect(app.texts()).toContain("Open");
  expect(app.shows("id:inbox-once-0")).toBe(true);
  await app.press("id:inbox-once-0");
  await app.waitFor("id:inbox-empty");
  await app.keyboard.press("escape");
  await app.waitFor("id:inbox-panel", { state: "gone" });
  expect(missingKeys(app.texts())).toEqual([]);
});

test("the files tab lists real workspace files and opens one read-only", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("id:chip-changes", { timeout: 10000 });
  await app.press("id:chip-changes");
  await app.waitFor("id:tab-files");
  await app.press("id:tab-files");
  await app.waitFor("id:files-panel");
  await app.waitUntil(() => app.shows("id:file-tree-src/parser.rs"), { timeout: 8000 });
  await app.press("id:file-tree-src/parser.rs");
  await app.waitFor("id:file-text", { timeout: 8000 });
  expect(app.texts().some((line) => line.includes("parse_line"))).toBe(true);
  expect(missingKeys(app.texts())).toEqual([]);
});

test("closing the window keeps the app running until it is reopened", async () => {
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: {} });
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
  test(`a real fake turn accepts or denies an approval in ${locale}`, async () => {
    const app = await open("./App.tsx", { ...wide, storage: { locale } });
    await app.waitFor("id:file-list");
    if (locale === "en") await app.setViewport(360, 720);
    const files = app.layout("id:file-list");
    if (locale === "en") await app.press("id:open-drawer");
    await app.press("id:nav-new");
    await app.type("id:new-input", "Check the parser again");
    await app.press("id:new-send");
    await app.waitFor("id:approval-dock", { timeout: 12000 });
    const panel = app.layout("id:approval-dock");
    const composer = app.layout("id:composer-bar");
    if (!panel || !files || !composer) throw new Error("Review panel missing");
    expect(panel.x).toBe(files.x);
    expect(panel.width).toBe(files.width);
    expect(composer.x).toBe(files.x - 13);
    expect(composer.width).toBe(files.width + 26);
    const deny = locale === "zh-CN";
    expect(app.texts()).toContain(deny ? "拒绝" : "Allow once");
    await app.press(deny ? "id:approval-deny" : "id:approval-once");
    await app.waitFor("id:approval-dock", { state: "gone" });
    await app.waitFor("id:worked", { timeout: 10000 });
    expect(app.texts().some(line => line.includes(deny ? "denied" : "Fixed."))).toBe(true);
  });
}

test("inbox open closes the dialog and navigates to the pending thread", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.type("id:new-input", "Inspect parser approval");
  await app.press("id:new-send");
  await app.waitFor("id:approval-dock", { timeout: 12000 });
  await app.press("id:sidebar >> text:Check the parser again >> nth=0");
  await app.waitFor("id:approval-dock", { state: "gone" });
  await app.press("id:nav-inbox");
  await app.waitFor("id:inbox-panel");
  expect(app.shows("id:inbox-open-0")).toBe(true);
  await app.press("id:inbox-open-0");
  await app.waitFor("id:inbox-panel", { state: "gone" });
  await app.waitFor("id:approval-dock");
  expect(app.texts()).toContain("Inspect parser approval");
  await app.press("id:approval-once");
  await app.waitFor("id:approval-dock", { state: "gone" });
  expect(missingKeys(app.texts())).toEqual([]);
});

test("tools-rich renders terminal ANSI, diff, search, fetch, image and structured views", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("id:agent-menu", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.type("id:picker-search", "tools-rich");
  await app.press("id:model-tools-rich");
  await app.type("id:new-input", "Inspect tools");
  await app.press("id:new-send");
  await app.waitUntil(() => app.texts().some((text) => text.includes("Tool inspection complete. One command failed.")), { timeout: 15000 });
  await app.waitFor("id:worked");
  await app.press("id:worked");

  await app.press("text:parser.rs");
  await app.waitFor("id:tool-search");
  expect(app.texts().some((text) => text.includes("parse_line"))).toBe(true);

  await app.press("text:parse_line");
  await app.waitUntil(() => app.texts().some((text) => text.includes("src/parser.rs:1")));

  await app.press("text:sample.rs >> nth=0");
  await app.waitFor("id:tool-diff");
  expect(app.texts()).toContain("src/sample.rs");

  await app.press("text:cargo test --color always");
  await app.waitFor("id:tool-terminal");
  expect(app.texts()).toContain("PASS");
  expect(app.texts().some((text) => text.includes("\x1b") || text.includes("[32m"))).toBe(false);
  expect(app.shows("id:tool-terminal >> text:Open in workbench")).toBe(true);

  await app.press("id:tool-terminal >> text:Open in workbench");
  await app.waitFor("id:workbench-body >> id:tool-terminal");
  expect(app.shows("id:workbench-body >> text:Open in workbench")).toBe(false);
  expect(app.layout("id:workbench-body >> id:tool-terminal")?.height ?? 0).toBeGreaterThan(220);
  await app.press("id:maximize-workbench");
  await app.waitFor("id:tab-tools");
  expect(app.texts()).toContain("Tool output");
  await app.press("id:maximize-workbench");
  await app.waitFor("id:main");

  await app.press("text:https://example.org/parser");
  await app.waitFor("id:tool-fetch");
  expect(app.shows("id:tool-fetch >> text:HTTP 200 · text/html")).toBe(false);

  await app.press("text:Fetched >> nth=1");
  await app.waitFor("id:tool-fetch >> text:HTTP 200 · text/html");
  expect(app.shows("id:tool-fetch >> text:Parser reference")).toBe(true);

  await app.press("text:images/preview");
  await app.waitFor("id:tool-image");
  expect(app.shows("id:tool-image >> text:image/png")).toBe(true);

  await app.press("text:docs/lookup >> nth=1");
  await app.waitFor("id:tool-structured");
  expect(app.texts().some((text) => text.includes("Two matches"))).toBe(true);

  await app.press("text:Review parser cases");
  expect(app.texts().some((text) => text.includes("Reviewed all three cases."))).toBe(true);

  await app.press("text:2 items, 1 done");
  await app.waitFor("id:tool-plan");
  expect(app.shows("id:tool-plan >> text:Inspect results")).toBe(true);

  expect(missingKeys(app.texts())).toEqual([]);
});

test("M12 workbench, inbox and typed tools render in zh-CN", async () => {
  const app = await open("./App.tsx", { ...wide, storage: { locale: "zh-CN" } });
  await app.waitFor("text:用时", { timeout: 10000 });
  await app.press("id:chip-changes");
  await app.waitFor("id:workbench");
  for (const expected of ["变更", "文件", "上下文", "子任务"]) {
    expect(app.texts()).toContain(expected);
  }
  await app.press("id:tab-context");
  await app.waitFor("id:context-panel");
  expect(app.texts()).toContain("上下文窗口");
  await app.press("id:tab-subagents");
  await app.waitFor("id:subagents-panel");
  expect(app.texts()).toContain("Review parser cases");
  await app.press("id:close-workbench");

  await app.press("id:nav-new");
  await app.type("id:new-input", "检查解析器");
  await app.press("id:new-send");
  await app.waitFor("id:approval-dock", { timeout: 12000 });
  await app.press("id:nav-inbox");
  await app.waitFor("id:inbox-panel");
  for (const expected of ["需要你", "本机", "拒绝", "允许一次", "跳转"]) {
    expect(app.texts()).toContain(expected);
  }
  await app.press("id:inbox-once-0");
  await app.waitFor("id:inbox-empty");
  await app.keyboard.press("escape");
  await app.waitFor("id:inbox-panel", { state: "gone" });

  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.type("id:picker-search", "tools-rich");
  await app.press("id:model-tools-rich");
  await app.type("id:new-input", "检查工具");
  await app.press("id:new-send");
  await app.waitUntil(() => app.texts().some((text) => text.includes("Tool inspection complete. One command failed.")), { timeout: 15000 });
  await app.waitFor("id:worked");
  await app.press("id:worked");
  await app.press("text:cargo test --color always");
  await app.waitFor("id:tool-terminal");
  expect(app.texts()).toContain("退出码 1");
  expect(app.shows("id:tool-terminal >> text:在工作台打开")).toBe(true);
  await app.press("id:tool-terminal >> text:在工作台打开");
  await app.waitFor("id:workbench-body >> id:tool-terminal");
  expect(app.shows("id:workbench-body >> text:在工作台打开")).toBe(false);
  await app.press("id:maximize-workbench");
  await app.waitFor("id:tab-tools");
  expect(app.texts()).toContain("工具详情");
  expect(missingKeys(app.texts())).toEqual([]);
});

test("the subagents tab lists a running child and pins it read-only", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.press("id:model-delegate");
  await app.type("id:new-input", "Delegate the parser work");
  await app.press("id:new-send");
  await app.waitFor("id:toggle-workbench", { timeout: 10000 });
  await app.press("id:toggle-workbench");
  await app.waitFor("id:tab-subagents");
  await app.press("id:tab-subagents");
  await app.waitFor("id:subagents-panel");
  await app.waitFor("id:subagents-panel >> text:Sandbox approvals", { timeout: 12000 });
  await app.press("id:subagents-panel >> label:Pin to workbench >> nth=0");
  await app.waitFor("id:pinned-child");
  expect(app.shows("id:pinned-child >> text:Read-only")).toBe(true);
  expect(app.shows("id:pinned-child >> text:Sandbox approvals")).toBe(true);
  await app.press("id:maximize-workbench");
  await app.waitFor("id:tab-child");
  await app.press("id:pinned-child-unpin");
  await app.waitFor("id:subagents-panel");
  expect(app.shows("id:tab-child")).toBe(false);
  expect(missingKeys(app.texts())).toEqual([]);
});
