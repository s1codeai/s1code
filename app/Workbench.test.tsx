import { expect, open, test, type App } from "nsh/test";
import { appReady, missingKeys, wide } from "./LiveTestKit";
import { stackedBarGeometry, type BarSegment } from "./src/ui/ContextBar";
import { diffLines, patchChunks } from "./src/features/forge/diffLines";
import { reviewPrimary } from "./src/features/forge/PullRequestReview";
import { byWeight, changedFolders } from "./src/features/workbench/changedFolders";
import type { PullRequestPanelView, ReviewPermissionsView } from "./src/store/types";

test("a large change groups into the folders that hold the most lines", () => {
  const files = (folder: string, count: number, additions: number) =>
    Array.from({ length: count }, (_, index) => ({ path: [folder, `${index}.ts`].filter(Boolean).join("/"), additions: additions + index, deletions: 1 }));
  const changed = [...files("", 1, 3), ...files("docs", 2, 1), ...files("app/src/forge", 12, 10), ...files("app/src/sidebar", 9, 5)];
  const folders = changedFolders(changed, 3);
  expect(folders.map(({ path, files }) => [path, files])).toEqual([["app/src/forge", 12], ["app/src/sidebar", 9], ["docs", 2]]);
  expect(folders[0]).toMatchObject({ additions: 186, deletions: 12, first: "app/src/forge/11.ts" });
  expect(changedFolders(changed, 5).reduce((sum, folder) => sum + folder.files, 0)).toBe(changed.length);
  const conflicted = { path: "z.ts", additions: 0, deletions: 0, status: "conflicted" };
  expect(byWeight([...changed, conflicted])[0]).toEqual(conflicted);
});

test("PR line comments preserve source coordinates across hunks, sides, and files", () => {
  const patch = ["diff --git a/one b/one", "@@ -20,2 +18,3 @@", " context", "-before", "+after", "+extra",
    "@@ -80 +82 @@", "-old", "+new", "diff --git a/two b/two", "@@ -3 +4 @@", "-before", "+after", ""].join("\n");
  const lines = diffLines(patchChunks(patch));
  expect(lines.range({ side: "new", start: 1, end: 2 })).toEqual({ file: 0, line: 20, startLine: 19 });
  expect(lines.range({ side: "new", start: 2, end: 3 })).toBe(undefined);
  expect(lines.index(1, "old", 3)).toBe(3);
  expect(lines.range({ side: "old", start: 3, end: 3 })).toEqual({ file: 1, line: 3, startLine: undefined });
});

test("the PR primary control follows platform clearance and otherwise stays blocked", () => {
  const base: PullRequestPanelView = {
    title: "Changes", state: "open", isDraft: false, headBranch: "topic", baseBranch: "main", canMarkReady: true,
    checks: [], mergeMethods: ["squash"], commits: [], reviews: [], reasons: [], canMerge: true,
  };
  const permissions: ReviewPermissionsView = {
    canEdit: true, canEditMaintainers: false, canRequestReviewers: false, canLabel: false, canResolve: false,
    canApprove: false, canDeleteBranch: false, canEnableAutoMerge: true, autoMergeEnabled: false, labels: [], labelColors: [], reviewers: [],
  };
  expect(reviewPrimary({ ...base, state: "merged", permissions }, false)).toBe(null);
  expect(reviewPrimary({ ...base, state: "closed", permissions }, false)).toBe("reopen");
  expect(reviewPrimary({ ...base, state: "merged", permissions: { ...permissions, canDeleteBranch: true } }, false)).toBe("deleteBranch");
  expect(reviewPrimary({ ...base, canMerge: false, mergeability: "conflicting" }, false)).toBe("blocked");
  expect(reviewPrimary({ ...base, isDraft: true, permissions }, false)).toBe("ready");
  expect(reviewPrimary({ ...base, isDraft: true, canMarkReady: false, permissions }, false)).toBe("blocked");
  expect(reviewPrimary({ ...base, canMerge: false, inMergeQueue: true }, false)).toBe("disableAutoMerge");
  expect(reviewPrimary({ ...base, canMerge: false, permissions: { ...permissions, autoMergeEnabled: true } }, false)).toBe("disableAutoMerge");
  expect(reviewPrimary({ ...base, canMerge: false, reasons: ["pending"], permissions }, false)).toBe("enableAutoMerge");
  expect(reviewPrimary({ ...base, canMerge: false, reasons: ["failing"], permissions }, false)).toBe("blocked");
  expect(reviewPrimary({ ...base, canMerge: false, reasons: ["reviewRequired"], permissions }, true)).toBe("approve");
  expect(reviewPrimary({ ...base, canMerge: false, reasons: ["actionRequired"], permissions }, false)).toBe("blocked");
  expect(reviewPrimary({ ...base, canMerge: false, reasons: ["incomplete"], permissions }, false)).toBe("blocked");
  expect(reviewPrimary({ ...base, reasons: ["noChecks", "noReview"], permissions }, false)).toBe("merge");
});

