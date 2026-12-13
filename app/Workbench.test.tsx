import { expect, open, test, type App } from "nsh/test";
import { missingKeys, wide } from "./LiveTestKit";

test("the narrow layout moves the sidebar into a drawer", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 420, height: 820, storage: {} });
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
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 760, height: 800, storage: {} });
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
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { "workbench-width": "520" } });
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
  const first = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await first.waitFor("id:worked", { timeout: 10000 });
  await first.press("id:toggle-workbench");
  await first.waitFor("id:workbench-launcher");
  await first.press("id:launch-changes");
  await first.waitFor("id:diff-panel");
  await first.waitUntil(() => (first.storage()["workbench-by-thread"] ?? "").includes('"open":true'));
  const reloaded = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: first.storage() });
  await reloaded.waitFor("id:diff-panel", { timeout: 10000 });
  expect(reloaded.shows("id:tab-changes")).toBe(true);
  await reloaded.press("id:close-workbench");
  await reloaded.waitFor("id:workbench", { state: "gone" });
  await reloaded.waitUntil(() => !(reloaded.storage()["workbench-by-thread"] ?? "").includes('"open":true'));
  const closed = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: reloaded.storage() });
  await closed.waitFor("text:Worked for", { timeout: 10000 });
  expect(closed.shows("id:workbench")).toBe(false);
});

test("the right panel opens tabs from the launcher, previews files, and remembers its tabs", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.shows("id:workbench")).toBe(false);
  await app.waitFor("id:details-card");
  await app.keyboard.press("mod+shift+b");
  await app.waitFor("id:details-card", { state: "gone" });
  await app.keyboard.press("mod+shift+b");
  await app.waitFor("id:details-card");
  await app.keyboard.press("mod+alt+b");
  await app.waitFor("id:workbench-launcher");
  expect(app.shows("id:details-card")).toBe(false);
  expect(app.storage()["details-card"]).toBe("1");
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
  await app.press("id:close-workbench");
  await app.waitFor("id:details-side");
  expect(app.shows("id:details-crew")).toBe(false);
  await app.press("id:details-side");
  await app.waitFor("id:side-composer-input >> text:parser.rs L1 to L4");
  expect(app.shows("id:side-chat >> id:selection-context-chip")).toBe(false);
  expect(app.shows("id:details-card")).toBe(false);
  await app.hover(`id:tab-chat-${sideId}`);
  await app.press(`id:tab-chat-${sideId}-close`);
  await app.waitFor("id:side-chat", { state: "gone" });
  await app.waitFor(`id:tab-chat-${sideId}`, { state: "gone" });
  await app.waitUntil(() => !(app.storage()["composer-drafts"] ?? "").includes('"kind":"review-comment"'));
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
  test(`the context summary is read only and compaction is available from search in ${locale}`, async () => {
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
    await app.waitFor("id:context-summary");
    expect(app.storage()["details-card"]).toBe("0");
    await app.keyboard.press("escape");
    await app.waitFor("id:details-panel", { state: "gone" });
    const before = app.accessibility("id:context-ring")?.label;
    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog");
    const compact = zh ? "压缩对话" : "Compact conversation";
    await app.type("id:search-command", compact);
    await app.press(`id:search-dialog >> text:${compact}`);
    await app.waitFor("text:/compact");
    await app.waitUntil(() => {
      const after = app.accessibility("id:context-ring")?.label;
      return after != null && after !== before;
    }, { timeout: 15000 });
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

test("thread tools stay above the composer in a short window", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 420, storage: {} });
  await app.waitFor("id:details-card", { timeout: 10000 });
  await app.waitFor("id:composer-bar");
  await app.press("id:details-context");
  await app.waitFor("id:details-panel");
  for (const id of ["details-card", "details-panel"]) {
    const box = app.layout(`id:${id}`)!;
    expect(box.y + box.height).toBeLessThanOrEqual(app.layout("id:composer-bar")!.y);
  }
});

