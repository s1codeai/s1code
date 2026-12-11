import { expect, open, test } from "nsh/test";

const size = { width: 1200, height: 820 };

test("fleet update entry points install an outdated Fake CLI and recheck the plan", async () => {
  const app = await open("./App.tsx", { ...size, storage: { locale: "en" } });
  await app.waitFor("id:sidebar-updates-badge", { timeout: 20000 });
  await app.press("id:sidebar-updates");
  await app.waitFor("id:update-plan-local");
  expect(app.texts()).toContain("Update everything");
  expect(app.texts()).toContain("Fake Agent");
  expect(app.enabled("id:updates-confirm")).toBe(true);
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
  await app.press("id:updates-dismiss-notice");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  await app.waitFor("id:sidebar-updates", { state: "gone" });
  const dismissed = app.storage()["update-notice-dismissals"] ?? "";
  expect(dismissed).toContain("1.1.0");

  const reopened = await open("./App.tsx", { ...size, storage: app.storage() });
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

  const newer = await open("./App.tsx", {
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
  await app.press("id:updates-confirm");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  await app.waitFor("text:Updated 1 agent.", { timeout: 20000 });
  await app.waitFor("id:updates-capsule", { state: "gone" });

  await app.press("id:nav-search");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "Check for updates");
  await app.keyboard.press("enter");
  await app.waitFor("id:updates-current");
  expect(app.enabled("id:updates-confirm")).toBe(false);
}, 45000);

test("about page switches update channels, shows localized release notes, and supports deferring app restart", async () => {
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
  const app = await open("./App.tsx", {
    ...size,
    storage: { locale: "en", "app-updater-fixture": fixture },
  });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-update-channel");
  expect(app.enabled("id:about-update-channel")).toBe(true);
  await app.press("id:about-update-channel");
  await app.press("id:about-update-channel-nightly");
  await app.waitFor("id:about-app-update-available");
  expect(app.texts()).toContain("Update available: 0.1.1 → 0.2.0-nightly.20261210.1");
  await app.press("id:about-release-notes-toggle");
  await app.waitFor("id:about-release-notes");
  expect(app.texts().join("\n")).toContain("Delta patches enabled");

  await app.press("id:about-check-updates");
  await app.waitFor("id:updates-app-plan");
  await app.press("id:updates-release-notes-toggle");
  await app.waitFor("id:updates-release-notes");
  expect(app.enabled("id:updates-confirm")).toBe(true);
  await app.press("id:updates-confirm");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  await app.press("id:settings-back");
  await app.waitFor("id:updates-inline-later");
  await app.press("id:updates-inline-later");
  await app.waitFor("id:updates-capsule", { state: "gone" });
}, 45000);