const geometryTolerance = 1e-8;

test("context bar omits zero shares and fits a tiny share inside its true extent", () => {
  const segment: BarSegment = { key: "messages", tone: "chart1", share: 0 };
  expect(stackedBarGeometry([segment], 200)).toEqual([]);
  const tiny = stackedBarGeometry([{ ...segment, share: 0.001 }], 200);
  expect(tiny.map(({ x, width, radius }) => ({ x, width, radius }))).toEqual([{ x: 0, width: 0.2, radius: 0.1 }]);
});

test("context bar subtracts gaps without moving the used or reserved extent", () => {
  const segments: BarSegment[] = [
    { key: "messages", tone: "chart1", share: 0.25 },
    { key: "tools", tone: "chart2", share: 0.065 },
    { key: "skills", tone: "muted", share: 0.0075 },
    { key: "memory", tone: "muted", share: 0.0075 },
    { key: "buffer", tone: "buffer", share: 0.665 },
  ];
  const geometry = stackedBarGeometry(segments, 200);
  expect(geometry.map(({ tone }) => tone)).toEqual(["chart1", "chart2", "muted", "buffer"]);
  const usedEnd = geometry[2]!.x + geometry[2]!.width;
  expect(Math.abs(geometry[2]!.width - 2)).toBeLessThan(geometryTolerance);
  expect(Math.abs(usedEnd - 66)).toBeLessThan(geometryTolerance);
  expect(Math.abs(geometry[3]!.x - usedEnd - 2)).toBeLessThan(geometryTolerance);
  expect(Math.abs(geometry[3]!.x + geometry[3]!.width - 199)).toBeLessThan(geometryTolerance);
});

test("context bar fits many members and retains its final segment at full capacity", () => {
  const segments: BarSegment[] = Array.from({ length: 100 }, (_, index) => ({
    key: `member-${index}`, tone: "chart3", share: 0.009,
  }));
  segments.push({ key: "buffer", tone: "buffer", share: 0.1 });
  const geometry = stackedBarGeometry(segments, 200);
  expect(geometry.length).toBeLessThan(segments.length);
  expect(geometry.at(-1)?.tone).toBe("buffer");
  expect(geometry.some(({ width, radius }) => width <= 0 || radius > Math.min(width, 6) / 2)).toBe(false);
  const end = geometry.at(-1)!;
  expect(Math.abs(end.x + end.width - 200)).toBeLessThan(geometryTolerance);
});

for (const [kind, command, field] of [
  ["issues", "Issues", "forge-assignee"],
  ["pullRequests", "Pull requests", "forge-author"],
] as const) {
  test(`the ${kind} filters reveal a searchable submenu on wide and narrow screens`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "web", storage: { locale: "en" } });
    await app.waitFor("id:thread-title", { timeout: 10000 });
    await app.press("id:nav-search");
    await app.type("id:search-command", command);
    const action = `id:search-dialog >> text:${command}`;
    await app.waitFor(action);
    await app.press(action);
    await app.waitFor(`id:forge-page-${kind}`);
    await app.press("id:forge-filters");
    await app.waitFor(`id:${field}`);
    await app.press(`id:${field}`);
    await app.waitFor("id:forge-filter-query");
    await app.press("id:forge-filter-any");
    await app.waitFor("id:forge-state", { state: "gone" });
    await app.setViewport(270, 820);
    await app.press("id:forge-filters");
    await app.waitFor("id:forge-state");
    if (app.layout(`id:${field}`)?.clipped) await app.scroll("id:forge-state", 350);
    await app.waitFor(`id:${field}`);
    await app.press(`id:${field}`);
    await app.waitFor("id:forge-filter-query");
  });
}

