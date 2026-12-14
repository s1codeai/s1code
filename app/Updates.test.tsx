import { expect, open, test, type App } from "nsh/test";

const size = { width: 1200, height: 820 };

function expectMirroredIcons(app: App) {
  const sidebar = app.layout("id:sidebar");
  const settings = app.layout("id:nav-settings");
  const update = app.layout("id:sidebar-updates");
  if (!sidebar || !settings || !update) throw new Error("Missing sidebar controls");
  expect(update.width).toBe(settings.width);
  expect(update.height).toBe(settings.height);
  expect(update.y).toBe(settings.y);
  expect(sidebar.x + sidebar.width - update.x - update.width).toBe(settings.x - sidebar.x);
}

test("a saved stable channel still checks on startup and app updates exclude providers", async () => {
  const fixture = JSON.stringify({ stable: { version: "9.1.0" }, downloadFailure: "checksumMismatch" });
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: {
    locale: "en", prefs: JSON.stringify({ updateChannel: "stable" }), "app-updater-fixture": fixture,
  } });
  await app.waitFor("id:sidebar-updates-badge", { timeout: 20000 });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-app-update-available");
  await app.press("id:about-update-all");
  await app.waitFor("id:updates-app-plan");
  await app.waitFor("id:update-plan-providers", { timeout: 20000 });
  await app.waitFor("id:updates-confirm >> text:Update all");
  await app.press("id:updates-cancel");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  await app.waitUntil(() => app.enabled("id:about-check-updates"));
  await app.press("id:about-check-updates");
  await app.waitFor("id:updates-app-plan");
  expect(app.shows("id:update-plan-local")).toBe(false);
  await app.waitUntil(() => app.enabled("id:updates-confirm"));
  await app.press("id:updates-confirm");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  await app.waitFor("id:toast-icon-error");
  await app.waitFor("id:toast >> text:s1code: The download failed checksum verification.");
  await app.waitFor("id:updates-floating >> id:sidebar-updates");
  expect(app.shows("id:updates-retry")).toBe(false);
  await app.press("id:sidebar-updates");
  await app.waitFor("id:updates-retry");
  await app.press("id:updates-retry");
  await app.waitFor("id:updates-dialog >> text:Retry failed updates");
  await app.waitFor("id:updates-app-plan");
  expect(app.shows("id:update-plan-local")).toBe(false);
  await app.press("id:updates-cancel");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  await app.press("id:settings-nav-providers");
  await app.waitFor("id:update-agent-start-fake");
}, 45000);

test("a failed update keeps its sidebar button clear of the error toast", async () => {
  const fixture = JSON.stringify({ stable: { version: "9.1.0" }, downloadFailure: "checksumMismatch" });
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 740, height: 720, storage: {
    locale: "en", "sidebar.width": "300", "app-updater-fixture": fixture,
  } });
  await app.waitFor("id:sidebar-updates-badge");
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-app-update-available");
  await app.press("id:about-check-updates");
  await app.waitFor("id:updates-app-plan");
  await app.waitUntil(() => app.enabled("id:updates-confirm"));
  await app.press("id:updates-confirm");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  await app.waitFor("id:toast-icon-error");
  await app.press("id:settings-back");
  await app.waitFor("id:sidebar >> id:sidebar-updates");
  const toast = app.layout("id:toast")!;
  const button = app.layout("id:sidebar-updates")!;
  expect(toast.y + toast.height <= button.y || toast.x >= button.x + button.width).toBe(true);
  await app.press("id:sidebar-updates");
  await app.waitFor("id:updates-retry");
  await app.waitFor("id:toast", { state: "gone" });
});

