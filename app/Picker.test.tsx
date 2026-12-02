import { expect, open, test } from "nsh/test";

const wide = { width: 1000, height: 720 };

test("model search selects a fake scenario for an existing chat", async () => {
  const app = await open("./App.tsx", { ...wide, storage: {} });
  await app.waitFor("id:worked");
  await app.press("id:agent-menu");
  await app.type("id:picker-search", "tools-rich");
  await app.press("id:model-tools-rich");
  await app.waitFor("text:tools-rich");
});

test("the permission menu keeps a child within its parent's tier", async () => {
  const app = await open("./PickerHarness.tsx", { ...wide, storage: {} });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  await app.press("id:harness-menu");
  await app.press("id:permission-menu");
  await app.waitFor("id:permission-autoAcceptEdits");
  expect(app.enabled("id:permission-autoAcceptEdits")).toBe(true);
  expect(app.enabled("id:permission-fullAccess")).toBe(false);
  expect(app.texts()).toContain("Can't go broader than the parent chat");
});

test("sent messages show mentions inline and keep unknown tokens as text", async () => {
  const app = await open("./PickerHarness.tsx", { ...wide, storage: {} });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  const texts = app.texts();
  expect(texts).toContain("profile");
  expect(texts).toContain("tools-rich");
  expect(texts).toContain("fix parser");
  expect(texts.some((text) => text.includes("model:fake/unknown-example"))).toBe(true);
  expect(texts.some((text) => text.includes("model:fake/profile"))).toBe(false);
  expect(texts.some((text) => text.includes("s1-context://"))).toBe(false);
});

test("model mentions in the composer show the logo and display name", async () => {
  const app = await open("./App.tsx", { width: 1200, height: 800, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.type("id:composer-input", "Ask @tools-rich");
  await app.waitFor("id:mention-model:fake/tools-rich");
  expect(app.texts()).toContain("tools-rich");
  await app.press("id:mention-model:fake/tools-rich");
  await app.waitFor("id:mention-chip-model:fake/tools-rich");
  expect(app.texts()).toContain("tools-rich");
});

for (const locale of ["en", "zh-CN"]) {
  test(`new chats expose the single fake agent and all its modes in ${locale}`, async () => {
    const app = await open("./App.tsx", { ...wide, storage: { locale } });
    await app.waitFor("id:agent-menu", { timeout: 10000 });
    await app.press("id:nav-new");
    await app.type("id:new-input", "preview");
    expect(app.enabled("id:new-send")).toBe(true);
    await app.press("id:new-agent-menu");
    expect(app.shows("id:new-agent-fake-claude")).toBe(false);
    await app.press("id:new-agent-fake");
    await app.press("id:permission-menu");
    for (const mode of ["approvalRequired", "autoAcceptEdits", "auto", "fullAccess"]) {
      expect(app.enabled(`id:permission-${mode}`)).toBe(true);
    }
  });
}
