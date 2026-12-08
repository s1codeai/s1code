import { expect, open, test } from "nsh/test";

test("fleet update entry points install an outdated Fake CLI and recheck the plan", async () => {
  const app = await open("./App.tsx", { width: 1200, height: 820, storage: { locale: "en" } });
  await app.waitFor("id:sidebar-updates", { timeout: 20000 });
  await app.press("id:sidebar-updates");
  await app.waitFor("id:update-plan-local");
  expect(app.texts()).toContain("Update everything");
  expect(app.texts()).toContain("Fake Agent");
  expect(app.enabled("id:updates-confirm")).toBe(true);
  expect(app.shows("id:composer-update-status")).toBe(false);
  await app.press("id:updates-cancel");
  await app.waitFor("id:updates-dialog", { state: "gone" });

  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-check-updates");
  expect(app.texts()).toContain("Channel selection will be available with app updates.");
  await app.press("id:about-check-updates");
  await app.waitFor("id:update-plan-local");
  await app.press("id:updates-cancel");
  await app.waitFor("id:updates-dialog", { state: "gone" });

  await app.press("id:settings-nav-providers");
  await app.waitFor("id:update-agent-local-fake");
  expect(app.texts()).toContain("Update available: 1.0.0 → 1.1.0");
  await app.press("id:agents-update-all");
  await app.waitFor("id:update-plan-local");
  await app.press("id:updates-cancel");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  await app.press("id:settings-back");
  await app.waitFor("id:settings", { state: "gone" });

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
