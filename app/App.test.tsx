import { expect, open, test, type App } from "nsh/test";
import { missingKeys, wide } from "./LiveTestKit";

async function newChatInSandbox(app: App, zh: boolean) {
  const command = zh ? "在 sandbox 中新建对话" : "New chat in sandbox";
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await app.press("id:nav-search");
  await app.type("id:search-command", "sandbox");
  await app.press(`id:search-dialog >> text:${command}`);
  await app.waitFor("id:search-dialog", { state: "gone" });
  await app.waitFor("id:new-git-menu", { timeout: 10000 });
}

test("a completed fake turn ends with a collapsed turn and the answer, without a file card", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.waitFor("id:copy-answer");
  const texts = app.texts();
  expect(texts).toContain("fix parser");
  expect(app.count("id:file-list")).toBe(0);
  expect(app.count("id:working")).toBe(0);
  const model = app.layout("id:agent-menu")!;
  const controls = app.layout("id:composer-controls")!;
  const bar = app.layout("id:composer-bar")!;
  expect(controls.x + controls.width - (model.x + model.width)).toBeLessThanOrEqual(10);
  expect(controls.y).toBeGreaterThanOrEqual(bar.y + bar.height);
  expect(app.shows("id:permission-menu")).toBe(false);
  expect(texts).not.toContain("Approvals");
  expect(texts.some((text) => text.includes("Fixed."))).toBe(true);
  expect(texts).not.toContain("Allow once");
  expect(texts).not.toContain("Explored");
  expect(app.shows("id:approval-dock")).toBe(false);
  expect(app.shows("id:details-card")).toBe(true);
  expect(app.shows("id:toggle-details")).toBe(false);
  expect(app.shows("id:toggle-workbench")).toBe(true);
  expect(missingKeys(texts)).toEqual([]);
});

test("expanding the turn shows prose between segment summaries, and each summary opens its steps", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:worked");
  await app.press("id:worked");
  await app.waitFor("text:Read 1 file, Searched 1 time");
  expect(app.count("id:trace-segment")).toBe(2);
  const folded = app.texts();
  for (const expected of ["Thought", "Tasks 3/3", "Changed 1 file, Ran 1 command"]) {
    expect(folded).toContain(expected);
  }
  expect(folded.some((text) => text.includes("The test expects keys and values to be trimmed"))).toBe(true);
  expect(folded).not.toContain("cargo test");
  await app.press("text:Read 1 file, Searched 1 time");
  await app.waitFor("text:parse_line");
  expect(app.texts()).toContain("Searched");
  expect(app.texts()).toContain("Read 1 file, Searched 1 time");
  await app.press("text:Changed 1 file, Ran 1 command");
  await app.waitFor("text:cargo test");
  const texts = app.texts();
  for (const expected of ["Changed 1 file, Ran 1 command", "Edited", "parser.rs", "Ran", "+1", "−1"]) {
    expect(texts).toContain(expected);
  }
  expect(texts.filter((text) => /^\d+ steps?$/.test(text)).length).toBe(0);
  expect(texts).not.toContain("+0");
  await app.press("text:cargo test");
  await app.waitUntil(() => app.texts().some((text) => text.includes("trims_key_and_value")), { timeout: 3000 });
  expect(missingKeys(app.texts())).toEqual([]);
});

test("the sidebar lists workspaces with their chats and folds them", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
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

const sandboxNote = "id:sidebar >> label:sandbox >> id:row-note";

function countAfter(app: App, label: string) {
  const texts = app.texts();
  const at = texts.findIndex((text, index) => text === label && /^\d+$/.test(texts[index + 1] ?? ""));
  return at < 0 ? null : Number(texts[at + 1]);
}

async function foldedSandboxCount(app: App) {
  await app.press("id:sidebar >> text:sandbox");
  await app.waitFor(sandboxNote);
  const count = countAfter(app, "sandbox");
  await app.press("id:sidebar >> text:sandbox");
  await app.waitFor(sandboxNote, { state: "gone" });
  return count;
}

test("a folded workspace and a folded section show their count until they open again", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.shows(sandboxNote)).toBe(false);
  expect(app.shows("id:workspaces-toggle-count")).toBe(false);
  await app.press("id:sidebar >> text:sandbox");
  await app.waitFor(sandboxNote);
  expect(countAfter(app, "sandbox")).toBeGreaterThanOrEqual(1);
  const name = app.layout("id:sidebar >> text:sandbox")!;
  const count = app.layout(sandboxNote)!;
  expect(count.y + count.height / 2).toBe(name.y + name.height / 2);
  expect(count.x).toBeGreaterThan(name.x + name.width);
  expect(count.x - name.x - name.width).toBeLessThanOrEqual(12);
  await app.press("id:sidebar >> text:sandbox");
  await app.waitFor(sandboxNote, { state: "gone" });
  await app.press("id:workspaces-toggle");
  await app.waitFor("id:workspaces-toggle-count");
  expect(countAfter(app, "Workspaces")).toBeGreaterThanOrEqual(1);
  expect(app.shows("id:sidebar >> text:sandbox")).toBe(false);
  await app.press("id:workspaces-toggle");
  await app.waitFor("id:workspaces-toggle-count", { state: "gone" });
  await app.waitFor("id:sidebar >> text:sandbox");
});

