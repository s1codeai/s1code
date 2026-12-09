import { expect, open, test } from "nsh/test";

const wide = { width: 1200, height: 800 };

test("copy buttons confirm in place and repeated copies replace one toast", async () => {
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.hover("id:copy-answer");
  await app.press("id:copy-answer");
  await app.waitUntil(() => app.accessibility("id:copy-answer")?.label === "Copied");
  expect(app.clipboard()).toContain("Fixed.");
  expect(app.shows("id:toast")).toBe(false);
  await app.waitUntil(() => app.accessibility("id:copy-answer")?.label === "Copy", { timeout: 4000 });
  for (let attempt = 0; attempt < 2; attempt += 1) {
    await app.rightClick("id:sidebar >> text:fix parser");
    await app.press("id:thread-menu-copy");
    await app.waitFor("id:toast >> text:Copied");
  }
  expect(app.count("id:toast")).toBe(1);
  expect(app.shows("id:toast-icon-success")).toBe(true);
  expect(app.clipboard()).toBe("fix parser");
});

test("icon-only buttons and menu triggers show their label as a tooltip", async () => {
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.hover("id:plus-menu");
  await app.waitFor("text:Add");
  await app.press("id:plus-menu");
  await app.waitFor("text:Reference a workspace file");
  expect(app.shows("text:Add")).toBe(false);
});

test("settings save without a toast and a rejected value shows an error toast", async () => {
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: {} });
  await app.waitFor("id:nav-search");
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "Git fetch interval");
  await app.press("id:search-dialog >> text:Git fetch interval");
  const field = "id:setting-git-fetch-interval";
  await app.waitUntil(() => app.value(field) === "30");
  await app.clear(field);
  await app.type(field, "45\n");
  await app.press("id:settings-nav-general");
  await app.waitFor("id:settings-page-general");
  await app.press("id:settings-nav-source-control");
  await app.waitUntil(() => app.value(field) === "45");
  expect(app.shows("id:toast")).toBe(false);
  await app.clear(field);
  await app.type(field, "soon\n");
  await app.waitFor("id:toast-icon-error");
  expect(app.count("id:toast")).toBe(1);
  await app.keyboard.press("escape");
  await app.waitFor("id:toast", { state: "gone" });
});

test("a toast stays visible over an open dialog and Escape closes the dialog first", async () => {
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.rightClick("id:sidebar >> text:fix parser");
  await app.press("id:thread-menu-copy");
  await app.waitFor("id:toast >> text:Copied");
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  expect(app.shows("id:toast")).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("id:search-dialog", { state: "gone" });
  expect(app.shows("id:toast")).toBe(true);
});
