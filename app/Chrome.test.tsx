import { expect, open, test } from "nsh/test";

const wide = { width: 1200, height: 800 };

function missingKeys(texts: string[]): string[] {
  return texts.filter((text) => text.startsWith("en.") || text.startsWith("zh-CN."));
}

test("the window controls collapse the sidebar into the top bar and remember it", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.count("id:window-controls")).toBe(1);
  expect(app.shows("id:sidebar >> id:window-logo")).toBe(true);
  expect(app.enabled("id:nav-back")).toBe(false);
  expect(app.enabled("id:nav-forward")).toBe(false);
  await app.press("id:toggle-workbench");
  await app.waitFor("id:workbench");
  const panel = app.layout("id:workbench");
  const buttons = ["toggle-sidebar", "nav-back", "nav-forward"];
  const positions = () => buttons.map((id) => {
    const box = app.layout(`id:${id}`);
    if (!box) throw new Error(`Missing ${id}`);
    return box.x;
  });
  const expanded = positions();
  await app.press("id:toggle-sidebar");
  await app.waitFor("id:sidebar", { state: "gone" });
  expect(app.shows("id:main >> id:window-controls")).toBe(true);
  expect(app.count("id:window-logo")).toBe(0);
  expanded.forEach((x, index) => expect(app.layout(`id:${buttons[index]}`)?.x).toBeLessThan(x));
  expect(app.layout("id:workbench")).toEqual(panel);
  await app.waitUntil(() => app.storage()["sidebar.collapsed"] === "1");
  await app.keyboard.press("mod+b");
  await app.waitFor("id:sidebar");
  expect(app.shows("id:sidebar >> id:window-logo")).toBe(true);
  expect(app.shows("id:main >> id:window-controls")).toBe(false);
  expect(positions()).toEqual(expanded);
  expect(app.layout("id:workbench")).toEqual(panel);
  await app.waitUntil(() => app.storage()["sidebar.collapsed"] === "0");
});