for (const locale of ["en", "zh-CN"]) {
  test(`a done chat moves to the section at the bottom and goes back in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const prompt = zh ? "标为完成再放回的对话" : "Finish this chat and put it back";
    const markDone = `label:${zh ? "标为完成" : "Mark as done"}`;
    const putBack = `label:${zh ? "放回原处" : "Put back"}`;
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale } });
    await newChatInSandbox(app, zh);
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor("id:approval-dock", { timeout: 15000 });
    const row = `id:sidebar >> label:${prompt}`;
    const done = `id:done-section >> label:${prompt}`;
    await app.waitFor(row);
    const mark = async () => {
      await app.hover(`${row} >> text:${prompt}`);
      await app.waitFor(`${row} >> ${markDone}`);
      await app.press(`${row} >> ${markDone}`);
    };
    await mark();
    const reason = zh ? "这个对话在等你回应。请先回应，再标为完成。" : "This chat is waiting for your answer. Answer it before marking it done.";
    await app.waitUntil(() => app.accessibility(`id:sidebar >> label:${reason}`)?.role === "image", { timeout: 10000 });
    await app.hover("id:approval-dock");
    await app.hover(`${row} >> text:${prompt}`);
    await app.waitFor("id:thread-hint-refused");
    expect(app.texts()).toContain(reason);
    expect(app.shows(row)).toBe(true);
    await app.press("id:approval-once");
    await app.waitFor("id:worked", { timeout: 15000 });
    expect(app.shows(done)).toBe(false);
    const before = await foldedSandboxCount(app);
    await mark();
    await app.waitFor(row, { state: "gone" });
    await app.waitFor("id:done-toggle-count");
    expect(countAfter(app, zh ? "已完成" : "Done")).toBeGreaterThanOrEqual(1);
    expect(await foldedSandboxCount(app)).toBe(before! - 1);
    const scroll = app.layout("id:sidebar-scroll")!;
    const header = app.layout("id:done-toggle")!;
    expect(header.y).toBeGreaterThan(app.layout("id:workspaces-toggle")!.y);
    expect(header.y + header.height).toBeLessThanOrEqual(scroll.y + scroll.height);
    expect(header.y + header.height).toBeGreaterThan(scroll.y + scroll.height - 16);
    await app.press("id:done-toggle");
    await app.waitFor(done);
    expect(app.shows("id:done-toggle-count")).toBe(false);
    expect(app.storage()["sidebar.doneOpen"]).toBe("1");
    await app.hover(`${done} >> text:${prompt}`);
    await app.waitFor(`${done} >> ${putBack}`);
    expect(missingKeys(app.texts())).toEqual([]);
    await app.press(`${done} >> ${putBack}`);
    await app.waitFor(done, { state: "gone" });
    await app.waitFor(row);
    expect(await foldedSandboxCount(app)).toBe(before);
    await mark();
    await app.waitFor(done);
    await app.press(`${done} >> text:${prompt}`);
    await app.waitFor("id:composer-input");
    await app.type("id:composer-input", zh ? "再看一眼" : "One more look");
    await app.press("id:send");
    await app.waitFor(done, { state: "gone" });
    await app.waitFor(row);
    await app.waitFor("id:approval-dock", { timeout: 15000 });
    await app.press("id:approval-once");
    await app.waitFor("id:approval-dock", { state: "gone" });
    await app.rightClick(`${row} >> text:${prompt}`);
    await app.press("id:thread-menu-delete");
    await app.waitFor("id:confirm-dialog");
    await app.press("id:confirm-accept");
    await app.waitFor(row, { state: "gone" });
  });
}

test("Review switches lists and returns to the chat from either segment", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.waitFor("id:thread-title", { timeout: 10000 });
  await app.press("id:nav-review");
  await app.waitFor("id:forge-page-all");
  await app.keyboard.press("mod+f");
  await app.waitFor("id:forge-search");
  await app.press("id:review-issues");
  await app.waitFor("id:forge-page-issues");
  expect(app.shows("id:forge-back")).toBe(false);
  await app.keyboard.press("escape");
  await app.waitFor("id:thread-title");
  await app.press("id:nav-settings");
  await app.press("id:setting-navigation-review");
  await app.press("id:settings-back");
  await app.waitFor("id:thread-title");
  expect(app.shows("id:nav-review")).toBe(false);
});

test("hovering a row reveals its actions and a right click opens its menu", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.shows("label:New in sandbox")).toBe(false);
  await app.hover("id:sidebar >> text:sandbox");
  await app.waitFor("label:New in sandbox");
  expect(app.enabled("label:New in sandbox")).toBe(true);
  await app.rightClick("id:sidebar >> text:fix parser");
  await app.waitFor("id:thread-menu-archive");
  expect(app.enabled("id:thread-menu-archive")).toBe(true);
  expect(app.shows("id:thread-menu-pin")).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("id:thread-menu-archive", { state: "gone" });
});

const centre = (layout: { x: number; width: number } | null) => layout!.x + layout!.width / 2;

test("hovering a chat overlays mark as done on its time and the sidebar icons share two columns", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  const row = "id:sidebar >> label:fix parser";
  const title = app.layout(`${row} >> text:fix parser`)!;
  const time = app.layout(`${row} >> id:row-label`)!;
  await app.hover(`${row} >> text:fix parser`);
  await app.waitFor(`${row} >> label:Mark as done`);
  expect(app.shows(`${row} >> label:Pin`)).toBe(false);
  expect(app.layout(`${row} >> text:fix parser`)!.width).toBe(title.width);
  expect(app.layout(`${row} >> id:row-label`)!.x).toBe(time.x);
  const archive = app.layout(`${row} >> label:Mark as done`)!;
  expect(archive.x).toBeLessThanOrEqual(time.x);
  expect(archive.x + archive.width).toBeGreaterThanOrEqual(time.x + time.width);
  const outer = centre(app.layout("id:nav-add-project"));
  const inner = centre(app.layout("id:sidebar-options"));
  expect(centre(archive)).toBe(outer);
  await app.hover("id:sidebar >> text:sandbox");
  await app.waitFor("label:New in sandbox");
  expect(centre(app.layout("label:New in sandbox"))).toBe(outer);
  expect(centre(app.layout("id:sidebar >> label:sandbox >> label:More"))).toBe(inner);
  await app.rightClick(`${row} >> text:fix parser`);
  await app.press("id:thread-menu-pin");
  await app.waitFor("id:pinned-toggle");
  await app.hover(`${row} >> text:fix parser`);
  await app.waitFor(`${row} >> label:Mark as done`);
  await app.press(`${row} >> label:Unpin`);
  await app.waitFor("id:pinned-toggle", { state: "gone" });
});

test("search opens from the sidebar and the shortcut, and jumps to a chat", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:nav-search");
  await app.waitFor("id:search-dialog");
  for (const expected of ["Actions", "Add machine", "Open workspace"]) {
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
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "zh-CN" } });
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
  await app.press("text:改动 1 个文件，运行 1 条命令");
  await app.waitFor("text:parse_line");
  for (const expected of ["已思考", "任务 3/3", "编辑", "运行", "搜索"]) {
    expect(app.texts()).toContain(expected);
  }
  expect(missingKeys(app.texts())).toEqual([]);
});

test("settings switch the language at run time", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-page-general");
  expect(app.shows("id:sidebar")).toBe(false);
  await app.press("id:setting-locale");
  await app.press("id:setting-locale-zh-CN");
  await app.waitFor("text:语言");
  expect(app.storage().locale).toBe("zh-CN");
  await app.press("id:settings-nav-machines");
  await app.waitFor("id:settings-page-machines");
  await app.waitFor("text:智能体运行时保持唤醒");
  await app.press("id:settings-nav-general");
  await app.press("id:setting-locale");
  await app.press("id:setting-locale-en");
  await app.waitFor("text:Language");
  await app.press("id:settings-back");
  await app.waitFor("text:Worked for");
  expect(app.shows("id:settings")).toBe(false);
});

for (const platform of ["macos", "windows"] as const) {
  test(`desktop links launch and reopen one main window on ${platform}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform, storage: {}, urlScheme: "s1code://" });
    await app.waitFor("text:fix parser");
    expect(app.windowIds()).toEqual(["main"]);
    await app.window("main").pressClose();
    expect(app.windowIds()).toEqual([]);
    expect(app.quit()).toBe(false);
    await app.reopen();
    await app.waitFor("text:fix parser");
    await app.openWithUrl("s1code://open");
    await app.reopen();
    expect(app.windowIds()).toEqual(["main"]);
    expect(app.window("main").state()?.focused).toBe(true);
    expect(app.shows("id:add-machine")).toBe(false);
  });
}

