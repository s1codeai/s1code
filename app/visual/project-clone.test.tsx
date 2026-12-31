import { expect, open, test } from "nsh/test";
import { appReady } from "../LiveTestKit";

for (const locale of ["en", "zh-CN"]) {
  test(`adding a project by cloning in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 760, storage: { locale } });
    await app.setColorScheme("light");
    await appReady(app);
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-projects");
    await app.waitFor("id:setting-clone-base");
    await app.waitFor("id:settings-page-projects >> text:repo");
    const source = app.texts().find((text) => text.startsWith("/") && text.endsWith("/repo"));
    if (!source) throw new Error("Missing sandbox repository path");
    const base = source.slice(0, -"/repo".length);
    if (app.value("id:setting-clone-base") !== base) {
      await app.clear("id:setting-clone-base");
      await app.type("id:setting-clone-base", base);
      await app.keyboard.press("enter");
      await app.waitUntil(() => app.value("id:setting-clone-base") === base);
    }
    await app.press("id:settings-back");
    await app.waitFor("id:settings", { state: "gone" });

    if (locale === "en") {
      await app.press("id:nav-add-project");
    } else {
      await app.press("id:nav-new");
      await app.waitFor("id:new-project-menu");
      await app.press("id:new-project-menu");
      await app.press("id:new-add-project");
    }
    await app.waitFor("id:add-project-source");
    await app.press("id:add-project-source-clone");
    await app.press("id:add-project-repository");
    await app.type("id:add-project-repository-search", `file://${source}`);
    await app.press(`id:add-project-clone-file://${source}`);
    await app.waitUntil(() => app.value("id:add-project-leaf") === "repo");
    await app.clear("id:add-project-leaf");
    await app.type("id:add-project-leaf", `clone-${locale}`);
    await app.screenshot(`app/shots/project-clone-after-${locale}.png`);
    await app.press("id:add-project-submit");
    await app.waitFor("id:clone-progress");
    expect(app.enabled("id:new-send")).toBe(false);
    await app.screenshot(`app/shots/project-clone-progress-${locale}.png`);
    await app.press("id:clone-cancel");
    await app.waitFor("id:clone-retry");
    await app.press("id:clone-retry");
    await app.waitFor("id:clone-progress", { state: "gone", timeout: 20000 });
  }, 70000);
}