for (const [locale, colorScheme] of [["en", "light"], ["zh-CN", "dark"]] as const) {
  test(`the Review header fits every tab on a narrow ${locale} screen in ${colorScheme} mode`, async () => {
    const app = await open("./App.tsx", { ...wide, reducedMotion: true, platform: "web", colorScheme, storage: { locale } });
    await app.waitFor("id:thread-title", { timeout: 10000 });
    await app.press("id:nav-review");
    await app.waitFor("id:forge-page-all");
    await app.setViewport(270, 820);
    await app.waitFor("id:review-issues");
    expect(app.layout("id:review-issues")?.clipped).toBe(false);
    await app.press("id:review-issues");
    await app.waitFor("id:forge-page-issues");
    await app.keyboard.press("mod+w");
    await app.waitFor("id:thread-title");
  });
}

test("a commit row opens its detail inline and omits a subject-only message", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "web", storage: { locale: "en" } });
  const thread = "id:sidebar >> text:Commit graph fixture";
  await app.waitFor(thread, { timeout: 10000 });
  await app.press(thread);
  await app.waitFor("id:thread-title >> text:Commit graph fixture");
  await app.press("id:toggle-workbench");
  await app.waitFor("id:launch-history");
  await app.press("id:launch-history");
  const row = "id:history-scroll >> text:Seed >> nth=0";
  await app.waitFor(row, { timeout: 10000 });
  const before = app.layout(row)!;
  await app.press(row);
  await app.waitFor("id:history-detail");
  await app.waitFor("id:history-copy-sha");
  expect(app.layout(row)?.y).toBe(before.y);
  expect(app.shows("id:history-message")).toBe(false);
  expect(app.shows("id:history-detail >> text:Seed")).toBe(false);
  expect(app.shows("id:history-commit-card")).toBe(false);
  await app.press(row);
  await app.waitFor("id:history-detail", { state: "gone" });
});

test("the narrow layout moves the sidebar into a drawer", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 420, height: 820, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.shows("id:sidebar")).toBe(false);
  await app.press("id:open-drawer");
  await app.waitFor("id:sidebar");
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-nav");
  await app.press("id:settings-nav-agents");
  await app.waitFor("id:settings-page-agents");
  await app.press("id:settings-narrow-back");
  await app.waitFor("id:settings-nav");
  await app.type("id:settings-search", "terminal");
  await app.waitFor("id:settings-search");
  await app.press("id:settings-result-settings.key.toggleTerminal");
  await app.waitFor("id:settings-row-settings.key.toggleTerminal");
});