for (const locale of ["en", "zh-CN"]) {
  test(`the roomy new chat composer sits under a centred title in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale } });
    await app.waitFor("id:worked", { timeout: 10000 });
    await app.press("id:nav-new");
    await app.waitFor("id:new-git-menu");
    expect(app.texts()).toContain(locale === "en" ? "What should we work on?" : "这次要做什么？");
    expect(app.texts()).toContain(locale === "en" ? "Not using Git" : "未使用 Git");
    expect(missingKeys(app.texts())).toEqual([]);
    expect(app.enabled("id:new-send")).toBe(false);
    const bar = app.layout("id:new-composer-bar");
    const title = app.layout("id:new-title");
    if (!bar || !title) throw new Error("New chat composer missing");
    expect(bar.height).toBe(100);
    expect(Math.abs(title.x + title.width / 2 - (bar.x + bar.width / 2))).toBeLessThanOrEqual(1);
    expect(app.shows("id:new-status-line >> text:sandbox")).toBe(true);
    await app.type("id:new-input", locale === "en" ? "Look through this folder" : "看一遍这个文件夹");
    await app.waitUntil(() => app.enabled("id:new-send"));
    expect(app.layout("id:new-composer-bar")?.y).toBe(bar.y);
  });
}

for (const locale of ["en", "zh-CN"]) {
  test(`a real fake turn accepts or denies an approval in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale } });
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

