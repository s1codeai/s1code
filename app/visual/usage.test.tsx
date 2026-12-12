import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`Usage with one machine in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, width: 1100, height: 900, storage: { locale } });
    await app.waitFor("id:nav-settings", { timeout: 20000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-usage");
    await app.waitFor("id:usage-total", { timeout: 10000 });
    expect(app.shows("id:usage-machine-filter")).toBe(false);
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`app/shots/usage-after-${locale}-${theme}.png`);
    }
    await app.hover("id:usage-calendar-grid");
    await app.waitFor("id:usage-chart-reading");
    await app.screenshot(`app/shots/usage-reading-${locale}.png`);
  }, 60000);
}
