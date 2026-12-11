import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`find the background Git fetch setting in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true,
      platform: "macos", width: 1200, height: 860, storage: { locale },
    });
    await app.waitFor("id:nav-search");
    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog");
    const label = locale === "en" ? "Git fetch interval" : "Git 获取间隔";
    await app.type("id:search-command", label);
    await app.press(`id:search-dialog >> text:${label}`);
    const field = "id:setting-git-fetch-interval";
    await app.waitFor(field);
    await app.waitUntil(() => app.value(field) === "30");
    await app.scroll("id:settings-page-scroll", 540);
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`app/shots/git-fetch-after-${locale}-${theme}.png`);
    }
  });
}
