import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`the thread detects and displays its GitHub pull request in ${locale}`, async () => {
    const app = await open("../App.tsx", {
      width: locale === "en" ? 1280 : 860,
      height: locale === "en" ? 800 : 760,
      platform: "macos",
      reducedMotion: true,
      storage: { locale, "details-card": "1" },
    });
    await app.waitFor("id:thread-pr-chip", { timeout: 10000 });
    await app.screenshot(`app/shots/pr-links-after-${locale}.png`);
    await app.press("id:thread-pr-chip");
    await app.waitFor("id:pr-panel");
    await app.press("id:pr-panel-options");
    await app.press("id:pr-panel-manage");
    await app.waitFor("text:Repair parser");
    await app.screenshot(`app/shots/pr-links-dialog-${locale}.png`);
    if (locale !== "en") return;
    await app.press("id:thread-pr-unlink");
    await app.waitFor("id:thread-pr-row", { state: "gone" });
    await app.waitFor("id:thread-pr-chip", { state: "gone" });
    await app.type("id:thread-pr-url", "https://github.com/s1-test/demo/pull/1");
    await app.press("id:thread-pr-link");
    await app.waitFor("text:Repair parser");
    await app.press("id:dialog-close");
    await app.waitFor("id:thread-pr-dialog", { state: "gone" });
    await app.waitFor("id:thread-pr-chip");
  }, 30000);
}
