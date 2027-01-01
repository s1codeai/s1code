import { open, test } from "nsh/test";

const hints = {
  en: { mixed: "id:thread-hint-links >> text:#18", dirty: "id:hint-text >> text:3 files", working: "id:hint-text >> text:Working · 12m" },
  "zh-CN": { mixed: "id:thread-hint-links >> text:#18", dirty: "id:hint-text >> text:3 个文件", working: "id:hint-text >> text:进行中 · 12 分钟" },
};

for (const locale of ["en", "zh-CN"] as const) {
  test(`a sidebar row ends with one mark or the time in ${locale}`, async () => {
    const app = await open("./SidebarMarksFixture.tsx", { width: 900, height: 760, platform: "macos", reducedMotion: true, storage: { locale, theme: locale === "en" ? "light" : "dark" } });
    await app.waitFor("id:thread-closed");
    await app.screenshot(`app/shots/sidebar-marks-after-${locale}.png`);
    for (const [id, selector] of Object.entries(hints[locale])) {
      await app.hover(`id:thread-${id}`);
      await app.waitFor(selector);
      await app.screenshot(`app/shots/sidebar-marks-after-${locale}-hover-${id}.png`);
    }
  });
}