for (const platform of ["macos", "windows", "linux"] as const) {
  test(`the focused terminal toggles and keeps its output on ${platform}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform, ...wide, storage: { locale: "en" } });
    await app.waitFor("id:worked", { timeout: 10000 });
    await app.keyboard.press("mod+j");
    await app.waitFor("id:terminal-view");
    await app.type("id:terminal-view", "printf 'first-%s\\n' output");
    await app.keyboard.press("enter");
    const output = "id:terminal-view >> text:first-output";
    await app.waitFor(output);
    await app.keyboard.press("mod+j");
    await app.waitFor("id:terminal-panel", { state: "gone" });
    await app.keyboard.press("mod+j");
    await app.waitFor(output);
    await app.type("id:terminal-view", "printf 'next-%s\\n' output; exit");
    await app.keyboard.press("enter");
    await app.waitFor("id:terminal-view >> text:next-output");
    await app.waitFor("id:terminal-exited");
    await app.keyboard.press("mod+w");
    await app.waitFor("id:terminal-panel", { state: "gone" });
  });
}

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

test("a narrow files panel shows the tree or the file, never both", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 760, height: 800, storage: {} });
  await app.waitFor("id:worked", { timeout: 10000 });
  await app.keyboard.press("mod+shift+f");
  await app.waitFor("id:file-dir-src");
  const panel = app.layout("id:files-panel")!;
  const tree = app.layout("id:files-tree")!;
  expect(tree.width).toBe(panel.width);
  expect(tree.y + tree.height).toBe(panel.y + panel.height);
  expect(app.shows("id:files-tree-toggle")).toBe(false);
  await app.type("id:files-filter", "parser");
  await app.waitFor("id:file-hit-src/parser.rs");
  await app.waitFor("id:file-dir-src", { state: "gone" });
  await app.press("id:files-clear-search");
  await app.waitFor("id:file-dir-src");
  expect(app.value("id:files-filter")).toBe("");
  await app.press("id:file-dir-src");
  await app.waitFor("id:file-tree-src/parser.rs");
  await app.press("id:file-tree-src/parser.rs");
  await app.waitFor("id:file-text");
  await app.waitFor("id:files-tree", { state: "gone" });
  await app.press("id:files-tree-toggle");
  await app.waitFor("id:files-tree");
  expect(app.layout("id:files-tree")!.width).toBe(panel.width);
  await app.press("id:file-tree-src/parser.rs");
  await app.waitFor("id:files-tree", { state: "gone" });
  await app.waitFor("id:file-text");
  await app.press("id:files-back");
  await app.waitFor("id:files-tree");
  expect(app.shows("id:file-text")).toBe(false);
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

test("workbench tabs share the strip, keep their close button concentric and move by drag", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.keyboard.press("mod+alt+b");
  await app.waitFor("id:workbench-launcher");
  await app.press("id:launch-changes");
  await app.waitFor("id:tab-changes");
  for (const kind of ["files", "history"]) {
    await app.press("id:workbench-add-trigger");
    await app.press(`id:add-${kind}`);
    await app.waitFor(`id:tab-${kind}`);
  }
  const box = (tab: string) => app.layout(`id:tab-${tab}`)!;
  const shown = () => ["changes", "files", "history"].toSorted((a, b) => box(a).x - box(b).x).join();
  expect(shown()).toBe("changes,files,history");
  expect(box("changes").width).toBe(box("history").width);
  await app.hover("id:tab-changes");
  await app.waitFor("id:tab-changes-close");
  const [tab, close] = [box("changes"), box("changes-close")];
  expect([close.y - tab.y, tab.x + tab.width - close.x - close.width, tab.y + tab.height - close.y - close.height]).toEqual([4, 4, 4]);
  await app.drag("id:tab-history", { x: -3 * box("history").width });
  await app.waitUntil(() => shown() === "history,changes,files");
  await app.waitUntil(() => /"history".*"changes".*"files"/.test(app.storage()["workbench-by-thread"] ?? ""));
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
  expect(app.shows("id:details-card")).toBe(true);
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
  expect(app.layout("id:files-tree")!.width).toBe(app.layout("id:files-panel")!.width);
  expect(app.enabled("id:files-back")).toBe(false);
  await app.press("id:file-tree-src/parser.rs");
  await app.waitFor("id:tab-file-src/parser.rs");
  expect(app.shows("id:tab-files")).toBe(false);
  await app.waitFor("id:file-viewer");
  await app.waitFor("id:file-download");
  await app.waitFor("id:file-text");
  expect(app.shows("id:files-tree")).toBe(true);
  await app.press("id:files-back");
  await app.waitFor("id:tab-files");
  expect(app.shows("id:tab-file-src/parser.rs")).toBe(false);
  await app.press("id:file-more-trigger");
  await app.press("id:file-recents");
  await app.press("id:file-recent-src/parser.rs");
  await app.waitFor("id:tab-file-src/parser.rs");
  await app.press("id:file-more-trigger");
  await app.waitFor("id:file-show");
  expect(app.shows("id:file-recents")).toBe(false);
  await app.press("id:file-show");
  await app.press("id:file-line-numbers");
  await app.waitUntil(() => app.storage()["files-line-numbers"] === "0");
  await app.press("id:file-wrap");
  await app.waitUntil(() => app.storage()["files-wrap"] === "1");
  await app.keyboard.press("Escape");
  await app.waitFor("id:file-wrap", { state: "gone" });
  await app.keyboard.press("Escape");
  await app.waitFor("id:file-show", { state: "gone" });
  await app.press("id:files-back");
  await app.waitFor("id:tab-files");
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
  const line = "id:file-text >> text:fn parse_line(line: &str) -> Option<(&str, &str)> {";
  await app.waitFor(line);
  await app.press(line);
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

  const startSideChat = async () => {
    await selectParserFile(app);
    await app.keyboard.press("mod+shift+s");
    await app.waitFor("id:side-chat-context");
  };
  const draft = `side-draft-${parentId}`;
  await startSideChat();
  await app.waitUntil(() => count(draft) === 1);
  await app.press("id:side-send");
  const tab = () => /"id":"chat:([^"]+)"/.exec(app.storage()["workbench-by-thread"] ?? "")?.[1];
  await app.waitUntil(() => tab() !== undefined);
  const sent = tab()!;
  await app.press("id:tab-file-src/parser.rs");
  await startSideChat();
  await app.waitUntil(() => count(draft) === 1);
  await app.press(`id:tab-chat-${sent}`);
  await app.press("id:tab-file-src/parser.rs");
  await selectParserFile(app);
  await app.keyboard.press("left");
  await app.waitUntil(() => app.accessibility("id:file-more-trigger")?.description == null);
  await app.keyboard.press("shift+down");
  await app.waitUntil(() => app.accessibility("id:file-more-trigger")?.description === "Line 1 selected");
  await app.press("id:file-more-trigger");
  await app.press("id:file-add-to-side-chat");
  await app.waitFor("id:side-chat");
  await app.waitUntil(() => count(sent) === 1);
  expect(Object.keys(drafts()).length).toBe(3);
  expect(count(draft)).toBe(1);
  expect(drafts()[sent]?.context?.records[0]).toMatchObject({ kind: "review-comment", filePath: "src/parser.rs" });
  expect(drafts()[sent]?.context?.records[0]?.diff).not.toContain("split_once");
});

test("the new side chat shortcut carries selected file lines and closing the unsent chat clears them", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { "details-card": "1" } });
  await openParserFile(app);
  await selectParserFile(app);
  await app.keyboard.press("mod+shift+s");
  await app.waitFor("id:side-chat");
  await app.waitUntil(() => (app.storage()["composer-drafts"] ?? "").includes('"kind":"review-comment"'));
  await app.press("id:close-workbench");
  await app.waitFor("id:details-side");
  expect(app.shows("id:details-crew")).toBe(false);
  await app.press("id:details-side");
  await app.waitFor("id:side-composer-input >> text:parser.rs L1 to L4");
  expect(app.shows("id:side-chat >> id:selection-context-chip")).toBe(false);
  await app.hover("id:tab-chat-pending:1");
  await app.press("id:tab-chat-pending:1-close");
  await app.waitFor("id:side-chat", { state: "gone" });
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
  await app.waitFor("id:file-add-to-chat");
  expect(app.enabled("id:file-add-to-chat")).toBe(true);
  await app.press("id:file-add-to-side-chat");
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
  await app.press("id:file-add-to-chat");
  await app.waitFor("id:composer-input >> text:parser.rs");
  await app.waitUntil(() => (app.storage()["composer-drafts"] ?? "").includes("src/parser.rs"));
  await app.keyboard.press("mod+a");
  await app.keyboard.press("backspace");
  await app.waitFor("id:composer-input >> text:parser.rs", { state: "gone" });
  await app.waitUntil(() => !(app.storage()["composer-drafts"] ?? "").includes("src/parser.rs"));
});

test("the first-message title and search result show context labels", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { locale: "en" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.press("id:picker-open-search");
  await app.type("id:picker-search", "profile");
  await app.press("id:model-profile");
  await app.keyboard.press("escape");
  await app.waitFor("id:model-profile", { state: "gone" });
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
});

for (const locale of ["en", "zh-CN"]) {
  test(`the context summary is read only and compaction is available from search in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { locale, "details-card": "0" } });
    const prompt = zh ? "压缩前先修解析器" : "Fix the parser before compacting";
    await appReady(app);
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.press("id:picker-open-search");
    await app.type("id:picker-search", "context");
    await app.waitFor("id:model-context", { timeout: 10000 });
    await app.press("id:model-context");
    await app.keyboard.press("escape");
    await app.waitFor("id:model-context", { state: "gone" });
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor(`id:thread-title >> text:${prompt}`, { timeout: 10000 });
    await app.waitFor("text:Context: 42000 / 200000 tokens", { timeout: 15000 });
    const summary = () => app.texts().find((text) => /^[\d.]+\S* \/ [\d.]+\S*$/.test(text));
    await app.keyboard.press("mod+shift+b");
    await app.waitFor("id:details-card");
    await app.press("id:details-context");
    await app.waitFor("id:context-summary");
    await app.waitUntil(() => summary() !== undefined);
    const before = summary();
    await app.keyboard.press("escape");
    await app.waitFor("id:details-panel", { state: "gone" });
    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog");
    const compact = zh ? "压缩对话" : "Compact conversation";
    await app.type("id:search-command", compact);
    await app.press(`id:search-dialog >> text:${compact}`);
    const receipt = zh ? "已压缩对话" : "Compacted conversation";
    await app.waitFor(`text:${receipt}`);
    expect(app.texts().filter(text => [receipt, "/compact", "compact"].includes(text))).toEqual([receipt]);
    await app.press("id:details-context");
    await app.waitFor("id:context-summary");
    await app.waitUntil(() => {
      const after = summary();
      return after !== undefined && after !== before;
    }, { timeout: 15000 });
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

