import { expect, open, test } from "nsh/test";
import { wide } from "./LiveTestKit";

for (const locale of ["en", "zh-CN"]) {
  test(`an unreadable draft warns without hiding the other drafts in ${locale}`, async () => {
    const saved = { "new-thread": { text: "Recovered prompt" }, "remote/other": { text: 17 } };
    const app = await open("./App.tsx", {
      ...wide, platform: "macos", reducedMotion: true,
      storage: { locale, "composer-drafts": JSON.stringify(saved) },
    });
    await app.waitFor("id:thread-title", { timeout: 10000 });
    await app.waitFor(`id:drafts-notice >> text:${locale === "en" ? "Couldn’t load some drafts" : "部分草稿无法读取"}`);
    await app.press("id:nav-new");
    await app.waitUntil(() => app.value("id:new-input") === "Recovered prompt");
    await app.press("id:new-drafts-notice-dismiss");
    await app.waitFor("id:new-drafts-notice", { state: "gone" });
    await app.type("id:new-input", "!");
    await app.waitUntil(() => app.storage()["composer-drafts"]?.includes("!") === true);
    expect(JSON.parse(app.storage()["composer-drafts"]!)["remote/other"]).toEqual(saved["remote/other"]);
  });
}

test("copies confirm in place", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.hover("id:copy-answer");
  await app.press("id:copy-answer");
  await app.waitUntil(() => app.accessibility("id:copy-answer")?.label === "Copied");
  expect(app.clipboard()).toContain("Fixed.");
  await app.waitUntil(() => app.accessibility("id:copy-answer")?.label === "Copy", { timeout: 4000 });
  await app.rightClick("id:sidebar >> text:fix parser");
  await app.press("id:thread-menu-copy");
  await app.waitUntil(() => app.clipboard() === "fix parser");
  await app.waitFor("id:notice >> text:Title copied");
  await app.waitFor("id:notice", { state: "gone", timeout: 4000 });
});

test("a refused menu action with no control left on screen says why at the top", async () => {
  const app = await open("./App.tsx", {
    reducedMotion: true, ...wide, platform: "macos", storage: { locale: "en" },
    modules: { "s1-native": { "Client.revealPath": async () => false } },
  });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.rightClick("id:sidebar >> text:sandbox");
  await app.press("id:workspace-menu-reveal");
  await app.waitFor("id:notice >> text:Couldn't show this file. It may have moved.");
  expect(app.accessibility("id:notice")?.role).toBe("alert");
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

test("a rejected setting value turns its field red and replaces the hint with the reason", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, ...wide, platform: "macos", storage: {} });
  await app.waitFor("id:nav-settings");
  await app.press("id:nav-settings");
  await app.type("id:settings-search", "too much space");
  await app.press("id:settings-result-settings.worktree.limit");
  const toggle = "id:worktree-budget";
  await app.waitFor(toggle);
  if (app.accessibility(toggle)?.checked !== "true") await app.press(toggle);
  const field = "id:worktree-budget-days";
  await app.waitFor(field);
  await app.clear(field);
  await app.type(field, "45\n");
  await app.press("id:settings-nav-general");
  await app.waitFor("id:settings-page-general");
  await app.press("id:settings-nav-worktrees");
  await app.waitUntil(() => app.value(field) === "45");
  const row = "id:settings-row-settings.worktree.limit";
  const reason = "Enter a whole number of GB from 1 to 1,000,000.";
  expect(app.shows(`${row} >> text:${reason}`)).toBe(false);
  await app.clear(field);
  await app.type(field, "soon\n");
  await app.waitFor(`${row} >> text:${reason}`);
  expect(app.accessibility(field)?.description).toBe(reason);
  expect(app.value(field)).toBe("45");
  await app.clear(field);
  await app.type(field, "60\n");
  await app.waitFor(`${row} >> text:${reason}`, { state: "gone" });
  await app.press(toggle);
  await app.waitFor(field, { state: "gone" });
});

