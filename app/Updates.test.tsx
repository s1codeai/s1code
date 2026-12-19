import { expect, open, test, type App } from "nsh/test";

const size = { width: 1200, height: 820 };

const centreX = (layout: { x: number; width: number }) => layout.x + layout.width / 2;
const centreY = (layout: { y: number; height: number }) => layout.y + layout.height / 2;

function expectOnTrailingColumn(app: App, target: string) {
  const column = app.layout("id:nav-add-project");
  const settings = app.layout("id:nav-settings");
  const item = app.layout(target);
  if (!column || !settings || !item) throw new Error("Missing sidebar controls");
  expect(centreX(item)).toBe(centreX(column));
  expect(centreY(item)).toBe(centreY(settings));
}

function expectAlignedIcons(app: App) {
  const settings = app.layout("id:nav-settings");
  const update = app.layout("id:sidebar-updates");
  if (!settings || !update) throw new Error("Missing sidebar controls");
  expect(update.width).toBe(settings.width);
  expect(update.height).toBe(settings.height);
  expect(update.y).toBe(settings.y);
  expectOnTrailingColumn(app, "id:updates-button-mark");
}

async function showSidebarDetails(app: App, touch = false) {
  if (touch) await app.press("id:sidebar-updates");
  else await app.hover("id:sidebar-updates");
  await app.waitFor("id:updates-card");
}

async function startFromAbout(app: App) {
  await app.waitFor("id:about-check-updates >> text:Update all");
  await app.press("id:about-check-updates");
  expect(app.shows("id:updates-notice-popover")).toBe(false);
  expect(app.shows("id:confirm-dialog")).toBe(false);
}

test("sidebar details and About share an offer, even after dismissing a notice", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: { locale: "en" } });
  await app.waitFor("id:sidebar-updates", { timeout: 20000 });
  expectAlignedIcons(app);
  expect(app.accessibility("id:sidebar-updates")?.label).toBe("Update all");
  expect(app.shows("id:sidebar-updates >> text:Update all")).toBe(false);
  await showSidebarDetails(app);
  await app.waitFor("id:updates-notice-popover >> text:Fake Agent");
  await app.waitFor("id:updates-notice-popover >> text:1.0.0 → 1.1.0");
  expect(app.shows("id:confirm-dialog")).toBe(false);
  expect(app.shows("id:env-notice")).toBe(false);
  await app.keyboard.press("escape");
  await app.waitFor("id:updates-notice-popover", { state: "gone" });

  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-app >> text:Updates available: Fake Agent 1.1.0");
  expect(app.shows("id:about-app-update-available")).toBe(true);
  await app.waitFor("id:about-check-updates >> text:Update all");
  expect(app.texts()).toContain("Channel switching is available in the installed desktop app.");
  await app.press("id:settings-nav-providers");
  await app.waitFor("id:update-agent-local-fake");
  expect(app.texts()).toContain("Update available: 1.0.0 → 1.1.0");
  await app.press("id:settings-back");
  await app.waitFor("id:settings", { state: "gone" });

  await showSidebarDetails(app);
  await app.waitFor("id:updates-dismiss-notice");
  await app.press("id:updates-dismiss-notice");
  await app.waitFor("id:sidebar-updates", { state: "gone" });
  const dismissed = app.storage()["update-notice-dismissals"] ?? "";
  expect(dismissed).toContain("1.1.0");

  const reopened = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: app.storage() });
  await reopened.waitFor("id:nav-settings");
  await reopened.keyboard.press("mod+k");
  await reopened.waitFor("id:search-dialog");
  await reopened.type("id:search-command", "Update all");
  await reopened.waitFor("id:search-dialog >> text:Update all", { timeout: 20000 });
  expect(reopened.shows("id:sidebar-updates")).toBe(false);

  const newer = await open("./App.tsx", { reducedMotion: true, platform: "macos",
    ...size,
    storage: { locale: "en", "update-notice-dismissals": dismissed.replace("1.1.0", "1.0.9") },
  });
  await newer.waitFor("id:sidebar-updates", { timeout: 20000 });

  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-check-updates >> text:Update all");
  await startFromAbout(app);
  await app.waitFor("id:updates-updated >> text:Updated 1 provider", { timeout: 20000 });
  expect(app.shows("id:updates-whats-new")).toBe(false);
  expect(app.shows("id:toast")).toBe(false);
  await app.press("id:updates-updated-dismiss");
  await app.waitFor("id:updates-updated", { state: "gone" });
  await app.press("id:settings-nav-providers");
  await app.waitFor("id:provider-row-fake");
  expect(app.shows("id:settings-agent-updates-group")).toBe(false);
  await app.press("id:provider-row-fake");
  await app.waitFor("id:provider-detail-fake");
  expect(app.shows("id:settings-agent-updates-group")).toBe(false);
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-check-updates >> text:Check for updates");
  await app.press("id:about-check-updates");
  await app.waitFor("id:updates-notice-popover >> text:Nothing to update.");
  expect(app.shows("id:confirm-dialog")).toBe(false);
  await app.keyboard.press("escape");
  await app.waitFor("id:updates-notice-popover", { state: "gone" });
  await app.press("id:settings-back");
  await app.waitFor("id:settings", { state: "gone" });

  await app.press("id:nav-search");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "Check for updates");
  await app.keyboard.press("enter");
  await app.waitFor("id:about-app");
  expect(app.shows("id:confirm-dialog")).toBe(false);
}, 60000);