test("a tall composer neither clips a summary card nor meets the rail", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 640, storage: {} });
  await app.waitFor("id:details-card", { timeout: 10000 });
  await app.waitFor("id:composer-bar");
  await app.type("id:composer-input", Array.from({ length: 12 }, (_, line) => `line ${line}`).join("\n"));
  await app.press("id:details-context");
  await app.waitFor("id:details-panel");
  const box = (id: string) => app.layout(`id:${id}`)!;
  expect(box("details-panel-scroll").height).toBeGreaterThanOrEqual(box("context-summary").height);
  expect(box("details-panel").y + box("details-panel").height).toBeLessThanOrEqual(640);
  expect(box("composer-bar").x + box("composer-bar").width).toBeLessThanOrEqual(box("details-card").x);
});

test("one summary at a time, and the thread tools get a button only beside an open right panel", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  const beside = ["details-card", "toggle-details"];
  const tools = () => ["details-card", "details-panel", "tools-surface", "toggle-details"].filter((id) => app.shows(`id:${id}`));
  const offered = async () => {
    await app.keyboard.press("mod+k");
    await app.type("id:search-command", "maximize");
    await app.waitFor("id:search-dialog >> text:Maximize workbench");
    await app.clear("id:search-command");
    await app.type("id:search-command", "chat tools");
    await app.waitFor("id:search-dialog >> text:Maximize workbench", { state: "gone" });
    const found = app.shows("id:search-dialog >> text:Hide chat tools");
    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog", { state: "gone" });
    return found;
  };
  await app.waitFor("id:details-changes", { timeout: 10000 });
  expect(app.layout("id:details-card")?.width).toBe(28);
  expect(tools()).toEqual(["details-card"]);
  await app.press("id:details-changes");
  await app.waitFor("id:changes-summary");
  expect(app.shows("id:workbench")).toBe(false);
  await app.press("id:details-location");
  await app.waitFor("id:environment-summary");
  expect(app.shows("id:changes-summary")).toBe(false);
  await app.press("id:thread-title");
  await app.waitFor("id:environment-summary", { state: "gone" });
  expect(tools()).toEqual(["details-card"]);
  await app.press("id:details-links");
  await app.waitFor("id:details-linked-summary");

  await app.press("id:toggle-workbench");
  await app.waitFor("id:linked-items");
  expect(tools()).toEqual(beside);
  await app.press("id:thread-title");
  await app.press("id:tab-linked");
  expect(tools()).toEqual(beside);
  expect(await offered()).toBe(true);
  await app.press("id:maximize-workbench");
  await app.waitFor("id:thread-title", { state: "gone" });
  expect(tools()).toEqual([]);
  expect(await offered()).toBe(false);
  await app.keyboard.press("mod+shift+b");
  await app.press("id:maximize-workbench");
  await app.waitFor("id:thread-title");
  expect(tools()).toEqual(beside);

  await app.press("id:toggle-details");
  await app.waitFor("id:details-card", { state: "gone" });
  expect(tools()).toEqual(["toggle-details"]);
  await app.press("id:close-workbench");
  await app.waitFor("id:details-card");
  expect(tools()).toEqual(["details-card"]);
  await app.press("id:toggle-workbench");
  await app.waitFor("id:linked-items");
  expect(tools()).toEqual(["toggle-details"]);
  expect(app.storage()["tools-beside"]).toBe("0");
});