test("a collapsed sidebar stays collapsed after a relaunch", async () => {
  const app = await open("./App.tsx", { ...wide, storage: { "sidebar.collapsed": "1" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.waitFor("id:sidebar", { state: "gone" });
  expect(app.count("id:window-logo")).toBe(0);
});

test("the window keeps its size across a relaunch", async () => {
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  const saved = app.storage()["nsh.window:main"];
  expect(saved).toBeTruthy();
  const placement = JSON.parse(saved ?? "{}") as { bounds?: { size?: { width: number; height: number } } };
  const width = placement.bounds?.size?.width ?? 0;
  const height = placement.bounds?.size?.height ?? 0;
  expect(width).toBeGreaterThan(0);
  expect(height).toBeGreaterThan(0);
  expect(app.window("main").state()?.bounds.size.width).toBe(width);
});

test("a smaller remembered window opens at the remembered size", async () => {
  const remembered = JSON.stringify({
    mode: "normal",
    bounds: { origin: { x: 120, y: 90 }, size: { width: 900, height: 700 } },
  });
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: { "nsh.window:main": remembered } });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  const state = app.window("main").state();
  expect(state?.bounds.size.width).toBe(900);
  expect(state?.bounds.size.height).toBe(700);
});

test("the narrow layout opens and closes the drawer with the sidebar toggle", async () => {
  const app = await open("./App.tsx", { width: 420, height: 820, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:open-drawer");
  await app.waitFor("id:sidebar");
  await app.press("id:sidebar >> id:toggle-sidebar");
  await app.waitFor("id:sidebar", { state: "gone" });
});

test("settings shows the logo without history controls", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.keyboard.press("mod+,");
  await app.waitFor("id:settings-nav");
  expect(app.shows("id:window-logo")).toBe(true);
  expect(app.shows("id:nav-back")).toBe(false);
  await app.press("id:settings-nav-shortcuts");
  await app.waitFor("id:settings-page-shortcuts");
  for (const expected of ["Show or hide the sidebar", "Layout", "Go back", "Go forward"]) {
    expect(app.texts()).toContain(expected);
  }
});

test("the title opens the thread menu on right click and the more menu keeps only removal", async () => {
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.rightClick("id:thread-title");
  await app.waitFor("id:thread-menu-rename");
  for (const id of ["thread-menu-pin", "thread-menu-unread", "thread-menu-copy", "thread-menu-archive", "thread-menu-delete"]) {
    expect(app.shows(`id:${id}`)).toBe(true);
  }
  expect(app.enabled("id:thread-menu-rename")).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("id:thread-menu-rename", { state: "gone" });
  await app.press("id:more-menu");
  await app.waitFor("id:thread-menu-archive");
  expect(app.shows("id:thread-menu-delete")).toBe(true);
  expect(app.shows("id:thread-menu-rename")).toBe(false);
  expect(app.shows("id:thread-menu-pin")).toBe(false);
  expect(app.texts()).not.toContain("New context");
});

test("the narrow more menu keeps every thread action", async () => {
  const app = await open("./App.tsx", { width: 420, height: 820, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:more-menu");
  await app.waitFor("id:thread-menu-rename");
  for (const id of ["thread-menu-pin", "thread-menu-unread", "thread-menu-copy", "thread-menu-archive", "thread-menu-delete"]) {
    expect(app.shows(`id:${id}`)).toBe(true);
  }
});

test("the title shows a static environment icon and the footer opens its details", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.shows("id:thread-env")).toBe(true);
  expect(app.texts()).not.toContain("This Mac");
  expect(app.accessibility("id:thread-env")?.role).toBe("image");
  await app.press("id:env-menu");
  await app.waitFor("text:This Mac");
});

test("the window chrome is translated", async () => {
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: { locale: "zh-CN" } });
  await app.waitFor("text:fix parser", { timeout: 10000 });
  expect(app.texts()).not.toContain("本机");
  await app.rightClick("id:thread-title");
  await app.waitFor("id:thread-menu-rename");
  expect(missingKeys(app.texts())).toEqual([]);
  await app.keyboard.press("escape");
  await app.press("id:sidebar-options");
  await app.waitFor("id:sidebar-archived");
  expect(missingKeys(app.texts())).toEqual([]);
});

test("maximized workbench keeps window controls visible when sidebar is collapsed", async () => {
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  const toggleX = app.layout("id:toggle-sidebar")?.x ?? 0;
  await app.press("id:toggle-sidebar");
  await app.waitFor("id:sidebar", { state: "gone" });
  await app.keyboard.press("mod+shift+b");
  await app.waitFor("id:workbench");
  await app.keyboard.press("mod+shift+b");
  await app.waitFor("id:main", { state: "gone" });
  expect(app.count("id:window-controls")).toBe(1);
  expect(app.shows("id:workbench >> id:window-controls")).toBe(true);
  expect(app.shows("id:toggle-sidebar")).toBe(true);
  expect(app.shows("id:nav-back")).toBe(true);
  expect(app.shows("id:nav-forward")).toBe(true);
  expect(app.layout("id:toggle-sidebar")?.x).toBeLessThan(toggleX);
  const forward = app.layout("id:nav-forward");
  const tab = app.layout("id:tab-changes");
  expect(forward).toBeTruthy();
  expect(tab).toBeTruthy();
  expect((tab?.x ?? 0)).toBeGreaterThanOrEqual((forward?.x ?? 0) + (forward?.width ?? 0));
  await app.press("id:toggle-sidebar");
  await app.waitFor("id:sidebar");
  expect(app.count("id:window-controls")).toBe(1);
  expect(app.shows("id:sidebar >> id:window-controls")).toBe(true);
  expect(app.shows("id:workbench >> id:window-controls")).toBe(false);
  expect(app.shows("id:main")).toBe(false);
});

