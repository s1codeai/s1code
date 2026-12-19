import { expect, open, test } from "nsh/test";
import { missingKeys, wide } from "./LiveTestKit";

test("the window controls collapse the sidebar into the top bar and remember it", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.count("id:window-controls")).toBe(1);
  expect(app.shows("id:sidebar >> id:window-logo")).toBe(true);
  expect(app.enabled("id:nav-back")).toBe(false);
  expect(app.enabled("id:nav-forward")).toBe(false);
  await app.keyboard.press("mod+shift+d");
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

test("app shortcuts reach the shell while a composer has the keyboard focus", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.type("id:composer-input", "draft");
  await app.keyboard.press("mod+b");
  await app.waitFor("id:sidebar", { state: "gone" });
  await app.keyboard.press("mod+b");
  await app.waitFor("id:sidebar");
  await app.keyboard.press("mod+n");
  await app.waitFor("id:new-input");
  await app.keyboard.press("mod+[");
  await app.waitFor("id:composer-input");
  expect(app.value("id:composer-input")).toBe("draft");
  await app.keyboard.press("mod+]");
  await app.waitFor("id:new-input");
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.keyboard.press("escape");
  await app.waitFor("id:search-dialog", { state: "gone" });
  await app.keyboard.press("mod+,");
  await app.waitFor("id:settings-nav-environment");
});

test("a sidebar at its minimum width keeps the full wordmark beside the window controls", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { "sidebar.width": "120" } });
  await app.waitFor("id:toggle-sidebar");
  await app.waitUntil(() => app.layout("id:sidebar")?.width === 240);
  expect(app.shows("id:window-logo >> text:Code")).toBe(true);
  const mark = app.layout("id:window-logo");
  const toggle = app.layout("id:toggle-sidebar");
  if (!mark || !toggle) throw new Error("Missing the sidebar header");
  expect(mark.clipped).toBe(false);
  expect(mark.x + mark.width + 78).toBeLessThan(toggle.x);
});

test("a collapsed sidebar stays collapsed after a relaunch", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { "sidebar.collapsed": "1" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.waitFor("id:sidebar", { state: "gone" });
  expect(app.count("id:window-logo")).toBe(0);
});

test("the narrow layout opens and closes the drawer with the sidebar toggle", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 420, height: 820, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:open-drawer");
  await app.waitFor("id:sidebar");
  await app.press("id:sidebar >> id:toggle-sidebar");
  await app.waitFor("id:sidebar", { state: "gone" });
});

test("settings shows the logo without history controls", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  const homeLogo = app.layout("id:window-logo");
  await app.keyboard.press("mod+,");
  await app.waitFor("id:settings-nav");
  expect(app.layout("id:window-logo")?.x).toBe(homeLogo?.x);
  expect(app.layout("id:window-logo")?.y).toBe(homeLogo?.y);
  expect(app.shows("id:nav-back")).toBe(false);
  await app.press("id:settings-nav-shortcuts");
  await app.waitFor("id:settings-page-shortcuts");
  for (const expected of ["Show or hide the sidebar", "Go back", "Go forward"]) {
    expect(app.texts()).toContain(expected);
  }
});

test("title bars clear the macOS window controls in the frame they mount", async () => {
  const modules = { "nsh/desktop": { titleBar: { height: 40, left: 78, right: 0 } } };
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {}, modules });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  const logo = app.layout("id:window-logo");
  expect(logo?.x).toBe(86);
  expect(app.layout("id:thread-title")?.x).toBe((app.layout("id:main")?.x ?? 0) + 8);
  await app.keyboard.press("mod+,");
  await app.waitFor("id:settings-nav");
  expect(app.layout("id:window-logo")).toEqual(logo);
  await app.press("id:settings-back");
  await app.waitFor("id:sidebar");
  expect(app.layout("id:window-logo")).toEqual(logo);
  await app.press("id:toggle-sidebar");
  await app.waitFor("id:sidebar", { state: "gone" });
  expect(app.layout("id:toggle-sidebar")?.x).toBe(86);
});

test("title bars clear the Windows caption buttons only where they meet the right edge", async () => {
  const modules = { "nsh/desktop": { titleBar: { height: 40, left: 0, right: 138 } } };
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "windows", storage: {}, modules });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  const end = (id: string) => {
    const box = app.layout(`id:${id}`);
    if (!box) throw new Error(`Missing ${id}`);
    return box.x + box.width;
  };
  const clear = end("shell") - 138 - 12;
  expect(end("toggle-workbench")).toBe(clear);
  await app.press("id:toggle-workbench");
  await app.waitFor("id:workbench");
  expect(end("close-workbench")).toBe(clear);
  expect(end("maximize-workbench")).toBeLessThan(clear);
});