test("thread tools hidden while the right panel is closed come back from their button beside it", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("id:details-card", { timeout: 10000 });
  await app.keyboard.press("mod+shift+b");
  await app.waitFor("id:details-card", { state: "gone" });
  expect(app.shows("id:toggle-details")).toBe(false);
  await app.press("id:toggle-workbench");
  await app.waitFor("id:toggle-details");
  expect(app.shows("id:details-card")).toBe(false);
  await app.press("id:toggle-details");
  await app.waitFor("id:details-card");
  await app.press("id:close-workbench");
  await app.waitFor("id:toggle-workbench");
  expect(app.shows("id:details-card")).toBe(true);
  expect(app.shows("id:toggle-details")).toBe(false);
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
  await app.waitFor("id:tools-row-changes");
  expect(app.shows("id:details-panel")).toBe(false);
  await app.press("id:thread-title");
  expect(app.shows("id:tools-row-changes")).toBe(true);
  expect(app.storage()["tools-expanded"]).toBe("1");
  await app.press("id:tools-row-files");
  await app.waitFor("id:files-panel");
  expect(app.shows("id:tools-panel")).toBe(true);
  await app.press("id:close-workbench");
  await app.waitFor("id:files-panel", { state: "gone" });
  expect(app.shows("id:tools-panel")).toBe(true);
  await app.press("id:tools-collapse");
  await app.waitFor("id:details-card");
  expect(app.storage()["tools-expanded"]).toBe("0");
});