test("a parent starts with its subagents folded, keeps urgent children visible, and unfolds from the leading chevron", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.press("id:picker-open-search");
  await app.type("id:picker-search", "delegate");
  await app.press("id:model-delegate");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-delegate", { state: "gone" });
  await app.type("id:new-input", "Delegate the review");
  await app.press("id:new-send");
  const parent = "id:sidebar >> label:Delegate the review";
  await app.waitFor(`${parent} >> label:Needs attention`, { timeout: 15000 });
  expect(app.shows("id:sidebar >> text:Sandbox approvals")).toBe(false);
  await app.press("id:nav-search");
  await app.type("id:search-command", "fix parser");
  await app.press("id:search-dialog >> text:fix parser");
  await app.waitFor("id:thread-title >> text:fix parser");
  await app.hover(`${parent} >> text:Delegate the review`);
  await app.waitFor("id:hint-text >> text:2 pending approval");
  expect(app.shows("label:Expand subagents")).toBe(false);
  await app.hover(`${parent} >> id:row-leading`);
  await app.press("label:Expand subagents");
  await app.waitFor("id:sidebar >> text:Sandbox approvals");
  expect(app.shows("id:thread-title >> text:fix parser")).toBe(true);
  await app.waitUntil(() => JSON.parse(app.storage()["sidebar.expanded"] ?? "[]").length === 1);
  await app.rightClick("id:sidebar >> text:Delegate the review");
  await app.press("id:thread-menu-fold");
  await app.waitFor("id:sidebar >> text:Sandbox approvals", { state: "gone" });
  await app.waitUntil(() => JSON.parse(app.storage()["sidebar.expanded"] ?? "[]").length === 0);
  await app.rightClick("id:sidebar >> text:Delegate the review");
  await app.press("id:thread-menu-fold");
  await app.waitFor("id:sidebar >> text:Sandbox approvals");
  await app.press("id:sidebar >> text:Sandbox approvals");
  await app.waitFor("id:side-chat");
  await app.waitFor("id:side-composer");
  expect(missingKeys(app.texts())).toEqual([]);
});

test("a two-line subagent summary opens the full graph and a single approval dock in both locales", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { "details-card": "1" } });
  await app.waitFor("id:details-card", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.press("id:picker-open-search");
  await app.type("id:picker-search", "delegate");
  await app.press("id:model-delegate");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-delegate", { state: "gone" });
  await app.type("id:new-input", "Coordinate the crew");
  await app.press("id:new-send");
  await app.waitFor("id:details-crew-badge", { timeout: 15000 });
  expect(app.shows("id:crew-summary")).toBe(false);
  await app.press("id:details-crew");
  await app.waitFor("id:crew-summary >> id:crew-answer", { timeout: 15000 });
  await app.waitFor("id:crew-summary >> id:crew-open", { timeout: 15000 });
  expect(app.layout("id:crew-summary")!.height).toBeLessThanOrEqual(60);
  expect(app.shows("id:workbench")).toBe(false);
  await app.press("id:toggle-workbench");
  await app.waitFor("id:crew-panel >> id:crew-tree");
  expect(app.shows("id:crew-lead")).toBe(true);
  await app.waitFor("id:crew-tree >> text:Approval", { timeout: 15000 });
  await app.waitFor("id:crew-tree >> text:Needs reply", { timeout: 15000 });
  expect(app.shows("id:crew-summary")).toBe(false);
  await app.press("id:crew-tree >> text:Sandbox approvals");
  await app.waitFor("id:side-review-in-main");
  expect(app.shows("id:approval-dock")).toBe(true);
  expect(app.shows("id:side-approval-dock")).toBe(false);
  await app.press("id:tab-crew");
  await app.waitFor("id:crew-panel >> id:crew-tree");
  expect(missingKeys(app.texts())).toEqual([]);

  const zh = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { locale: "zh-CN", "details-card": "1" } });
  await zh.waitFor("id:details-crew", { timeout: 10000 });
  await zh.press("id:details-crew");
  await zh.waitFor("id:crew-summary >> id:crew-open");
  await zh.waitFor("id:crew-summary >> id:crew-answer");
  expect(zh.layout("id:crew-summary")!.height).toBeLessThanOrEqual(60);
  await zh.press("id:crew-open");
  await zh.waitFor("id:crew-panel");
  await zh.waitUntil(() => zh.texts().some((line) => line.includes("个待你处理")), { timeout: 15000 });
  expect(zh.texts()).toContain("待审批");
  expect(zh.texts()).toContain("最近进展");
  expect(missingKeys(zh.texts())).toEqual([]);
});

