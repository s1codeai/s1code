import { expect, open, test } from "nsh/test";

const unmarked = ["plain", "clean", "dirty", "ahead", "setup", "problem", "closed"];
const marked = ["open", "draft", "pending", "open-many", "mixed", "merged", "merged-many", "merged-closed"];
const hints = {
  en: { mixed: "id:thread-hint-links >> text:#18", dirty: "id:hint-text >> text:3 files" },
  "zh-CN": { mixed: "id:thread-hint-links >> text:#18", dirty: "id:hint-text >> text:3 个文件" },
};

for (const locale of ["en", "zh-CN"] as const) {
  test(`sidebar rows mark only pull requests in ${locale}`, async () => {
    const app = await open("./SidebarMarksFixture.tsx", { width: 900, height: 480, platform: "macos", reducedMotion: true, storage: { locale, theme: locale === "en" ? "light" : "dark" } });
    await app.waitFor("id:thread-closed");
    for (const id of unmarked) expect(app.layout(`id:thread-pull-requests-${id}`)).toBeNull();
    for (const id of marked) {
      await app.waitFor(`id:thread-pull-requests-${id}`);
      expect(app.layout(`id:thread-pull-requests-${id}`)!.width).toBeLessThanOrEqual(24);
      expect(app.count(`id:thread-pull-requests-${id} >> text:+`)).toBe(0);
    }
    await app.screenshot(`app/shots/sidebar-marks-after-${locale}.png`);
    for (const [id, selector] of Object.entries(hints[locale])) {
      await app.hover(`id:thread-${id}`);
      await app.waitFor(selector);
      await app.screenshot(`app/shots/sidebar-marks-after-${locale}-hover-${id}.png`);
    }
  });
}