test("a panel that covers the chat stays until it is collapsed, docks once it fits, and makes way for the right panel", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 960, height: 800, storage: {} });
  const right = (id: string) => app.layout(`id:${id}`)!.x + app.layout(`id:${id}`)!.width;
  const covers = () => right("composer-bar") > app.layout("id:tools-surface")!.x;
  await app.waitFor("id:tools-expand", { timeout: 10000 });
  await app.press("id:tools-expand");
  await app.waitFor("id:tools-panel");
  await app.press("id:thread-title");
  expect(app.shows("id:tools-panel")).toBe(true);
  expect(covers()).toBe(true);
  expect(app.storage()["tools-expanded"]).not.toBe("1");
  await app.setViewport(1800, 900);
  await app.waitUntil(() => !covers());
  await app.setViewport(960, 800);
  await app.waitUntil(covers);
  await app.keyboard.press("escape");
  await app.waitFor("id:tools-panel", { state: "gone" });
  expect(app.shows("id:details-card")).toBe(true);

  await app.press("id:tools-expand");
  await app.press("id:tools-row-files");
  await app.waitFor("id:files-panel");
  await app.setViewport(1000, 800);
  await app.waitFor("id:details-card");
  await app.press("id:tools-expand");
  await app.waitFor("id:tools-panel");
  await app.press("id:tab-files");
  expect(app.shows("id:tools-panel")).toBe(true);
  await app.press("id:close-workbench");
  await app.waitFor("id:details-card");
});

test("collapsing a panel that covers the chat keeps the choice to dock it", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 960, height: 800, storage: { "tools-expanded": "1" } });
  await app.waitFor("id:tools-expand", { timeout: 10000 });
  await app.press("id:tools-expand");
  await app.waitFor("id:tools-panel");
  await app.press("id:tools-collapse");
  await app.waitFor("id:tools-panel", { state: "gone" });
  await app.setViewport(1800, 900);
  await app.waitFor("id:tools-panel");
  await app.press("id:tools-collapse");
  await app.waitFor("id:details-card");
  expect(app.storage()["tools-expanded"]).toBe("0");
});

test("the chat yields room to the rail and the docked panel while its scroll bar stays at the edge", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("id:tools-expand", { timeout: 10000 });
  const box = (id: string) => {
    const found = app.layout(`id:${id}`);
    if (!found) throw new Error(`Missing ${id}`);
    return found;
  };
  const edge = (id: string) => box(id).x + box(id).width;
  expect(box("composer-bar").x + box("composer-bar").width).toBeLessThanOrEqual(box("details-card").x);
  expect(edge("conversation")).toBe(edge("main"));
  expect(box("details-files").width).toBe(28);
  await app.press("id:tools-expand");
  await app.waitFor("id:tools-panel");
  await app.press("id:thread-title");
  expect(app.shows("id:tools-panel")).toBe(true);
  expect(app.storage()["tools-expanded"]).toBe("1");
  expect(box("composer-bar").x + box("composer-bar").width).toBeLessThanOrEqual(box("tools-surface").x);
  expect(edge("conversation")).toBe(edge("main"));
});

test("plan stays opt-in, usage limits live in the context meter, and older hidden rows keep their meaning", async () => {
  const legacy = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { "details-card-rows": JSON.stringify(["context"]) } });
  await legacy.waitFor("id:details-changes", { timeout: 10000 });
  expect(legacy.shows("id:details-context")).toBe(false);
  expect(legacy.shows("id:details-tasks")).toBe(false);
  const shown = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { "details-card-rows": JSON.stringify({ tasks: true, usage: true }) } });
  await shown.waitFor("id:details-tasks", { timeout: 10000 });
  await shown.press("id:details-tasks");
  await shown.waitFor("id:tasks-summary");
  expect(shown.shows("id:details-usage")).toBe(false);
  await shown.press("id:details-context");
  await shown.waitFor("id:context-summary");
  expect(shown.shows("id:meter-context")).toBe(true);
  expect(shown.shows("id:meter-speed")).toBe(true);
});