for (const locale of ["en", "zh-CN"]) {
  test(`a chat with no workspace lands under Chats in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale } });
    const zh = locale === "zh-CN";
    const none = zh ? "无工作区" : "No workspace";
    const choose = zh ? "选择工作区" : "Choose workspace";
    const prompt = zh
      ? "随便聊聊旅行计划，我想找个周末可以去的地方，最好能坐火车到达，附近有适合散步的公园。如果下雨，希望也有室内可以参观的博物馆。"
      : "Plan a weekend trip by train somewhere with a park and a museum for rainy days";
    await newChatInSandbox(app, zh);
    await app.hover("id:new-project-menu");
    await app.press("id:new-project-clear");
    await app.waitFor(`id:new-status-line >> text:${choose}`);
    expect(app.shows("id:new-project-clear")).toBe(false);
    expect(app.shows("id:new-git-menu")).toBe(false);
    expect(app.shows("id:new-branch-menu")).toBe(false);
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor("id:chats-section >> text:Generated Title", { timeout: 10000 });
    await app.waitFor("id:thread-title >> text:Generated Title");
    await app.waitFor(`id:composer-place >> text:${none}`);
    expect(app.shows("id:composer-branch-picker")).toBe(false);
    expect(app.shows(`id:chats-section >> text:${zh ? "对话" : "Chats"}`)).toBe(true);
    const row = "id:chats-section >> text:Generated Title >> nth=0";
    expect(app.shows("id:chats-toggle-count")).toBe(false);
    await app.press("id:chats-toggle");
    await app.waitFor("id:chats-toggle-count");
    expect(countAfter(app, zh ? "对话" : "Chats")).toBeGreaterThanOrEqual(1);
    expect(app.shows(row)).toBe(false);
    await app.press("id:chats-toggle");
    await app.waitFor("id:chats-toggle-count", { state: "gone" });
    await app.waitFor(row);
    await app.hover(row);
    await app.waitFor(`id:thread-hint-detail >> text:${none}`);
    expect(app.texts().some((line) => line.includes(zh ? "未知分支" : "Unknown branch"))).toBe(false);
    await app.rightClick(row);
    await app.waitFor("id:thread-menu-archive");
    expect(app.shows("id:thread-menu-worktree-settings")).toBe(false);
    await app.keyboard.press("escape");
    await app.waitFor("id:thread-menu-archive", { state: "gone" });
    await app.waitFor("id:details-location", { timeout: 10000 });
    await app.press("id:details-location");
    await app.waitFor(`id:environment-summary >> text:${none}`);
    expect(app.shows("id:details-editor")).toBe(false);
    expect(app.shows("id:details-location-reveal")).toBe(false);
    expect(app.shows("id:details-path-copy")).toBe(false);
    expect(app.count(`id:sidebar >> text:${none}`)).toBe(0);
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

test("a new chat starts in the project of the chat being viewed", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await app.press("id:sidebar >> text:fix parser");
  await app.waitFor("id:thread-title >> text:fix parser");
  await app.press("id:nav-new");
  await app.hover("id:new-project-menu");
  await app.press("id:new-project-clear");
  await app.waitFor("id:new-status-line >> text:Choose workspace");
  await app.type("id:new-input", "Scratch question");
  await app.press("id:new-send");
  await app.waitFor("id:thread-title >> text:Scratch question", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.waitFor("id:new-project-menu >> text:Choose workspace");
  await app.press("id:sidebar >> text:fix parser");
  await app.waitFor("id:thread-title >> text:fix parser");
  await app.press("id:nav-new");
  await app.waitFor("id:new-project-menu >> text:sandbox");
});

for (const locale of ["en", "zh-CN"]) {
  test(`rewinding to a message returns its prompt to the composer in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const prompt = zh ? "回退测试的问题" : "Question to rewind";
    const entry = `label:${zh ? "回退到这条消息之前" : "Rewind to before this message"}`;
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale } });
    await newChatInSandbox(app, zh);
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor("id:approval-dock", { timeout: 15000 });
    await app.press("id:approval-once");
    await app.waitFor("id:approval-dock", { state: "gone" });
    await app.waitFor("id:worked", { timeout: 15000 });
    await app.rightClick(`id:conversation >> text:${prompt}`);
    await app.waitUntil(() => app.shows(entry) && app.enabled(entry), { timeout: 15000 });
    await app.press(entry);
    await app.waitFor("id:confirm-dialog");
    expect(app.shows("id:confirm-secondary")).toBe(false);
    expect(app.texts()).toContain(zh ? "回退并保留改动" : "Revert and keep changes");
    expect(missingKeys(app.texts())).toEqual([]);
    await app.press("id:confirm-accept");
    await app.waitFor(`id:composer >> text:${prompt}`, { timeout: 10000 });
    await app.waitFor(`id:conversation >> text:${prompt}`, { state: "gone", timeout: 10000 });
  });

  test(`editing a message opens the composer in place and sends a new message in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const prompt = zh ? "编辑测试的问题" : "Question to edit";
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale } });
    await newChatInSandbox(app, zh);
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor("id:approval-dock", { timeout: 15000 });
    await app.press("id:approval-once");
    await app.waitFor("id:worked", { timeout: 15000 });
    await app.press(`id:conversation >> label:${zh ? "编辑" : "Edit"}`);
    await app.waitFor(`id:edit-composer >> text:${prompt}`);
    expect(app.texts()).toContain(zh ? "将作为新消息发送" : "Sends as a new message");
    expect(missingKeys(app.texts())).toEqual([]);
    await app.press("id:edit-cancel");
    await app.waitFor("id:edit-composer", { state: "gone" });
    await app.press(`id:conversation >> label:${zh ? "编辑" : "Edit"}`);
    await app.waitFor("id:edit-composer");
    await app.press("id:edit-send");
    await app.waitFor("id:edit-composer", { state: "gone", timeout: 10000 });
    await app.waitUntil(() => app.count(`id:conversation >> text:${prompt}`) === 2, { timeout: 10000 });
  });
}

for (const locale of ["en", "zh-CN"]) {
  test(`clear arms a fresh session that the next message starts in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale } });
    await newChatInSandbox(app, zh);
    await app.type("id:new-input", zh ? "清空前的问题" : "Question before clearing");
    await app.press("id:new-send");
    await app.waitFor("id:approval-dock", { timeout: 15000 });
    await app.press("id:approval-once");
    await app.waitFor("id:worked", { timeout: 15000 });
    await app.type("id:composer-input", "/clear");
    await app.press("id:send");
    await app.waitFor("id:fresh-session");
    expect(app.texts()).toContain(zh ? "新会话" : "New session");
    await app.press("id:fresh-session");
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
  test(`marking a parent with running subagents done explains the refusal in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const prompt = zh ? "标为完成前委派的任务" : "Delegate before marking done";
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { locale } });
    await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.press("id:picker-open-search");
    await app.type("id:picker-search", "delegate");
    await app.waitFor("id:model-delegate", { timeout: 10000 });
    await app.press("id:model-delegate");
    await app.keyboard.press("escape");
    await app.waitFor("id:model-delegate", { state: "gone" });
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor("id:conversation >> text:Sandbox approvals", { timeout: 15000 });
    await app.waitFor("id:conversation >> id:copy-answer", { timeout: 15000 });
    await app.waitFor("id:background-work >> text:2");
    expect(app.texts().join("")).toContain(zh ? "2 个后台任务" : "2 background tasks");
    const row = `id:sidebar >> label:${prompt}`;
    await app.waitFor(row);
    await app.rightClick(`${row} >> text:${prompt}`);
    await app.waitFor("id:thread-menu-archive");
    await app.press("id:thread-menu-archive");
    expect(app.shows("id:confirm-dialog")).toBe(false);
    const reason = zh ? "这个对话还有后台任务在运行。请等它们结束或先停止，再标为完成。" : "This chat has background work running. Wait for it or stop it before marking it done.";
    await app.waitUntil(() => app.accessibility(`${row} >> label:${reason}`)?.role === "image", { timeout: 10000 });
    await app.hover(`${row} >> text:${prompt}`);
    await app.waitFor(`text:${reason}`);
    expect(app.count(`id:sidebar >> text:${prompt}`)).toBe(1);
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

for (const locale of ["en", "zh-CN"]) {
  test(`a delegated question the parent leaves unanswered opens the child in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const prompt = zh ? "委派并等待提问" : "Delegate and wait for a question";
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { locale } });
    await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.press("id:picker-open-search");
    await app.type("id:picker-search", "delegate");
    await app.press("id:model-delegate");
    await app.keyboard.press("escape");
    await app.waitFor("id:model-delegate", { state: "gone" });
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    const ready = () => app.shows("id:approval-once") && app.enabled("id:approval-once");
    const waiting = () => app.shows(`id:child-waiting >> text:${zh ? "回答 Sandbox questions" : "Answer Sandbox questions"}`);
    await app.waitUntil(ready, { timeout: 15000 });
    expect(app.shows("id:child-waiting")).toBe(false);
    while (!waiting()) {
      await app.press("id:approval-once");
      await app.waitUntil(() => waiting() || ready(), { timeout: 15000 });
    }
    await app.waitFor("id:background-work", { state: "gone" });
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
  await app.press("id:picker-open-search");
  await app.type("id:picker-search", "delegate-nested");
  await app.press("id:model-delegate-nested");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-delegate-nested", { state: "gone" });
  await app.type("id:new-input", "Relay the review");
  await app.press("id:new-send");
  await app.waitFor("id:approval-dock >> text:Nested approvals", { timeout: 15000 });
  await app.waitUntil(() => app.enabled("id:approval-once"), { timeout: 10000 });
  expect(app.texts()).toContain("Allow once");
  await app.press("id:approval-once");
  await app.waitUntil(() => !app.shows("id:approval-dock") || app.enabled("id:approval-once"), { timeout: 10000 });
  expect(missingKeys(app.texts())).toEqual([]);
});

