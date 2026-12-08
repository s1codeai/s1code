import { open, test } from "nsh/test";

const shots = "app/shots/connect";

for (const locale of ["en", "zh-CN"]) {
  test(`connections settings in ${locale}`, async () => {
    const app = await open("../App.tsx", { width: 1200, height: 860, storage: { locale } });
    await app.waitFor("id:sidebar", { timeout: 20000 });
    await app.press("id:nav-settings");
    for (const page of ["environment", "sharing"]) {
      await app.press(`id:settings-nav-${page}`);
      await app.waitFor(`id:settings-page-${page}`);
      await app.screenshot(`${shots}-${page}-${locale}.png`);
    }
  }, 120000);
}
