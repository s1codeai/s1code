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

test("an existing chat keeps its agent and lists the others as locked", async () => {
  const app = await open("./App.tsx", { width: 1200, height: 800, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:agent-menu");
  await app.waitFor("id:picker-search");
  expect(app.enabled("id:agent-fake")).toBe(true);
  expect(app.enabled("id:agent-fake-claude")).toBe(false);
  expect(app.enabled("id:agent-fake-codex")).toBe(false);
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
  test(`new chats follow the selected fake profile in ${locale}`, async () => {
    const app = await open("./App.tsx", { ...wide, storage: { locale } });
    await app.waitFor("id:agent-menu", { timeout: 10000 });
    await app.press("id:nav-new");
    await app.type("id:new-input", "preview");
    expect(app.enabled("id:new-send")).toBe(true);
    await app.press("id:new-agent-menu");
    for (const id of ["fake", "fake-claude", "fake-codex", "fake-acp", "fake-agy", "fake-dsh", "fake-pi", "fake-opencode"]) {
      expect(app.enabled(`id:new-agent-${id}`)).toBe(true);
    }
    await app.press("id:new-agent-fake-acp");
    expect(app.shows("id:picker-plan")).toBe(false);
    expect(app.shows("id:new-plus-menu")).toBe(false);
    await app.press("id:permission-menu");
    expect(app.shows("id:permission-approvalRequired")).toBe(true);
    expect(app.shows("id:permission-auto")).toBe(false);
    await app.press("id:permission-approvalRequired");
    await app.press("id:new-agent-fake-pi");
    expect(app.shows("id:picker-plan")).toBe(true);
    expect(app.texts()).toContain(locale === "en" ? "Plan mode" : "计划模式");
    expect(app.shows("id:new-plus-menu")).toBe(true);
    await app.press("id:permission-menu");
    expect(app.shows("id:permission-auto")).toBe(false);
    expect(app.shows("id:permission-fullAccess")).toBe(true);
    await app.press("id:permission-fullAccess");
    await app.press("id:new-agent-fake-opencode");
    await app.press("id:new-agent-fake");
    await app.press("id:permission-menu");
    expect(app.shows("id:permission-auto")).toBe(true);
  });
}
