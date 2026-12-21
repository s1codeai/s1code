import { expect, open, test } from "nsh/test";
import { wide } from "./LiveTestKit";

const start = async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await app.press("id:nav-add-project");
  await app.waitFor("id:add-project-source");
  return app;
};

test("a folder row opens the folder, and only Choose picks it", async () => {
  const app = await start();
  await app.press("id:add-project-folder");
  await app.waitFor("id:folder-chooser");
  await app.type("id:folder-chooser-search", "/usr");
  await app.waitFor("id:folder-chooser-row-usr", { timeout: 10000 });
  await app.press("id:folder-chooser-row-usr");
  await app.waitFor("id:folder-chooser-crumb-usr");
  expect(app.shows("id:add-project-source")).toBe(false);
  await app.waitUntil(() => app.enabled("id:folder-chooser-choose"), { timeout: 10000 });
  await app.press("id:folder-chooser-choose");
  await app.waitFor("id:add-project-source");
  expect(app.value("id:add-project-name")).toBe("usr");
  expect(app.enabled("id:add-project-submit")).toBe(true);

  await app.press("id:add-project-extra-add");
  await app.waitFor("id:folder-chooser");
  await app.type("id:folder-chooser-search", "/bin");
  await app.waitFor("id:folder-chooser-row-bin", { timeout: 10000 });
  await app.press("id:folder-chooser-row-bin");
  await app.waitFor("id:folder-chooser-crumb-bin");
  await app.waitUntil(() => app.enabled("id:folder-chooser-choose"), { timeout: 10000 });
  await app.press("id:folder-chooser-choose");
  await app.waitFor("id:add-project-extra-0");
  await app.press("id:add-project-extra-add");
  await app.waitFor("id:folder-chooser");
  await app.press("id:folder-chooser-back");
  await app.waitFor("id:add-project-source");
  expect(app.shows("id:add-project-extra-0")).toBe(true);
  await app.press("id:add-project-extra-0-remove");
  await app.waitFor("id:add-project-extra-0", { state: "gone" });
}, 40000);

test("a blank project names its folder after the project", async () => {
  const app = await start();
  await app.press("id:add-project-source-blank");
  await app.waitFor("id:add-project-location");
  expect(app.enabled("id:add-project-submit")).toBe(false);
  await app.type("id:add-project-name", "My app");
  await app.waitUntil(() => app.value("id:add-project-leaf") === "My-app");
  expect(app.enabled("id:add-project-submit")).toBe(true);
  await app.press("id:dialog-close");
  await app.waitFor("id:add-project", { state: "gone" });
}, 40000);
