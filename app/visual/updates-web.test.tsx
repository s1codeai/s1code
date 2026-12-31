import { expect, open, test, type App } from "nsh/test";

async function restartPreparedUpdate(app: App) {
  await app.press("id:web-finish-download");
  await app.waitFor("id:updates-ready");
  await app.press("id:sidebar-updates");
  await app.waitFor("id:confirm-dialog >> text:1 running chat will be interrupted.");
  await app.press("id:confirm-cancel");
  await app.waitFor("id:confirm-dialog", { state: "gone" });
  await app.press("id:sidebar-updates");
  await app.waitFor("id:confirm-accept");
  await app.press("id:confirm-accept");
  await app.waitUntil(() => app.accessibility("id:sidebar-updates")?.label === "Restarting…");
}

test("Web shows only fleet offers and confirms daemon completion after it reconnects", async () => {
  const app = await open("./UpdatesHarness.tsx", { reducedMotion: true, platform: "web", width: 1100, height: 750, storage: { locale: "en" } });
  expect(app.shows("id:sidebar-updates")).toBe(false);
  await app.press("id:web-connect-daemon");
  await app.waitFor("id:sidebar-updates");
  expect(app.shows("id:confirm-dialog")).toBe(false);
  await app.waitFor("id:update-available-local");
  expect(app.enabled("id:environments-update-all")).toBe(true);
  expect(app.texts()).toContain("parser");
  expect(app.shows("id:env-notice")).toBe(false);
  const place = () => {
    const box = app.layout("id:web-composer-place");
    return [box?.x, box?.width, box?.height];
  };
  const resting = place();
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
  const spinner = app.layout("id:updates-button-progress");
  const button = app.layout("id:sidebar-updates");
  if (!spinner || !button) throw new Error("Missing update icon or download progress");
  expect(spinner.x + spinner.width / 2).toBe(button.x + button.width / 2);
  expect(spinner.y + spinner.height / 2).toBe(button.y + button.height / 2);
  await app.screenshot("app/shots/updates-after-icon-progress-web.png");
  await app.press("id:sidebar-updates");
  await app.waitFor("id:update-machine-local");
  expect(app.texts().some((text) => text.includes("64%"))).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("id:updates-panel", { state: "gone" });
  await restartPreparedUpdate(app);
  expect(app.shows("id:updates-button-progress")).toBe(true);
  expect(app.layout("id:sidebar-updates")).toEqual(unknown);
  await app.waitUntil(() => app.accessibility("id:env-notice")?.label === "parser, Restarting");
  expect(place()).toEqual(resting);
  await app.press("id:web-finish-restart");
  await app.waitUntil(() => app.accessibility("id:env-notice")?.label === "parser, Updated");
  expect(place()).toEqual(resting);
  await app.waitFor("id:updates-updated >> text:Updated 1 machine");
  await app.waitFor("id:env-notice", { state: "gone" });
  await app.waitFor("id:web-composer-place >> text:parser");
  await app.waitFor("id:updates-capsule", { state: "gone" });
  expect(app.shows("id:confirm-dialog")).toBe(false);
  await app.waitFor("id:sidebar-updates", { state: "gone" });
}, 60000);

test("Web shows a download, its failure and a dismissal on the machine beside the composer", async () => {
  const app = await open("./UpdatesHarness.tsx", { reducedMotion: true, platform: "web", width: 1100, height: 750, storage: { locale: "en" } });
  await app.press("id:web-connect-daemon");
  await app.waitFor("id:sidebar-updates");
  await app.press("id:sidebar-updates");
  await app.waitUntil(() => app.accessibility("id:env-notice")?.label === "parser, Updating");
  expect(app.shows("id:web-composer-place >> text:Updating")).toBe(false);
  await app.press("id:web-download-progress");
  await app.waitUntil(() => app.accessibility("id:env-notice")?.label === "parser, Updating, 64%");
  await app.press("id:web-fail-download");
  await app.waitFor("id:web-composer-place >> text:Update failed");
  await app.hover("id:env-notice");
  await app.waitFor("id:place-update-card >> id:updates-action");
  await app.press("id:place-update-card >> id:updates-dismiss");
  await app.waitFor("id:env-notice", { state: "gone" });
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
  expect(app.shows("id:updates-updated")).toBe(false);
  await app.press("id:web-finish-restart");
  await app.waitFor("id:updates-updated >> text:Updated 1 machine");
  await app.waitFor("id:updates-capsule", { state: "gone" });
}, 60000);