test("the expanded panel leads with one next step, opens rows in the workbench and condenses in a short window", async () => {
  const tall = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1800, height: 900, storage: { "tools-expanded": "1" } });
  await tall.waitFor("id:sidebar >> text:fix parser", { timeout: 10000 });
  await tall.press("id:sidebar >> text:fix parser");
  await tall.waitFor("id:thread-title >> text:fix parser");
  await tall.waitFor("id:tools-density-full", { timeout: 10000 });
  await tall.waitFor("id:tools-next >> id:tools-git-action-initialize");
  expect(tall.shows("id:changes-summary")).toBe(false);
  await tall.press("id:tools-row-context");
  await tall.waitFor("id:tools-open-context >> id:context-summary");
  expect(tall.shows("id:tools-direct")).toBe(false);
  const short = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1800, height: 330, storage: { "tools-expanded": "1" } });
  await short.waitFor("id:sidebar >> text:fix parser", { timeout: 10000 });
  await short.press("id:sidebar >> text:fix parser");
  await short.waitFor("id:thread-title >> text:fix parser");
  await short.waitFor("id:tools-density-compact", { timeout: 10000 });
  expect(short.shows("id:tools-direct")).toBe(true);
  await short.waitFor("id:tools-next >> id:tools-git-action-initialize");
  await short.press("id:tools-row-files");
  await short.waitFor("id:files-panel");
});

for (const locale of ["en", "zh-CN"]) {
  test(`the usage page hides Fake usage in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: zh ? "web" : "macos", storage: { locale, "details-card": "0" } });
    const prompt = zh ? "看看用量" : "Check usage";
    await appReady(app);
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.press("id:picker-open-search");
    await app.type("id:picker-search", "context");
    await app.waitFor("id:model-context", { timeout: 10000 });
    await app.press("id:model-context");
    await app.keyboard.press("escape");
    await app.waitFor("id:model-context", { state: "gone" });
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor("text:Context: 42000 / 200000 tokens", { timeout: 15000 });
    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog");
    const usage = zh ? "打开用量" : "Open usage";
    await app.type("id:search-command", usage);
    await app.press(`id:search-dialog >> text:${usage}`);
    await app.waitFor("id:usage-page");
    await app.press("id:usage-tab-limits");
    await app.waitFor("id:usage-limits");
    expect(app.shows("id:usage-limits-fake")).toBe(false);
    expect(app.shows("id:usage-period")).toBe(false);
    await app.press("id:usage-tab-cost");
    await app.waitFor("id:usage-total-cost", { timeout: 10000 });
    expect(app.shows("id:usage-agent-fake")).toBe(false);
    expect(app.shows("id:usage-limits")).toBe(false);
    expect(app.shows("id:usage-empty")).toBe(true);
    await app.press("id:usage-period-1");
    await app.waitFor("id:usage-total-cost");
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

for (const platform of ["macos", "web"] as const) {
  test(`opening an HTML file uses the ${platform} preview surface`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform, storage: {} });
    await app.waitFor("id:sidebar >> text:fix parser", { timeout: 10000 });
    await app.press("id:sidebar >> text:fix parser");
    await app.waitFor("id:thread-title >> text:fix parser");
    await app.keyboard.press("mod+shift+f");
    await app.waitFor("id:file-dir-docs");
    await app.press("id:file-dir-docs");
    await app.waitFor("id:file-tree-docs/part.glb");
    await app.press("id:file-tree-docs/part.glb");
    await app.waitFor("id:file-info");
    await app.waitFor("id:file-download");
    expect(app.shows("id:file-info-download")).toBe(true);
    expect(app.shows("id:file-reveal")).toBe(platform === "macos");
    await app.press("id:file-tree-docs/report.html");
    if (platform === "macos") {
      await app.waitFor("id:browser-panel >> id:browser-surface");
      await app.waitFor("id:browser-location >> text:report.html");
      await app.waitFor("id:browser-location >> text:docs");
      expect(app.texts().some((text) => text.includes("/api/assets/"))).toBe(false);
    } else {
      await app.waitFor("id:file-html");
      await app.waitFor("id:file-download");
      expect(app.shows("id:browser-panel")).toBe(false);
    }
  });
}
