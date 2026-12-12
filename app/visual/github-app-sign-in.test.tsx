import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`GitHub App device sign-in and cancellation in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: { locale } });
    await app.waitFor("id:sidebar", { timeout: 20000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-source-control");
    await app.press("id:settings-source-control-github");
    await app.waitFor("id:github-app-sign-in");
    await app.screenshot(`app/shots/github-app-home-${locale}.png`);
    await app.press("id:github-app-sign-in");
    await app.waitFor("id:github-app-device-prompt");
    await app.waitFor("id:github-app-device-code");
    expect(app.shows("label:TEST-4321")).toBe(true);
    expect(app.texts().includes("s1-private-device-code")).toBe(false);
    await app.scroll("id:settings-page-scroll", 200);
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`app/shots/github-app-device-${locale}-${theme}.png`);
    }
    await app.press("id:github-app-cancel");
    await app.waitFor("id:github-app-sign-in");
    await app.waitFor("id:github-app-device-code", { state: "gone" });
  }, 30000);
}