test("thread tools hug the window edge past the Windows caption buttons", async () => {
  const modules = { "nsh/desktop": { titleBar: { height: 40, left: 0, right: 138 } } };
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "windows", storage: {}, modules });
  await app.waitFor("id:details-card", { timeout: 10000 });
  const end = (id: string) => {
    const box = app.layout(`id:${id}`);
    if (!box) throw new Error(`Missing ${id}`);
    return box.x + box.width;
  };
  expect(end("details-card")).toBe(end("shell") - 8);
  await app.press("id:toggle-workbench");
  await app.waitFor("id:workbench");
  await app.press("id:toggle-details");
  await app.waitFor("id:details-card");
  expect(end("details-card")).toBe(end("main") - 8);
});

test("the title opens the thread menu on right click and the topbar shows icon-only pane toggles", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.rightClick("id:thread-title");
  await app.waitFor("id:thread-menu-rename");
  for (const id of ["thread-menu-pin", "thread-menu-unread", "thread-menu-copy", "thread-menu-archive", "thread-menu-delete"]) {
    expect(app.shows(`id:${id}`)).toBe(true);
  }
  expect(app.enabled("id:thread-menu-rename")).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("id:thread-menu-rename", { state: "gone" });
  expect(app.shows("id:toggle-workbench")).toBe(true);
  expect(app.shows("id:details-card")).toBe(true);
  expect(app.shows("id:toggle-details")).toBe(false);
});

test("marking the open chat unread lasts after leaving it", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:sidebar >> text:fix parser");
  await app.waitFor("id:thread-title >> text:fix parser");
  await app.rightClick("id:thread-title");
  await app.press("id:thread-menu-unread >> text:Mark as Unread");
  await app.waitFor("id:thread-menu-unread", { state: "gone" });
  await app.press("id:nav-new");
  await app.waitFor("id:new-input");
  await app.rightClick("id:sidebar >> text:fix parser");
  await app.waitFor("id:thread-menu-unread >> text:Mark as Read");
});

test("the narrow drawer keeps every thread action on its row menu", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 420, height: 820, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:open-drawer");
  await app.waitFor("id:sidebar");
  await app.press("label:Chat actions");
  await app.waitFor("id:thread-menu-rename");
  for (const id of ["thread-menu-pin", "thread-menu-unread", "thread-menu-copy", "thread-menu-archive", "thread-menu-delete"]) {
    expect(app.shows(`id:${id}`)).toBe(true);
  }
});

test("adjacent narrow drawer icons leave a gap and keep the sidebar icon column", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 420, height: 820, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:open-drawer");
  await app.waitFor("id:sidebar");
  const more = app.layout("id:sidebar >> label:sandbox >> label:More")!;
  const plus = app.layout("label:New chat in sandbox")!;
  expect(plus.x - (more.x + more.width)).toBe(4);
  expect(plus.x + plus.width / 2).toBe(app.layout("id:sidebar >> label:fix parser >> label:Chat actions")!.x + more.width / 2);
});

test("workspace and chat rows share the same compact bounds below the navigation entries", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  const workspace = app.layout("id:sidebar >> label:sandbox")!;
  const chat = app.layout("id:sidebar >> label:fix parser")!;
  expect(app.layout("id:nav-new")!.height).toBe(32);
  expect(chat.height).toBe(28);
  expect([workspace.x, workspace.width, workspace.height]).toEqual([chat.x, chat.width, chat.height]);
});

test("the title shows a static environment icon and thread tools show a read-only environment summary", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { "details-card": "0" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  expect(app.shows("id:thread-env")).toBe(true);
  expect(app.texts()).not.toContain("This Mac");
  expect(app.accessibility("id:thread-env")?.role).toBe("image");
  await app.press("id:toggle-details");
  await app.waitFor("id:details-card");
  expect(app.shows("id:toggle-details")).toBe(false);
  await app.press("id:details-location");
  await app.waitFor("id:details-panel >> text:This Mac");
  expect(app.shows("id:environment-summary")).toBe(true);
  expect(app.shows("id:workbench")).toBe(false);
  await app.press("id:thread-title");
  await app.waitFor("id:environment-summary", { state: "gone" });
});

test("the window chrome is translated", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: { locale: "zh-CN", "details-card": "0" } });
  await app.waitFor("text:fix parser", { timeout: 10000 });
  expect(app.texts()).not.toContain("本机");
  await app.rightClick("id:thread-title");
  await app.waitFor("id:thread-menu-rename");
  expect(missingKeys(app.texts())).toEqual([]);
  await app.keyboard.press("escape");
  await app.press("id:sidebar-options");
  await app.waitFor("id:sidebar-mark-read");
  expect(missingKeys(app.texts())).toEqual([]);
});
