import { expect, open, test } from "nsh/test";

const window = { width: 1280, height: 860 };

test("the host pressure warning sits right of settings, explains itself and hides for an hour", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...window, storage: { locale: "en" } });
  await app.waitFor("id:sidebar-host-pressure", { timeout: 20000 });
  const settings = app.layout("id:nav-settings")!;
  const warning = app.layout("id:sidebar-host-pressure")!;
  expect(warning.x).toBeGreaterThanOrEqual(settings.x + settings.width);
  expect(warning.x - (settings.x + settings.width)).toBeLessThanOrEqual(4);
  expect(Math.abs(warning.y - settings.y)).toBeLessThanOrEqual(1);
  await app.hover("id:sidebar-host-pressure");
  await app.waitFor("text:Low on memory · Almost out of disk space");
  await app.waitFor("text:Agents may stop responding");
  await app.press("id:sidebar-host-pressure");
  await app.waitFor("id:host-pressure-summary");
  expect(app.shows("id:host-pressure-kind-memory")).toBe(true);
  await app.waitFor("text:2.1 GB left where s1code keeps its data and worktrees. Agents fail once it is full.");
  expect(app.shows("id:host-pressure-hide-untilClear")).toBe(true);
  expect(app.shows("id:host-pressure-hide-tomorrow")).toBe(true);
  await app.press("id:host-pressure-hide-hour");
  await app.waitFor("id:sidebar-host-pressure", { state: "gone" });
  expect(app.shows("id:nav-settings")).toBe(true);
});

test("the host pressure warning in zh-CN hides until the problem clears", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...window, storage: { locale: "zh-CN" } });
  await app.waitFor("id:sidebar-host-pressure", { timeout: 20000 });
  await app.hover("id:sidebar-host-pressure");
  await app.waitFor("text:内存不足 · 磁盘空间快满了");
  await app.waitFor("text:Agent 可能停止响应");
  await app.press("id:sidebar-host-pressure");
  await app.waitFor("text:问题解决前");
  await app.press("id:host-pressure-hide-untilClear");
  await app.waitFor("id:sidebar-host-pressure", { state: "gone" });
});