test("a queued approval waits for a fresh decision", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {}, clock: {} });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.press("id:picker-open-search");
  await app.type("id:picker-search", "inbox");
  await app.waitFor("id:model-inbox", { timeout: 10000 });
  await app.press("id:model-inbox");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-inbox", { state: "gone" });
  await app.type("id:new-input", "Review the pending requests");
  await app.press("id:new-send");
  await app.waitFor("id:conversation >> text:echo fake-inbox", { timeout: 15000 });
  await app.hover("id:sidebar >> label:Review the pending requests >> id:row-leading");
  await app.waitFor("label:Expand subagents", { timeout: 15000 });
  await app.press("label:Expand subagents");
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

async function askQuestion(app: App, prompt: string, model = "question") {
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.press("id:picker-open-search");
  await app.type("id:picker-search", model);
  await app.press(`id:model-${model}`);
  await app.keyboard.press("escape");
  await app.waitFor(`id:model-${model}`, { state: "gone" });
  await app.type("id:new-input", prompt);
  await app.press("id:new-send");
  await app.waitFor("id:question-dock", { timeout: 15000 });
}

test("a question pages through numbered options and submits every answer", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await askQuestion(app, "Review parser cases");
  const first = app.texts();
  for (const expected of ["Cases", "Which parser cases should we investigate?", "Choose any that apply", "Unicode", "Non-ASCII fields", "Whitespace", "Padded fields", "Next"]) {
    expect(first).toContain(expected);
  }
  expect(app.accessibility("id:question-progress")?.label).toBe("1/2");
  expect(first).not.toContain("What else should the tests cover?");
  expect(app.shows("id:question-back")).toBe(false);
  expect(app.enabled("id:question-submit")).toBe(false);
  await app.waitUntil(() => app.enabled("id:question-option >> nth=0"));
  await app.keyboard.press("alt+2");
  await app.waitUntil(() => app.accessibility("id:question-option >> nth=1")?.selected === true);
  await app.press("text:Unicode");
  await app.waitUntil(() => app.accessibility("id:question-option >> nth=0")?.selected === true);
  await app.press("text:Whitespace");
  await app.waitUntil(() => app.accessibility("id:question-option >> nth=1")?.selected !== true);
  await app.press("id:question-submit");
  await app.waitFor("id:question-dock >> text:What else should the tests cover?");
  expect(app.accessibility("id:question-progress")?.label).toBe("2/2");
  expect(app.texts()).toContain("Submit");
  expect(app.enabled("id:question-submit")).toBe(false);
  await app.press("id:question-back");
  await app.waitFor("id:question-dock >> text:Which parser cases should we investigate?");
  expect(app.accessibility("id:question-option >> nth=0")?.selected).toBe(true);
  await app.press("id:question-submit");
  await app.waitFor("id:question-dock >> text:What else should the tests cover?");
  await app.type("id:composer-input", "Empty files");
  await app.waitUntil(() => app.enabled("id:question-submit"));
  await app.press("id:question-submit");
  await app.waitFor("id:question-dock", { state: "gone" });
  await app.waitFor("text:Answer: Unicode, Empty files", { timeout: 15000 });
  expect(missingKeys(app.texts())).toEqual([]);
});

