import { open, test } from "nsh/test";
import { showGitActions } from "./GitTestKit";

for (const variant of [{ name: "dark", width: 1280, height: 820, colorScheme: "dark" as const }]) {
  test(`the publish dialog in ${variant.name}`, async () => {
    const app = await open("../App.tsx", {
      width: variant.width, height: variant.height, platform: "macos", reducedMotion: true, colorScheme: variant.colorScheme,
      storage: { locale: "en", "details-card": "1" },
    });
    await app.waitFor("text:Repository en", { timeout: 15000 });
    await app.press("text:Repository en >> nth=0");
    await showGitActions(app);
    await app.waitFor("id:changes-git-action-primary", { timeout: 15000 });
    await app.waitUntil(() => app.enabled("id:changes-git-action-primary"));
    await app.press("id:changes-git-action-primary");
    await app.waitUntil(() => app.enabled("id:publish-repository-submit"));
    await app.screenshot(`app/shots/repository-publish-${variant.name}.png`);
    await app.press("id:publish-advanced");
    await app.waitFor("id:publish-protocol");
    await app.screenshot(`app/shots/repository-publish-advanced-${variant.name}.png`);
    await app.press("id:dialog-close");
    await app.waitFor("id:publish-repository-dialog", { state: "gone" });
  }, 40000);
}


for (const locale of ["en", "zh-CN"]) {
  test(`creating and publishing a project in ${locale}`, async () => {
    const app = await open("../App.tsx", {
      width: 1280, height: 820, platform: "macos", reducedMotion: true,
      storage: { locale, "details-card": "1" },
    });
    await app.waitFor(`text:Repository ${locale}`, { timeout: 15000 });
    await app.press(`text:Repository ${locale} >> nth=0`);
    await showGitActions(app);
    await app.waitFor("id:changes-git-action-primary", { timeout: 15000 });
    await app.waitUntil(() => app.enabled("id:changes-git-action-primary"));
    await app.press("id:changes-git-action-primary");
    await app.waitFor("id:publish-provider-github");
    await app.waitUntil(() => app.value("id:publish-repository-name")?.endsWith(`/repo-${locale}`) ?? false);
    await app.waitUntil(() => app.enabled("id:publish-repository-submit"));
    await app.screenshot(`app/shots/repository-publish-after-${locale}.png`);
    await app.submit("id:publish-repository-name");
    await app.waitFor("id:publish-repository-dialog", { state: "gone", timeout: 15000 });
    await app.screenshot(`app/shots/repository-published-after-${locale}.png`);

    await app.press("id:nav-add-project");
    await app.waitFor("id:add-project-source");
    await app.press("id:add-project-source-blank");
    await app.type("id:add-project-name", `Parser ${locale.toLowerCase()}`);
    await app.waitUntil(() => app.enabled("id:add-project-submit"));
    await app.screenshot(`app/shots/repository-new-after-${locale}.png`);
    await app.press("id:add-project-submit");
    await app.waitFor("id:add-project", { state: "gone" });
    await app.waitFor(`text:Parser ${locale.toLowerCase()}`);

    const leaf = "id:add-project-leaf";
    const suffix = locale.toLowerCase();
    const cloneShorthand = async (folder: string) => {
      await app.waitFor("id:add-project-source");
      await app.press("id:add-project-source-clone");
      await app.press("id:add-project-repository");
      await app.type("id:add-project-repository-search", "s1-test/demo");
      await app.press("id:add-project-clone-s1-test/demo");
      await app.waitUntil(() => app.value(leaf) === "demo");
      await app.clear(leaf);
      await app.type(leaf, folder);
    };
    await app.press("id:nav-add-project");
    await cloneShorthand(`demo-${suffix}`);
    await app.screenshot(`app/shots/repository-clone-shorthand-${locale}.png`);
    await app.press("id:add-project-submit");
    await app.waitFor("id:add-project", { state: "gone" });
    await app.waitFor(`text:demo-${suffix}`);
    await app.waitFor("id:clone-progress", { state: "gone", timeout: 20000 });

    await app.press("id:nav-search");
    await app.waitFor("id:search-dialog");
    await app.type("id:search-command", locale === "en" ? "Clone repository" : "克隆仓库");
    await app.keyboard.press("enter");
    await cloneShorthand(`demo-palette-${suffix}`);
    await app.press("id:add-project-submit");
    await app.waitFor("id:add-project", { state: "gone" });
    await app.waitFor(`text:demo-palette-${suffix}`);
    await app.waitFor("id:clone-progress", { state: "gone", timeout: 20000 });
  }, 65000);
}
