import { expect, open, test, type App } from "nsh/test";

async function restartPreparedUpdate(app: App) {
  await app.press("id:web-finish-download");
  await app.waitFor("id:updates-ready");
  await app.press("id:sidebar-updates");
  await app.waitFor("id:confirm-dialog >> text:1 running thread will be interrupted.");
  await app.press("id:confirm-cancel");
  await app.waitFor("id:confirm-dialog", { state: "gone" });
  await app.press("id:sidebar-updates");
  await app.waitFor("id:confirm-accept");
  await app.press("id:confirm-accept");
  await app.waitUntil(() => app.accessibility("id:sidebar-updates")?.label === "Restarting…");
}

test("Web shows only fleet offers and confirms daemon completion after a fresh handshake", async () => {
  const app = await open("./UpdatesHarness.tsx", { reducedMotion: true, platform: "web", width: 1100, height: 750, storage: { locale: "en" } });
  expect(app.shows("id:sidebar-updates")).toBe(false);
  await app.press("id:web-connect-daemon");
  await app.waitFor("id:sidebar-updates");
  expect(app.shows("id:confirm-dialog")).toBe(false);
  await app.waitFor("id:update-available-local");
  expect(app.enabled("id:environments-update-all")).toBe(true);
  expect(app.shows("id:web-composer-update")).toBe(false);
  await app.press("id:sidebar-updates");
  expect(app.shows("id:confirm-dialog")).toBe(false);
  await app.waitUntil(() => app.accessibility("id:sidebar-updates")?.label === "Downloading…");
  expect(app.shows("id:updates-button-progress")).toBe(true);
  const unknown = app.layout("id:sidebar-updates");
  await app.press("id:web-download-progress");
  await app.waitUntil(() => app.accessibility("id:sidebar-updates")?.label?.includes("64%") === true);
  expect(app.layout("id:sidebar-updates")).toEqual(unknown);
  expect(app.shows("id:sidebar-updates >> text:64%")).toBe(false);
  await app.waitFor("id:updates-button-progress");
  const ring = app.layout("id:updates-button-progress");
  const button = app.layout("id:sidebar-updates");
  if (!ring || !button) throw new Error("Missing update icon or download progress");
  expect(ring.width).toBe(button.height);
  expect(ring.height).toBe(button.height);
  expect(ring.x + ring.width).toBe(button.x + button.width);
  expect(ring.y).toBe(button.y);
  await app.screenshot("app/shots/updates-after-icon-progress-web.png");
  await app.press("id:sidebar-updates");
  await app.waitFor("id:update-progress-local");
  expect(app.texts().some((text) => text.includes("64%"))).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("id:updates-progress-popover", { state: "gone" });
  await restartPreparedUpdate(app);
  expect(app.shows("id:updates-button-progress")).toBe(true);
  expect(app.layout("id:sidebar-updates")).toEqual(unknown);
  await app.waitFor("id:web-composer-update");
  expect(app.texts()).toContain("This Mac · Restarting…");
  await app.press("id:web-finish-restart");
  await app.waitFor("id:web-composer-update >> text:This Mac updated");
  await app.waitFor("text:Updated 1 environment.");
  await app.waitFor("id:web-composer-update", { state: "gone" });
  await app.waitFor("id:updates-capsule", { state: "gone" });
  expect(app.shows("id:confirm-dialog")).toBe(false);
  await app.waitFor("id:sidebar-updates", { state: "gone" });
}, 60000);

test("Web shows one machine chip for a download, its failure and a dismissal", async () => {
  const app = await open("./UpdatesHarness.tsx", { reducedMotion: true, platform: "web", width: 1100, height: 750, storage: { locale: "en" } });
  await app.press("id:web-connect-daemon");
  await app.waitFor("id:sidebar-updates");
  await app.press("id:sidebar-updates");
  await app.waitFor("id:web-composer-update >> text:This Mac · Downloading…");
  await app.press("id:web-download-progress");
  await app.waitFor("id:web-composer-update >> text:64%");
  await app.press("id:web-fail-download");
  await app.waitFor("id:web-composer-update >> text:This Mac · Update failed");
  expect(app.accessibility("id:web-machine-chip")?.role).toBe("button");
  await app.press("id:web-machine-chip-dismiss");
  await app.waitFor("id:web-composer-update", { state: "gone" });
}, 60000);

test("Web confirms a remote desktop update and follows its download and exact-version reconnect", async () => {
  const app = await open("./UpdatesHarness.tsx", { reducedMotion: true, platform: "web", width: 1100, height: 750,
    storage: { locale: "en", updatesDesktopFixture: "1" } });
  await app.press("id:web-connect-desktop");
  await app.waitFor("id:environments-update-all");
  await app.press("id:environments-update-all");
  expect(app.shows("id:confirm-dialog")).toBe(false);
  await app.waitUntil(() => app.accessibility("id:sidebar-updates")?.label === "Downloading…");
  await app.press("id:web-download-progress");
  await app.waitUntil(() => app.accessibility("id:sidebar-updates")?.label?.includes("64%") === true);
  await restartPreparedUpdate(app);
  expect(app.shows("id:toast >> text:Updated 1 environment.")).toBe(false);
  await app.press("id:web-finish-restart");
  await app.waitFor("text:Updated 1 environment.");
  await app.waitFor("id:updates-capsule", { state: "gone" });
}, 60000);