test("question drafts belong to the displayed request", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  for (const prompt of ["Review first parser", "Review second parser"]) {
    await askQuestion(app, prompt);
  }
  await app.press("text:Unicode");
  await app.waitUntil(() => app.enabled("id:question-submit"));
  await app.press("id:question-submit");
  await app.waitFor("id:question-dock >> text:What else should the tests cover?");
  await app.type("id:composer-input", "Second parser only");
  await app.waitUntil(() => app.enabled("id:question-submit"));
  await app.press("id:sidebar >> text:Review first parser");
  await app.waitFor("id:thread-title >> text:Review first parser");
  await app.waitFor("id:question-dock >> text:Which parser cases should we investigate?");
  expect(app.accessibility("id:question-option >> nth=0")?.selected).not.toBe(true);
  expect(app.enabled("id:question-submit")).toBe(false);
  await app.press("id:sidebar >> text:Review second parser");
  await app.waitFor("id:thread-title >> text:Review second parser");
  await app.waitFor("id:question-dock >> text:What else should the tests cover?");
  await app.waitUntil(() => app.enabled("id:question-submit"));
});

test("a question answered by message outlives its turn, starts the next one, or is dismissed", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await askQuestion(app, "Pick a chart color", "question-message");
  await app.waitFor("text:I will wait for your answer.", { timeout: 15000 });
  expect(app.shows("id:question-dock >> text:Which color should the chart use?")).toBe(true);
  await app.waitUntil(() => app.enabled("id:question-option >> nth=1"));
  await app.press("text:Blue");
  await app.waitUntil(() => app.enabled("id:question-submit"));
  await app.press("id:question-submit");
  await app.waitFor("id:question-dock", { state: "gone" });
  await app.waitFor("text:Answer: Blue", { timeout: 15000 });
  await askQuestion(app, "Pick another chart color", "question-message");
  await app.waitFor("text:I will wait for your answer.", { timeout: 15000 });
  await app.waitUntil(() => app.enabled("id:question-dismiss"));
  await app.press("id:question-dismiss");
  await app.waitFor("id:question-dock", { state: "gone" });
  await app.press("id:worked");
  await app.waitFor("text:Dismissed");
  expect(app.texts()).not.toContain("Answer: Blue");
  expect(missingKeys(app.texts())).toEqual([]);
});

