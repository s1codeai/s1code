import { expect, open, test } from "nsh/test";

test("Web shows only fleet offers and confirms daemon completion after a fresh handshake", async () => {
  const app = await open("./UpdatesHarness.tsx", { reducedMotion: true, width: 1100, height: 750, storage: { locale: "en" } });
  expect(app.shows("id:sidebar-updates")).toBe(false);
  await app.press("id:web-connect-daemon");
  await app.waitFor("id:sidebar-updates");
  await app.waitFor("id:updates-version-skew");
  await app.waitFor("id:update-available-local");
  expect(app.enabled("id:update-machine-local")).toBe(true);
  await app.press("id:updates-dismiss-skew");
  await app.waitFor("id:updates-version-skew", { state: "gone" });
  expect(app.shows("id:web-composer-update")).toBe(false);
  await app.press("id:sidebar-updates");
  await app.waitFor("id:update-plan-local >> text:0.0.9 → 0.2.0");
  await app.waitFor("id:update-plan-running-local >> text:1");
  await app.waitFor("id:updates-interruption >> text:1 running thread will be interrupted.");
  await app.press("id:updates-confirm");
  await app.waitFor("id:updates-dialog", { state: "gone" });
  await app.waitFor("id:web-composer-update");
  expect(app.texts()).toContain("This Mac · Restarting…");
  await app.press("id:web-finish-restart");
  await app.waitFor("text:Updated 1 environment.");
  await app.waitFor("id:web-composer-update", { state: "gone" });
  await app.waitFor("id:updates-capsule", { state: "gone" });
  expect(app.shows("id:updates-version-skew")).toBe(false);
  expect(app.shows("id:sidebar-updates")).toBe(false);
}, 60000);
