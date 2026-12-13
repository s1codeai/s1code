import { expect, open, test } from "nsh/test";

const unmarked = ["plain", "clean", "dirty", "ahead", "setup", "problem", "closed"];
const counted = { "open-many": "+2", mixed: "+2", "merged-many": "+2", "merged-closed": "+1" };
const hints = {
  en: { mixed: "3 pull requests · 1 open, 2 merged", dirty: "3 uncommitted files · dirty" },
  "zh-CN": { mixed: "3 个拉取请求 · 1 个打开，2 个已合并", dirty: "3 个文件未提交 · dirty" },
};

for (const locale of ["en", "zh-CN"] as const) {
  test(`sidebar rows mark only pull requests in ${locale}`, async () => {
    const app = await open("./SidebarMarksFixture.tsx", { width: 900, height: 480, platform: "macos", reducedMotion: true, storage: { locale, theme: locale === "en" ? "light" : "dark" } });
    await app.waitFor("id:thread-closed");
    for (const id of unmarked) expect(app.layout(`id:thread-pull-requests-${id}`)).toBeNull();
    for (const id of ["open", "draft", "pending", "merged", "merged-closed"]) {
      await app.waitFor(`id:thread-pull-requests-${id}`);
      if (!(id in counted)) expect(app.layout(`id:thread-pull-requests-${id}`)!.width).toBeLessThanOrEqual(14);
    }
    for (const [id, text] of Object.entries(counted)) await app.waitFor(`id:thread-pull-requests-${id} >> text:${text}`);
    await app.screenshot(`app/shots/sidebar-marks-after-${locale}.png`);
    for (const [id, text] of Object.entries(hints[locale])) {
      await app.hover(`id:thread-${id}`);
      await app.waitFor(`id:hint-text >> text:${text}`);
      await app.screenshot(`app/shots/sidebar-marks-after-${locale}-hover-${id}.png`);
    }
  });
}
