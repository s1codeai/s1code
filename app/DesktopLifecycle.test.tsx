import { expect, open, test } from "nsh/test";
import { wide } from "./LiveTestKit";

for (const platform of ["macos", "windows", "web"] as const) {
  test(`desktop exit choices on ${platform}`, async () => {
    const locale = platform === "windows" ? "zh-CN" : "en";
    const app = await open("./App.tsx", { reducedMotion: true, platform, ...wide, storage: { locale } });
    await app.waitFor("id:nav-settings");
    await app.press("id:nav-settings");
    await app.waitFor("id:settings-nav-about");
    await app.press("id:settings-nav-about");
    await app.waitFor("id:about-copy");
    if (platform === "web") {
      expect(app.shows("id:quit-app")).toBe(false);
      expect(app.shows("id:quit-completely")).toBe(false);
      return;
    }
    await app.press("id:quit-completely");
    await app.waitFor("id:confirm-cancel");
    expect(app.quit()).toBe(false);
    await app.press("id:confirm-cancel");
    await app.waitFor("id:confirm-dialog", { state: "gone" });
    expect(app.quit()).toBe(false);
    await app.press("id:quit-app");
    await app.waitUntil(() => app.quit());
  });
}

test("complete quit requests a local stop and exits after confirmation", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "windows", ...wide, storage: {} });
  await app.waitFor("text:fix parser");
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-nav-about");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-copy");
  await app.press("id:about-copy");
  await app.waitUntil(() => app.clipboard()?.includes("  fake ready") === true);
  await app.press("id:quit-completely");
  await app.waitFor("id:confirm-accept");
  await app.press("id:confirm-accept");
  await app.waitUntil(() => app.quit());
});