test("mod+shift+b is ignored on NewThread and in settings", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.keyboard.press("mod+,");
  await app.waitFor("id:settings-nav");
  await app.keyboard.press("mod+shift+b");
  await app.keyboard.press("escape");
  await app.waitFor("id:settings-nav", { state: "gone" });
  expect(app.shows("id:workbench")).toBe(false);
  await app.press("id:nav-new");
  await app.waitFor("id:new-thread");
  await app.keyboard.press("mod+shift+b");
  expect(app.shows("id:workbench")).toBe(false);
  await app.press("id:nav-back");
  await app.waitFor("id:main");
  expect(app.shows("id:workbench")).toBe(false);
});

test("closing workbench remembers closed state across navigation and preserves maximize on tab or file switch", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:chip-changes");
  await app.waitFor("id:workbench");
  await app.press("id:maximize-workbench");
  await app.waitFor("id:main", { state: "gone" });
  await app.press("id:tab-files");
  await app.waitFor("id:files-panel");
  expect(app.shows("id:main")).toBe(false);
  await app.press("id:tab-changes");
  await app.waitFor("id:workbench-diff");
  await app.press("id:workbench-pane >> text:src/parser.rs");
  expect(app.shows("id:main")).toBe(false);
  await app.press("id:close-workbench");
  await app.waitFor("id:workbench", { state: "gone" });
  await app.waitFor("id:main");
  await app.press("id:nav-new");
  await app.waitFor("id:new-thread");
  await app.press("id:nav-back");
  await app.waitFor("id:main");
  expect(app.shows("id:workbench")).toBe(false);
});

test("narrow workbench hides maximize, toggles via mod+shift+b, and keeps close pinned while tabs scroll", async () => {
  const app = await open("./App.tsx", { width: 420, height: 820, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:chip-changes");
  await app.waitFor("id:workbench");
  expect(app.shows("id:maximize-workbench")).toBe(false);
  const close = app.layout("id:close-workbench");
  expect(close).toBeTruthy();
  expect((close?.x ?? 0) + (close?.width ?? 0)).toBeLessThanOrEqual(420);
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "workbench");
  await app.waitFor("text:Open Workspace", { state: "gone" });
  expect(app.texts()).not.toContain("Conversation and workbench");
  expect(app.texts()).toContain("Workbench only");
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog", { state: "gone" });
  await app.keyboard.press("mod+shift+b");
  await app.waitFor("id:workbench", { state: "gone" });
});

test("narrow wide-mode workbench keeps maximize and close buttons pinned while tabs scroll", async () => {
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: { "workbench-width": "280" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:chip-changes");
  await app.waitFor("id:workbench");
  const close = app.layout("id:close-workbench");
  const maximize = app.layout("id:maximize-workbench");
  expect(close).toBeTruthy();
  expect(maximize).toBeTruthy();
  expect((close?.x ?? 0) + (close?.width ?? 0)).toBeLessThanOrEqual(1280);
  expect((maximize?.x ?? 0) + (maximize?.width ?? 0)).toBeLessThanOrEqual(close?.x ?? 0);
});

test("ephemeral tool tab falls back to changes after switching threads away and back", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("id:agent-menu", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.type("id:picker-search", "tools-rich");
  await app.press("id:model-tools-rich");
  await app.type("id:new-input", "Inspect ephemeral tab");
  await app.press("id:new-send");
  await app.waitUntil(() => app.texts().some((text) => text.includes("Tool inspection complete. One command failed.")), { timeout: 15000 });
  await app.waitFor("id:worked");
  await app.press("id:worked");
  await app.press("text:cargo test --color always");
  await app.waitFor("id:tool-terminal >> text:Open in workbench");
  await app.press("id:tool-terminal >> text:Open in workbench");
  await app.waitFor("id:workbench-body >> id:tool-terminal");
  await app.press("id:sidebar >> text:fix parser >> nth=0");
  await app.waitFor("id:workbench", { state: "gone" });
  await app.press("id:sidebar >> text:Inspect ephemeral tab >> nth=0");
  await app.waitFor("id:workbench");
  expect(app.shows("id:tab-tools")).toBe(false);
  expect(app.shows("id:tab-changes")).toBe(true);
  expect(app.texts()).not.toContain("Open a step to see its full output here");
});