for (const locale of ["en", "zh-CN"]) {
  test(`a refused switch keeps its value and names the reason beside it in ${locale}`, async () => {
    let refuse = true;
    const app = await open("./App.tsx", {
      reducedMotion: true, ...wide, platform: "macos", storage: { locale },
      modules: { "s1-native": { "Client.updateSettings": async () => refuse ? { ok: false, code: "disconnected" } : { ok: true } } },
    });
    await app.waitFor("id:nav-settings", { timeout: 10000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-git");
    const toggle = "id:settings-auto-pull";
    await app.waitFor(toggle);
    const value = app.accessibility(toggle)?.checked;
    expect(app.shows(`${toggle}-failed`)).toBe(false);
    await app.press(toggle);
    await app.waitFor(`${toggle}-failed`);
    expect(app.accessibility(`${toggle}-failed`)?.label).toBe(locale === "en" ? "Not connected. Try again in a moment." : "没有连接上，请稍后再试。");
    expect(app.accessibility(toggle)?.checked).toBe(value);
    const row = app.layout("id:settings-row-settings.autoPull")!;
    refuse = false;
    await app.press(toggle);
    await app.waitFor(`${toggle}-failed`, { state: "gone" });
    expect(app.layout("id:settings-row-settings.autoPull")!.height).toBe(row.height);
  });
}

test("a refused confirmed command keeps its dialog open with the reason", async () => {
  const app = await open("./App.tsx", {
    reducedMotion: true, ...wide, platform: "macos", storage: { locale: "en" },
    modules: { "s1-native": { "Client.deleteThread": async () => ({ ok: false, code: "disconnected" }) } },
  });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.rightClick("id:sidebar >> text:fix parser");
  await app.press("id:thread-menu-delete");
  await app.waitFor("id:confirm-dialog");
  expect(app.shows("id:confirm-refusal")).toBe(false);
  await app.press("id:confirm-accept");
  await app.waitUntil(() => app.accessibility("id:confirm-refusal")?.name === "Not connected. Try again in a moment.");
  expect(app.enabled("id:confirm-accept")).toBe(true);
  await app.press("id:confirm-cancel");
  await app.waitFor("id:confirm-dialog", { state: "gone" });
  await app.waitFor("id:sidebar >> text:fix parser");
  await app.rightClick("id:sidebar >> text:fix parser");
  await app.press("id:thread-menu-delete");
  await app.waitFor("id:confirm-dialog");
  expect(app.shows("id:confirm-refusal")).toBe(false);
});

test("a refused attachment takes a tile in the composer until it is dismissed", async () => {
  const app = await open("./App.tsx", {
    reducedMotion: true, ...wide, platform: "macos", storage: { locale: "en" },
    modules: { "s1-native": { "Client.draftAttach": { ids: [null], rejected: [{ reason: "tooLarge", name: "shot.png" }] } } },
  });
  await app.waitFor("id:copy-answer", { timeout: 10000 });
  await app.paste("id:composer-input", { files: ["app/fixtures/shot.png"] });
  const tile = "id:composer-bar-attachments-refused";
  await app.waitFor(`${tile} >> text:shot.png`);
  expect(app.accessibility(tile)?.label).toBe("shot.png is too large to attach.");
  await app.press(`${tile}-dismiss`);
  await app.waitFor("id:composer-bar-attachments", { state: "gone" });
});

test("a refused send marks the send button until the draft changes", async () => {
  const app = await open("./App.tsx", {
    reducedMotion: true, ...wide, platform: "macos", storage: { locale: "en" },
    modules: { "s1-native": { "Client.stageMessage": { ok: false, code: "disconnected" } } },
  });
  await app.waitFor("id:copy-answer", { timeout: 10000 });
  await app.type("id:composer-input", "Keep this");
  await app.keyboard.press("enter");
  await app.waitUntil(() => app.accessibility("id:send")?.description === "Not connected. Try again in a moment.");
  await app.waitFor("id:composer-input >> text:Keep this");
  await app.type("id:composer-input", "!");
  await app.waitUntil(() => !app.accessibility("id:send")?.description);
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
