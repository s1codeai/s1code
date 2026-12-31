import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`single-machine sidebar in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 760, storage: { locale } });
    await app.setColorScheme("light");
    await app.waitFor("id:sidebar >> text:fix parser", { timeout: 20000 });
    expect(app.count("id:sidebar >> text:sandbox")).toBe(1);
    await app.screenshot(`app/shots/sidebar-repositories-${locale}.png`);
    const add = locale === "en" ? "New in sandbox" : "在 sandbox 中新建";
    await app.hover("id:sidebar >> text:sandbox");
    await app.waitFor(`label:${add}`);
    await app.press(`label:${add}`);
    await app.press("id:workspace-menu-new");
    await app.waitFor("id:new-status-line >> text:sandbox");
  }, 30000);
}

test("a long thread title in the compact sidebar", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 760, height: 560, storage: { locale: "en", theme: "light" } });
  await app.setViewport(760, 560);
  await app.waitFor("id:thread-title >> text:fix parser", { timeout: 20000 });
  await app.rightClick("id:thread-title");
  await app.waitFor("id:thread-menu-rename");
  await app.press("id:thread-menu-rename");
  await app.waitFor("id:thread-title-input");
  const title = "Review the parser output for a workspace with an unusually long folder name and check the final error message";
  await app.type("id:thread-title-input", title);
  await app.keyboard.press("enter");
  await app.waitFor(`id:sidebar >> text:${title}`);
  await app.hover(`id:sidebar >> text:${title}`);
  await app.waitFor("id:hint-text");
  expect(app.layout("id:hint-text")!.height).toBeLessThanOrEqual(38);
  await app.screenshot("app/shots/sidebar-hover-long.png");
}, 30000);
