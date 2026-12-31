import { open, test } from "nsh/test";
import { appReady } from "../LiveTestKit";

const shots = "app/shots/connect";

for (const locale of ["en", "zh-CN"]) {
  test(`connections settings in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: { locale } });
    await appReady(app);
    await app.press("id:nav-settings");
    for (const page of ["environment", "sharing"]) {
      await app.press(`id:settings-nav-${page}`);
      await app.waitFor(`id:settings-page-${page}`);
      await app.screenshot(`${shots}-${page}-${locale}.png`);
    }
    await app.press("id:settings-nav-about");
    await app.press("id:about-open-welcome");
    await app.waitFor("id:welcome");
    await app.waitFor("id:welcome-skip");
    await app.screenshot(`${shots}-welcome-${locale}.png`);
  }, 120000);
}