test("about updates everything in place and retries a failed download from the sidebar", async () => {
  const fixture = JSON.stringify({ stable: { version: "9.1.0" }, downloadFailure: "checksumMismatch" });
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: {
    locale: "en", prefs: JSON.stringify({ updateChannel: "stable" }), "app-updater-fixture": fixture,
  } });
  await app.waitFor("id:sidebar-updates", { timeout: 20000 });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-providers");
  await app.waitFor("id:provider-row-fake");
  const hadProviderUpdate = app.shows("id:update-agent-local-fake");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-app-update-available");
  await startFromAbout(app);
  await app.waitFor("id:toast >> text:s1code: The download failed checksum verification.");
  await app.waitFor("id:about-app >> id:updates-run-line");
  await app.waitFor("id:about-check-updates >> text:Retry");
  expect(app.shows("id:updates-floating")).toBe(false);
  await app.press("id:settings-back");
  await app.waitFor("id:sidebar >> id:sidebar-updates");
  expect(app.accessibility("id:sidebar-updates")?.label).toBe("Retry");
  expectAlignedIcons(app);
  await app.press("id:sidebar-updates");
  await app.waitFor("id:nav-settings");
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-nav-providers");
  await app.waitFor("id:toast >> text:s1code: The download failed checksum verification.");
  await app.press("id:settings-nav-providers");
  await app.waitFor("id:provider-row-fake");
  expect(app.shows("id:update-agent-local-fake")).toBe(hadProviderUpdate);
}, 45000);

test("a failed update keeps its sidebar button clear of the error toast", async () => {
  const fixture = JSON.stringify({ stable: { version: "9.1.0" }, downloadFailure: "checksumMismatch" });
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 740, height: 720, storage: {
    locale: "en", "sidebar.width": "300", "app-updater-fixture": fixture,
  } });
  await app.waitFor("id:sidebar-updates");
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-app-update-available");
  await startFromAbout(app);
  await app.waitFor("id:toast-icon-error");
  await app.press("id:settings-back");
  await app.waitFor("id:sidebar >> id:sidebar-updates");
  const toast = app.layout("id:toast")!;
  const button = app.layout("id:sidebar-updates")!;
  expect(toast.y + toast.height <= button.y || toast.x >= button.x + button.width).toBe(true);
  await showSidebarDetails(app);
  await app.waitFor("id:updates-retry");
  await app.waitFor("id:toast", { state: "gone" });
});

for (const platform of ["macos", "windows"] as const) {
  test(`about switches channels, shows release notes and waits for a manual app restart on ${platform}`, async () => {
    await manualNightlyRestart(platform);
  }, 45000);
}