test("fleet update entry points install an outdated Fake CLI and recheck the plan", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: { locale: "en" } });
  await app.waitFor("id:sidebar-updates-badge", { timeout: 20000 });
  expectMirroredIcons(app);
  expect(app.accessibility("id:sidebar-updates")?.label).toBe("Update providers");
  expect(app.shows("id:sidebar-updates >> text:Update providers")).toBe(false);
  await app.press("id:sidebar-updates");
  await app.waitFor("id:update-plan-local");
  expect(app.texts()).toContain("Update everything");
  expect(app.texts()).toContain("Fake Agent");
  await app.waitFor("id:update-plan-providers >> text:1.0.0 → 1.1.0");
  expect(app.shows("id:update-plan-system")).toBe(false);
  expect(app.shows("id:updates-app-plan")).toBe(false);
  await app.waitUntil(() => app.enabled("id:updates-confirm"));
  expect(app.shows("id:updates-dismiss-notice")).toBe(true);
  expect(app.shows("id:composer-update-status")).toBe(false);
  await app.press("id:updates-cancel");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  expect(app.shows("id:sidebar-updates")).toBe(true);

  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-check-updates");
  expect(app.texts()).toContain("Channel switching is available in the installed desktop app.");
  await app.press("id:about-check-updates");
  await app.waitFor("id:update-plan-local");
  await app.press("id:updates-cancel");
  await app.waitFor("id:updates-dialog", { state: "gone" });

  await app.press("id:settings-nav-providers");
  await app.waitFor("id:update-agent-local-fake");
  expect(app.texts()).toContain("Update available: 1.0.0 → 1.1.0");
  await app.press("id:agents-update-all");
  await app.waitFor("id:update-plan-local");
  expect(app.shows("id:updates-dismiss-notice")).toBe(false);
  await app.press("id:updates-cancel");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  await app.press("id:settings-back");
  await app.waitFor("id:settings", { state: "gone" });

  await app.press("id:sidebar-updates");
  await app.waitFor("id:updates-dismiss-notice");
  await app.press("id:updates-dismiss-notice");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  await app.waitFor("id:sidebar-updates", { state: "gone" });
  const dismissed = app.storage()["update-notice-dismissals"] ?? "";
  expect(dismissed).toContain("1.1.0");

  const reopened = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: app.storage() });
  await reopened.waitFor("id:nav-settings");
  await reopened.keyboard.press("mod+k");
  await reopened.waitFor("id:search-dialog");
  await reopened.type("id:search-command", "Update everything");
  await reopened.waitFor("id:search-dialog >> text:Update everything", { timeout: 20000 });
  await reopened.keyboard.press("enter");
  await reopened.waitFor("id:update-plan-local");
  expect(reopened.shows("id:updates-dismiss-notice")).toBe(false);
  await reopened.press("id:updates-cancel");
  await reopened.waitFor("id:updates-dialog", { state: "gone" });
  expect(reopened.shows("id:sidebar-updates")).toBe(false);

  const newer = await open("./App.tsx", { reducedMotion: true, platform: "macos",
    ...size,
    storage: { locale: "en", "update-notice-dismissals": dismissed.replace("1.1.0", "1.0.9") },
  });
  await newer.waitFor("id:sidebar-updates-badge", { timeout: 20000 });

  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "Update everything");
  await app.waitFor("id:search-dialog >> text:Update everything");
  await app.keyboard.press("enter");
  await app.waitFor("id:update-plan-local");
  await app.waitUntil(() => app.enabled("id:updates-confirm"));
  await app.press("id:updates-confirm");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  await app.waitFor("text:Updated 1 provider.", { timeout: 20000 });
  await app.waitFor("id:updates-capsule", { state: "gone" });

  await app.press("id:nav-search");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "Check for updates");
  await app.keyboard.press("enter");
  await app.waitFor("id:updates-current");
  expect(app.enabled("id:updates-confirm")).toBe(false);
}, 45000);

for (const platform of ["macos", "windows"] as const) {
  test(`about switches channels, shows release notes and defers app restart on ${platform}`, async () => {
    await deferNightlyRestart(platform);
  }, 45000);
}

async function deferNightlyRestart(platform: "macos" | "windows") {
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

  await app.press("id:about-check-updates");
  await app.waitFor("id:updates-app-plan");
  await app.press("id:updates-release-notes-toggle");
  await app.waitFor("id:updates-release-notes");
  expect(app.texts().join("\n")).toContain("Delta patches enabled");
  await app.waitUntil(() => app.enabled("id:updates-confirm"));
  await app.press("id:updates-confirm");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  await app.waitFor("id:updates-floating >> id:sidebar-updates");
  expect(app.shows("id:updates-later")).toBe(false);
  await app.press("id:sidebar-updates");
  await app.waitFor("id:updates-later");
  await app.press("id:updates-later");
  await app.waitFor("text:Restart postponed. You can resume from Updates.");
  await app.waitFor("id:updates-capsule", { state: "gone" });
}

test("about keeps one status line when the nightly check fails", async () => {
  const fixture = JSON.stringify({ canSwitchChannel: true, stable: null, nightly: null, checkFailure: { nightly: "releaseNotFound" } });
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 820, storage: { locale: "en", "app-updater-fixture": fixture } });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-update-channel");
  await app.waitFor("text:You're on the latest version");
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
  await app.waitFor("text:You're on the latest version");
  expect(app.shows("id:about-app-update-failure")).toBe(false);
}, 45000);

test("package builds are distinct from app releases and manual downloads cannot be installed", async () => {
  const fixture = JSON.stringify({ stable: { kind: "package", version: "9.2.0", build: 42 } });
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 400, height: 760, storage: {
    locale: "zh-CN", "app-updater-fixture": fixture,
  } });
  await app.press("id:open-drawer");
  await app.waitFor("id:sidebar-updates");
  expectMirroredIcons(app);
  await app.press("id:sidebar-updates");
  await app.waitFor("id:updates-app-plan >> text:界面热更新");
  expect(app.texts().some((text) => text.includes("9.2.0（构建 42）"))).toBe(true);
  await app.waitFor("id:updates-dismiss-notice");
  await app.press("id:updates-dismiss-notice");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  expect(app.storage()["update-notice-dismissals"]).toContain("42");
  const manual = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...size, storage: {
    locale: "en", "app-updater-fixture": JSON.stringify({ stable: { version: "9.2.0", url: "https://example.com", canInstall: false } }),
  } });
  await manual.waitFor("id:sidebar-updates-badge");
  await manual.press("id:nav-settings");
  await manual.press("id:settings-nav-about");
  await manual.waitFor("id:about-app-update-available");
  await manual.press("id:about-check-updates");
  await manual.waitFor("id:updates-download-manual");
  await manual.waitFor("id:updates-checking", { state: "gone" });
  expect(manual.enabled("id:updates-confirm")).toBe(false);
}, 45000);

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
    locale: "en", "app-upgrade-target": JSON.stringify({ version, partial: true }),
  } });
  await app.waitFor("id:toast >> text:Some updates failed");
  expect(app.texts()).toContain(`Updated s1code to ${version}.`);
  expect(app.storage()["app-upgrade-target"]).toBe("");
}, 30000);