test("one summary at a time, direct tools and a transient rail leave the reading pane intact", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("id:details-changes", { timeout: 10000 });
  expect(app.layout("id:details-card")?.width).toBe(36);
  expect(app.shows("id:toggle-details")).toBe(false);
  await app.press("id:details-changes");
  await app.waitFor("id:changes-summary");
  expect(app.shows("id:workbench")).toBe(false);
  await app.press("id:details-links");
  await app.waitFor("id:details-linked-summary");
  expect(app.shows("id:changes-summary")).toBe(false);
  await app.press("id:toggle-workbench");
  await app.waitFor("id:linked-items");
  expect(app.shows("id:details-card")).toBe(false);
  const original = app.layout("id:workbench");
  await app.press("id:toggle-details");
  await app.waitFor("id:details-card");
  await app.press("id:details-location");
  await app.waitFor("id:environment-summary");
  expect(app.layout("id:workbench")).toEqual(original);
  await app.keyboard.press("escape");
  await app.waitFor("id:environment-summary", { state: "gone" });
  expect(app.shows("id:details-card")).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("id:details-card", { state: "gone" });
  expect(app.shows("id:linked-items")).toBe(true);
  await app.press("id:toggle-details");
  await app.press("id:details-files");
  await app.waitFor("id:files-panel");
  expect(app.shows("id:details-card")).toBe(false);
  expect(app.shows("id:tab-linked")).toBe(true);
  await app.press("id:close-workbench");
  await app.waitFor("id:details-card");
  expect(app.shows("id:details-panel")).toBe(false);
  expect(app.shows("id:toggle-details")).toBe(false);
  await app.keyboard.press("mod+shift+b");
  await app.waitFor("id:details-card", { state: "gone" });
  expect(app.shows("id:toggle-details")).toBe(true);
  await app.keyboard.press("mod+alt+b");
  await app.waitFor("id:files-panel");
  await app.keyboard.press("mod+shift+b");
  await app.waitFor("id:details-card");
  await app.press("id:tab-linked");
  await app.waitFor("id:details-card", { state: "gone" });
  await app.press("id:close-workbench");
  await app.waitFor("id:workbench", { state: "gone" });
  expect(app.storage()["details-card"]).toBe("0");
  expect(app.shows("id:details-card")).toBe(false);
});

test("the rail expands in place into one panel that stays open where it fits", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1800, height: 900, storage: {} });
  await app.waitFor("id:tools-expand", { timeout: 10000 });
  const center = (id: string) => {
    const box = app.layout(`id:${id}`);
    if (!box) throw new Error(`Missing ${id}`);
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  };
  expect(center("details-card").x).toBe(center("toggle-workbench").x);
  const expand = center("tools-expand");
  await app.press("id:tools-expand");
  await app.waitFor("id:tools-panel");
  expect(center("tools-collapse")).toEqual(expand);
  await app.press("id:tools-row-changes");
  await app.waitFor("id:tools-open-changes >> id:changes-summary");
  expect(app.shows("id:details-panel")).toBe(false);
  await app.press("id:thread-title");
  expect(app.shows("id:tools-open-changes")).toBe(true);
  expect(app.storage()["tools-expanded"]).toBe("1");
  await app.press("id:tools-row-files");
  await app.waitFor("id:files-panel");
  expect(app.shows("id:tools-panel")).toBe(false);
  await app.press("id:close-workbench");
  await app.waitFor("id:tools-panel");
  await app.press("id:tools-collapse");
  await app.waitFor("id:details-card");
  expect(app.storage()["tools-expanded"]).toBe("0");
});

test("where the panel would cover the chat it stays open only until the next outside press", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("id:tools-expand", { timeout: 10000 });
  await app.press("id:tools-expand");
  await app.waitFor("id:tools-panel");
  await app.press("id:thread-title");
  await app.waitFor("id:tools-panel", { state: "gone" });
  expect(app.shows("id:details-card")).toBe(true);
  expect(app.storage()["tools-expanded"]).not.toBe("1");
  await app.press("id:tools-expand");
  await app.waitFor("id:tools-panel");
  await app.keyboard.press("escape");
  await app.waitFor("id:tools-panel", { state: "gone" });
  expect(app.shows("id:details-card")).toBe(true);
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
