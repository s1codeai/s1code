import { expect, open, test } from "nsh/test";
import { wide } from "./LiveTestKit";

for (const locale of ["en", "zh-CN"]) {
  test(`an unreadable draft warns without hiding the other drafts in ${locale}`, async () => {
    const saved = { "new-thread": { text: "Recovered prompt" }, "remote/other": { text: 17 } };
    const app = await open("./App.tsx", {
      ...wide, platform: "macos", reducedMotion: true,
      storage: { locale, "composer-drafts": JSON.stringify(saved) },
    });
    await app.waitFor("id:toast-icon-error");
    expect(app.texts().some((text) => text.includes(locale === "en" ? "drafts" : "草稿"))).toBe(true);
    await app.waitFor("id:thread-title", { timeout: 10000 });
    await app.press("id:nav-new");
    await app.waitUntil(() => app.value("id:new-input") === "Recovered prompt");
    await app.type("id:new-input", "!");
    await app.waitUntil(() => app.storage()["composer-drafts"]?.includes("!") === true);
    expect(JSON.parse(app.storage()["composer-drafts"]!)["remote/other"]).toEqual(saved["remote/other"]);
  });
}

test("copy buttons confirm in place and repeated copies replace one toast", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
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
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.hover("id:plus-menu");
  await app.waitFor("text:Add");
  await app.press("id:plus-menu");
  await app.waitFor("text:Reference a workspace file");
  expect(app.shows("text:Add")).toBe(false);
});

test("settings save without a toast and a rejected value shows an error toast", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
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
  expect(app.accessibility("id:toast")?.role).toBe("alert");
  await app.keyboard.press("escape");
  await app.waitFor("id:toast", { state: "gone" });
});

test("a toast stays visible over an open dialog and Escape closes the dialog first", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.rightClick("id:sidebar >> text:fix parser");
  await app.press("id:thread-menu-copy");
  await app.waitFor("id:toast >> text:Copied");
  expect(app.accessibility("id:toast")?.role).toBe("status");
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  expect(app.shows("id:toast")).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("id:search-dialog", { state: "gone" });
  expect(app.shows("id:toast")).toBe(true);
});

test("a workspace the file manager cannot show reports it once", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.rightClick("id:sidebar >> label:sandbox");
  await app.press("id:workspace-menu-reveal");
  await app.waitFor("id:toast >> text:Couldn't show this location");
  expect(app.count("id:toast")).toBe(1);
  expect(app.accessibility("id:toast")?.role).toBe("alert");
});

test("the About page copies diagnostics in place", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-copy");
  await app.press("id:about-copy");
  await app.waitUntil(() => app.accessibility("id:about-copy")?.label === "Copied");
  expect(app.clipboard()).not.toBe(null);
  expect(app.shows("id:toast")).toBe(false);
});

test("a toast pauses on hover or lost focus and a new one resumes after dismissal", async () => {
  const app = await open("./ToastHarness.tsx", { reducedMotion: true, ...wide, platform: "macos", clock: {} });
  await app.waitFor("id:show-toast");
  await app.press("id:show-toast");
  await app.waitFor("id:toast");
  await app.hover("id:toast");
  await app.clock!.runFor(3500);
  expect(app.shows("id:toast")).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("id:toast", { state: "gone" });
  await app.press("id:blur-window");
  await app.press("id:show-toast");
  await app.waitFor("id:toast");
  await app.hover("id:focus-window");
  await app.clock!.runFor(3500);
  expect(app.shows("id:toast")).toBe(true);
  await app.press("id:focus-window");
  await app.clock!.runFor(3500);
  await app.waitFor("id:toast", { state: "gone" });
});

test("a workbench tab hides its tooltip while its close button or context menu is in use", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.keyboard.press("mod+shift+f");
  await app.waitFor("id:file-dir-src");
  await app.press("id:file-dir-src");
  await app.waitFor("id:file-tree-src/parser.rs");
  await app.press("id:file-tree-src/parser.rs");
  const tab = "id:tab-file-src/parser.rs";
  await app.waitFor(tab);
  const labels = () => app.count("text:src/parser.rs");
  const resting = labels();
  await app.hover(tab);
  await app.waitUntil(() => labels() > resting);
  await app.hover(`${tab}-close`);
  await app.waitFor("text:Close");
  await app.waitUntil(() => labels() === resting);
  await app.hover(tab);
  await app.waitUntil(() => labels() > resting);
  await app.rightClick(tab);
  await app.waitFor("id:tab-menu-close");
  await app.waitUntil(() => labels() === resting);
});