async function manualNightlyRestart(platform: "macos" | "windows") {
  const fixture = JSON.stringify({
    canSwitchChannel: true,
    stable: null,
    nightly: {
      version: "0.2.0-nightly.20261210.1",
      notesByLocale: {
        en: "### Nightly highlights\n\n- Delta patches enabled",
        "zh-CN": "### 每日构建亮点\n\n- 支持增量补丁",
      },
      canInstall: true,
    },
    downloadPercent: 60,
  });
  const app = await open("./App.tsx", { reducedMotion: true, platform,
    ...size,
    storage: { locale: "en", "app-updater-fixture": fixture },
  });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-update-channel");
  await app.waitUntil(() => app.enabled("id:about-update-channel"));
  await app.press("id:about-update-channel");
  await app.press("id:about-update-channel-nightly");
  await app.waitFor("id:about-app-update-available");
  expect(app.texts().some((text) => /^Update available: \d+\.\d+\.\d+ → 0\.2\.0-nightly\.20261210\.1$/.test(text))).toBe(true);

  await app.press("id:settings-back");
  await app.waitFor("id:settings", { state: "gone" });
  await showSidebarDetails(app);
  await app.waitFor("id:updates-highlights >> text:Delta patches enabled");
  expect(app.shows("id:updates-release-notes")).toBe(false);
  await app.press("id:updates-notice-notes");
  await app.waitFor("id:whats-new-dialog >> id:updates-release-notes");
  await app.waitFor("id:whats-new-dialog >> text:0.2.0-nightly.20261210.1");
  await app.waitFor("id:updates-card", { state: "gone" });
  await app.press("id:dialog-close");
  await app.waitFor("id:whats-new-dialog", { state: "gone" });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await startFromAbout(app);
  await app.waitFor("id:about-check-updates >> text:Restart and update");
  await app.waitFor("id:about-app >> text:Ready to restart");
  expect(app.shows("id:updates-floating")).toBe(false);
  await app.press("id:settings-back");
  await app.waitFor("id:updates-ready");
  expect(app.accessibility("id:sidebar-updates")?.label).toBe("Restart and update");
  await app.press("id:sidebar-updates");
  await app.waitFor("id:sidebar >> id:updates-updated");
  expect(app.shows("id:confirm-dialog")).toBe(false);
  expect(app.shows("id:toast")).toBe(false);
  await app.waitFor("id:updates-capsule", { state: "gone" });
  expect(app.shows("id:sidebar-updates")).toBe(false);
  expect(app.layout("id:updates-updated")!.height).toBe(app.layout("id:nav-settings")!.height);
  expectOnTrailingColumn(app, "id:updates-updated-dismiss");
  await app.press("id:updates-whats-new");
  await app.waitFor("id:whats-new-dialog >> text:Delta patches enabled");
  await app.waitFor("id:whats-new-dialog >> text:0.2.0-nightly.20261210.1");
  await app.waitFor("id:updates-updated", { state: "gone" });
  await app.press("id:dialog-close");
  await app.waitFor("id:whats-new-dialog", { state: "gone" });
  await app.waitFor("id:sidebar-updates");
}

test("about shows download progress as a ring beside the percent on the same line", async () => {
  const fixture = JSON.stringify({ stable: { version: "9.1.0" }, downloadPercent: 42, holdDownload: true });
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: {
    locale: "en", "app-updater-fixture": fixture,
  } });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-app-update-available");
  const row = app.layout("id:about-app")!;
  await startFromAbout(app);
  await app.waitFor("id:about-app >> id:status-progress-ring");
  expect(app.texts()).toContain("Downloading… · 42%");
  expect(app.enabled("id:about-check-updates")).toBe(false);
  expect(app.layout("id:about-app")!.height).toBe(row.height);
  const text = app.layout("id:about-app >> text:Downloading… · 42%")!;
  const ring = app.layout("id:about-app >> id:status-progress-ring")!;
  expect(ring.x).toBeGreaterThanOrEqual(text.x + text.width);
  expect(Math.abs(ring.y + ring.height / 2 - (text.y + text.height / 2))).toBeLessThanOrEqual(2);
}, 45000);

test("the sidebar update button keeps its size and centers its spinner while downloading", async () => {
  const fixture = JSON.stringify({ stable: { version: "9.1.0" }, downloadPercent: 42, holdDownload: true });
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: {
    locale: "en", "app-updater-fixture": fixture,
  } });
  await app.waitFor("id:sidebar-updates", { timeout: 20000 });
  const rest = app.layout("id:sidebar-updates");
  await app.press("id:sidebar-updates");
  await app.waitUntil(() => app.accessibility("id:sidebar-updates")?.label?.includes("42%") === true);
  await app.waitFor("id:updates-button-progress");
  expect(app.layout("id:sidebar-updates")).toEqual(rest);
  expectAlignedIcons(app);
  expect(app.shows("id:sidebar-updates >> text:42%")).toBe(false);
  const button = app.layout("id:sidebar-updates")!;
  for (const part of [app.layout("id:updates-button-mark")!, app.layout("id:updates-button-progress")!]) {
    expect(part.x + part.width / 2).toBe(button.x + button.width / 2);
    expect(part.y + part.height / 2).toBe(button.y + button.height / 2);
  }
}, 45000);

test("about keeps one status line when the nightly check fails", async () => {
  const fixture = JSON.stringify({ canSwitchChannel: true, stable: null, nightly: null, checkFailure: { nightly: "releaseNotFound" } });
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 820, storage: { locale: "en", "app-updater-fixture": fixture } });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-update-channel");
  await app.waitUntil(() => app.texts().some((text) => text.startsWith("You're on the latest version")));
  const hero = app.layout("id:about-app")!;
  const channel = app.layout("id:about-update-channel")!;
  expect(app.shows("id:settings-scope")).toBe(false);
  await app.press("id:about-update-channel");
  await app.press("id:about-update-channel-nightly");
  await app.waitFor("id:about-app >> text:Could not check app updates. The release could not be found.");
  expect(app.shows("id:about-app-update-failure")).toBe(true);
  expect(app.layout("id:about-app")!.height).toBe(hero.height);
  expect(app.layout("id:about-update-channel")!.y).toBe(channel.y);
  await app.press("id:about-update-channel");
  await app.press("id:about-update-channel-stable");
  await app.waitUntil(() => app.texts().some((text) => text.startsWith("You're on the latest version")));
  expect(app.shows("id:about-app-update-failure")).toBe(false);
}, 45000);