async function askSecret(app: App, prompt: string) {
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.press("id:picker-open-search");
  await app.type("id:picker-search", "secret");
  await app.waitFor("id:model-secret", { timeout: 10000 });
  await app.press("id:model-secret");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-secret", { state: "gone" });
  await app.type("id:new-input", prompt);
  await app.press("id:new-send");
  await app.waitFor("id:secret-dock", { timeout: 15000 });
}

test("a secret card follows the agent's message and records only that the values were saved", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await askSecret(app, "QA the checkout");
  const texts = app.texts();
  for (const expected of [
    "Staging login",
    "Agent access for 24h",
    "Sign in to staging with a card-less account for the Checkout test.",
    "Email",
    "Password",
    "One-time code (optional)",
    "Open staging.example.com",
    "Decline",
    "Save securely",
  ]) {
    expect(texts).toContain(expected);
  }
  expect(texts.some((text) => text.includes("Your account already has a card on file"))).toBe(true);
  expect(app.count("id:secret-reveal")).toBe(2);
  expect(app.enabled("id:secret-save")).toBe(false);
  await app.type("id:secret-input >> nth=0", "qa@example.com");
  await app.type("id:secret-input >> nth=1", "hunter2-staging");
  await app.waitUntil(() => app.enabled("id:secret-save"));
  await app.press("id:secret-reveal >> nth=0");
  await app.waitFor("id:secret-reveal >> text:Hide");
  await app.press("id:secret-save");
  await app.waitFor("id:secret-dock", { state: "gone" });
  await app.waitFor("text:Finished the staging sign-in step.", { timeout: 15000 });
  await app.waitFor("id:worked");
  await app.press("id:worked");
  await app.waitFor("text:Saved securely and kept private");
  const after = app.texts();
  expect(after).toContain("Asked for");
  expect(after.some((text) => text.includes("hunter2-staging"))).toBe(false);
  expect(after.some((text) => text.includes("qa@example.com"))).toBe(false);
  expect(missingKeys(after)).toEqual([]);
});

test("declining a secret card closes it and the request reads as declined", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await askSecret(app, "QA the checkout again");
  await app.press("id:secret-decline");
  await app.waitFor("id:secret-dock", { state: "gone" });
  await app.waitFor("text:Finished the staging sign-in step.", { timeout: 15000 });
  await app.waitFor("id:worked");
  await app.press("id:worked");
  await app.waitFor("text:Declined");
  expect(missingKeys(app.texts())).toEqual([]);
});

test("a subagent approval sits under its row with deny beside it and view behind a right press", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1800, height: 900, storage: { "tools-expanded": "1" } });
  await app.waitFor("id:tools-panel", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.press("id:picker-open-search");
  await app.type("id:picker-search", "delegate");
  await app.press("id:model-delegate");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-delegate", { state: "gone" });
  await app.type("id:new-input", "Coordinate the crew");
  await app.press("id:new-send");
  await app.waitFor("id:tools-next >> text:Allow once", { timeout: 15000 });
  await app.waitFor("id:tools-panel >> text:Needs reply", { timeout: 15000 });
  expect(app.shows("id:tools-git-action-primary")).toBe(false);
  expect(app.shows("id:tools-next-crew-deny")).toBe(true);
  await app.rightClick("id:tools-next-crew-allow");
  await app.press("id:tools-next-crew-view");
  await app.waitFor("id:side-review-in-main");
  expect(missingKeys(app.texts())).toEqual([]);
});
