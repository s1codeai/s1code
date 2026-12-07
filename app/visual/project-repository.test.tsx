import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`creating and publishing a project in ${locale}`, async () => {
    const app = await open("../App.tsx", {
      width: 1280, height: 820, platform: "macos", reducedMotion: true,
      storage: { locale, "details-card": "1" },
    });
    await app.waitFor(`text:Repository ${locale}`, { timeout: 15000 });
    await app.press(`text:Repository ${locale} >> nth=0`);
    await app.waitFor("id:git-action-primary", { timeout: 15000 });
    await app.waitUntil(() => app.enabled("id:git-action-primary"));
    await app.press("id:git-action-primary");
    await app.waitFor("id:publish-repository-name");
    await app.hover("id:publish-repository-name");
    await app.screenshot(`app/shots/repository-publish-after-${locale}.png`);
    await app.press("id:publish-repository-review");
    await app.waitFor("id:publish-repository-summary");
    await app.waitFor("id:publish-repository-destination");
    await app.screenshot(`app/shots/repository-summary-after-${locale}.png`);
    await app.press("id:publish-repository-submit");
    await app.waitFor("id:publish-repository-result", { timeout: 15000 });
    await app.press("id:publish-repository-dialog >> id:dialog-close");
    await app.waitFor("id:publish-repository-dialog", { state: "gone" });

    await app.press("id:nav-add-project");
    await app.waitFor("id:project-create-option");
    await app.press("id:project-create-option");
    await app.waitFor("id:new-project-name");
    await app.type("id:new-project-name", `Parser ${locale.toLowerCase()}`);
    await app.hover("id:new-project-name");
    await app.screenshot(`app/shots/repository-new-after-${locale}.png`);
    await app.press("id:new-project-submit");
    await app.waitFor("id:project-prompt", { state: "gone" });
    await app.waitFor(`text:Parser ${locale.toLowerCase()}`);

    await app.press("id:nav-add-project");
    await app.press("id:project-clone-option");
    await app.waitFor("id:clone-url");
    await app.type("id:clone-url", "s1-test/demo");
    const destination = "id:clone-destination";
    await app.waitUntil(() => app.value(destination)?.endsWith("/demo") ?? false);
    const path = app.value(destination);
    const suffix = locale.toLowerCase();
    await app.clear(destination);
    await app.type(destination, `${path}-${suffix}`);
    await app.screenshot(`app/shots/repository-clone-shorthand-${locale}.png`);
    await app.press("id:clone-submit");
    await app.waitFor("id:project-prompt", { state: "gone" });
    await app.waitFor(`text:demo-${suffix}`);
    await app.waitFor("id:clone-progress", { state: "gone", timeout: 20000 });

    await app.press("id:nav-search");
    await app.waitFor("id:search-dialog");
    await app.type("id:search-command", locale === "en" ? "Clone repository" : "克隆仓库");
    await app.keyboard.press("enter");
    await app.waitFor("id:clone-url");
    await app.type("id:clone-url", "s1-test/demo");
    await app.waitUntil(() => app.value(destination)?.endsWith("/demo") ?? false);
    await app.clear(destination);
    await app.type(destination, `${path}-palette-${suffix}`);
    await app.press("id:clone-submit");
    await app.waitFor("id:project-prompt", { state: "gone" });
    await app.waitFor(`text:demo-palette-${suffix}`);
    await app.waitFor("id:clone-progress", { state: "gone", timeout: 20000 });
  }, 65000);
}
