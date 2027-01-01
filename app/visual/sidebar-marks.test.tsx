import { expect, open, test } from "nsh/test";

const marks = {
  asking: { en: "Needs you", "zh-CN": "待你处理" },
  working: { en: "Working", "zh-CN": "进行中" },
  subagent: { en: "Working", "zh-CN": "进行中" },
  failed: { en: "Error", "zh-CN": "出错" },
  waiting: { en: "Waiting", "zh-CN": "等待" },
  fresh: { en: "Unread", "zh-CN": "未读" },
  paused: { en: "Paused", "zh-CN": "已暂停" },
};
const timed = ["plain", "dirty", "problem", "open", "mixed", "merged", "closed", "project"];
const hints = {
  en: { mixed: "id:thread-hint-links >> text:#18", dirty: "id:hint-text >> text:3 files", working: "id:thread-hint-status >> text:Working" },
  "zh-CN": { mixed: "id:thread-hint-links >> text:#18", dirty: "id:hint-text >> text:3 个文件", working: "id:thread-hint-status >> text:进行中" },
};

for (const locale of ["en", "zh-CN"] as const) {
  test(`a sidebar row ends with one mark or the time in ${locale}`, async () => {
    const app = await open("./SidebarMarksFixture.tsx", { width: 900, height: 760, platform: "macos", reducedMotion: true, storage: { locale, theme: locale === "en" ? "light" : "dark" } });
    await app.waitFor("id:thread-closed");
    const middle = (selector: string) => { const box = app.layout(selector)!; return box.x + box.width / 2; };
    const title = app.layout("id:thread-plain >> text:Explain the parser")!.x;
    for (const [id, label] of Object.entries(marks)) {
      expect(app.shows(`id:thread-${id} >> label:${label[locale]}`)).toBe(true);
      expect(app.shows(`id:thread-${id} >> id:row-label`)).toBe(false);
    }
    for (const id of timed) expect(app.shows(`id:thread-${id} >> id:row-label`)).toBe(true);
    expect(app.count("label:Pull request")).toBe(0);
    expect(app.layout("id:thread-working >> text:Agent at work")!.x).toBe(title);
    expect(app.layout("id:thread-project >> text:A quiet project")!.x).toBe(title);
    expect(middle("id:glyph-working")).toBe(middle("id:glyph-waiting"));
    expect(middle("id:glyph-working")).toBe(middle("id:project-paused-paused"));
    await app.screenshot(`app/shots/sidebar-marks-after-${locale}.png`);
    for (const [id, selector] of Object.entries(hints[locale])) {
      await app.hover(`id:thread-${id}`);
      await app.waitFor(selector);
      await app.screenshot(`app/shots/sidebar-marks-after-${locale}-hover-${id}.png`);
    }
  });
}