test("package builds are distinct from app releases and manual downloads cannot be installed", async () => {
  const fixture = JSON.stringify({ stable: { kind: "package", version: "9.2.0", build: 42 } });
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 400, height: 760, storage: {
    locale: "zh-CN", "app-updater-fixture": fixture,
  } });
  await app.press("id:open-drawer");
  await app.waitFor("id:sidebar-updates");
  expectAlignedIcons(app);
  await showSidebarDetails(app, true);
  await app.waitFor("id:updates-notice-popover");
  expect(app.texts().some((text) => text.includes("界面热更新"))).toBe(true);
  expect(app.texts().some((text) => text.includes("9.2.0（构建 42）"))).toBe(true);
  await app.press("id:updates-dismiss-notice");
  await app.waitFor("id:updates-notice-popover", { state: "gone" });
  expect(app.storage()["update-notice-dismissals"]).toContain("42");
  const manual = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: {
    locale: "en", "app-updater-fixture": JSON.stringify({ stable: { version: "9.2.0", url: "https://example.com", canInstall: false } }),
  } });
  await manual.waitFor("id:sidebar-updates");
  await manual.press("id:nav-settings");
  await manual.press("id:settings-nav-about");
  await manual.waitFor("id:about-app-update-available");
  await manual.press("id:about-update-details");
  await manual.waitFor("id:updates-download-manual");
  await manual.waitFor("id:updates-notice-popover >> id:updates-notice-start");
  expect(manual.shows("id:confirm-dialog")).toBe(false);
  expect(manual.enabled("id:updates-notice-start")).toBe(false);
}, 45000);

test("update results are announced once and not replayed when the window reopens", async () => {
  const fixture = JSON.stringify({ stable: { version: "9.1.0" }, downloadFailure: "checksumMismatch" });
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: {
    locale: "en", "app-upgrade-target": "99.9.9", "app-updater-fixture": fixture,
  } });
  await app.waitFor("id:toast >> text:s1code restarted without the expected update.");
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-app-update-available");
  await startFromAbout(app);
  await app.waitFor("id:toast >> text:s1code: The download failed checksum verification.");
  await app.waitFor("id:toast", { state: "gone", timeout: 20000 });
  await app.window("main").pressClose();
  expect(app.windowIds()).toEqual([]);
  await app.reopen();
  await app.waitFor("id:about-app");
  expect(app.shows("id:toast")).toBe(false);
}, 60000);

test("the app verifies a restart before reporting success and does not repeat the notice", async () => {
  const first = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: {
    locale: "en", "app-upgrade-target": "99.9.9",
  } });
  await first.waitFor("id:toast >> text:s1code restarted without the expected update.");
  await first.press("id:nav-settings");
  await first.press("id:settings-nav-about");
  await first.waitFor("id:about-version");
  const version = first.texts().find((text) => /^\d+\.\d+\.\d+/.test(text));
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: {
    locale: "en", "app-upgrade-target": JSON.stringify({ version, at: Date.now(), failures: ["Build box: The download failed."] }),
  } });
  await app.waitFor("id:toast >> text:Some updates failed");
  await app.waitFor("id:toast >> text:Build box: The download failed.");
  await app.waitFor(`id:sidebar >> id:updates-updated >> text:Updated to ${version}`);
  expect(app.shows("id:updates-whats-new")).toBe(false);
  expect(app.storage()["app-upgrade-target"]).toBe("");
  const noted = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: {
    locale: "en", "app-upgrade-target": JSON.stringify({ version, at: Date.now(), failures: [], notes: "- Faster restarts" }),
  } });
  await noted.waitFor("id:sidebar >> id:updates-updated");
  expect(noted.shows("id:toast")).toBe(false);
  await noted.press("id:nav-settings");
  await noted.waitFor(`id:updates-updated >> text:Updated to ${version}`);
  await noted.press("id:updates-whats-new");
  await noted.waitFor("id:whats-new-dialog >> text:Faster restarts");
  await noted.press("id:dialog-close");
  await noted.waitFor("id:whats-new-dialog", { state: "gone" });
  expect(noted.shows("id:updates-updated")).toBe(false);
  const stale = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: {
    locale: "en", "app-upgrade-target": JSON.stringify({ version, at: Date.now() - 11 * 60_000, failures: [] }),
  } });
  await stale.waitUntil(() => stale.storage()["app-upgrade-target"] === "");
  await stale.waitFor("id:nav-settings");
  expect(stale.shows("id:toast")).toBe(false);
  expect(stale.shows("id:updates-updated")).toBe(false);
}, 30000);
