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
  const toggleX = app.layout("id:toggle-sidebar")?.x;
  await app.press("id:toggle-sidebar");
  await app.waitFor("id:sidebar", { state: "gone" });
  expect(app.shows("id:main >> id:window-controls")).toBe(true);
  expect(app.count("id:window-logo")).toBe(0);
  expect(app.layout("id:toggle-sidebar")?.x).toBe(toggleX);
  await app.waitUntil(() => app.storage()["sidebar.collapsed"] === "1");
  await app.keyboard.press("mod+b");
  await app.waitFor("id:sidebar");
  expect(app.shows("id:sidebar >> id:window-logo")).toBe(true);
  expect(app.shows("id:main >> id:window-controls")).toBe(false);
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
  for (const expected of ["Show or hide the sidebar", "Go back", "Go forward"]) {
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
