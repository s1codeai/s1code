import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`a workspace accepts a new message in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1280, height: 820, storage: { locale } });
    await app.waitFor("id:composer-input", { timeout: 20000 });
    const text = locale === "en" ? "Continue in this checkout" : "在当前检出目录继续";
    await app.type("id:composer-input", text);
    await app.press("id:send");
    await app.waitFor(`text:${text}`, { timeout: 15000 });
    await app.screenshot(`app/shots/worktree-send-${locale}.png`);
    if (app.shows("id:stop")) {
      await app.press("id:stop");
      await app.waitFor("id:stop", { state: "gone" });
    }
  });
}
