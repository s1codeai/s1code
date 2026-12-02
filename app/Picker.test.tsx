import { expect, open, test } from "nsh/test";

const wide = { width: 1000, height: 720 };
const count = (texts: string[], text: string) => texts.filter((entry) => entry === text).length;

test("the picker lists agent logos and the model names agents report", async () => {
  const app = await open("./PickerHarness.tsx", { ...wide, storage: { scene: "final" } });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  expect(app.texts()).toContain("Claude Fable 5.2");
  await app.press("id:harness-menu");
  await app.waitFor("id:picker-search");
  expect(app.shows("id:harness-claude")).toBe(true);
  expect(app.shows("id:harness-codex")).toBe(true);
  const texts = app.texts();
  expect(texts).toContain("Claude Opus 5.5");
  expect(texts).toContain("Claude Sonnet 5.5");
  expect(texts).not.toContain("Fable");
  expect(texts).toContain("Reasoning");
  await app.press("id:model-opus");
  await app.waitUntil(() => count(app.texts(), "Claude Opus 5.5") >= 3);
  await app.press("id:effort-low");
  await app.waitFor("id:picker-search", { state: "gone" });
  expect(app.texts()).toContain("Low");
  await app.press("id:harness-menu");
  await app.press("id:harness-codex");
  await app.waitFor("text:GPT-6.2-Sol");
  await app.type("id:picker-search", "astra");
  expect(app.shows("id:model-gpt-6.2-sol")).toBe(false);
  await app.submit("id:picker-search");
  await app.waitUntil(() => count(app.texts(), "GPT-6.2-Astra") >= 3);
  expect(app.texts()).toContain("Default");
});

test("the permission menu keeps a child within its parent's tier", async () => {
  const app = await open("./PickerHarness.tsx", { ...wide, storage: { scene: "final" } });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  await app.press("id:harness-menu");
  await app.press("id:permission-menu");
  await app.waitFor("id:permission-autoAcceptEdits");
  expect(app.enabled("id:permission-autoAcceptEdits")).toBe(true);
  expect(app.enabled("id:permission-fullAccess")).toBe(false);
  expect(app.texts()).toContain("Can't go broader than the parent chat");
});

test("sent messages show mentions inline and keep unknown tokens as text", async () => {
  const app = await open("./PickerHarness.tsx", { ...wide, storage: { scene: "final" } });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  const texts = app.texts();
  expect(texts).toContain("Claude Fable 5.2");
  expect(texts).toContain("GPT-6.2-Astra");
  expect(texts).toContain("fix parser");
  expect(texts.some((text) => text.includes("model:claude/claude-nope"))).toBe(true);
  expect(texts.some((text) => text.includes("model:claude/fable"))).toBe(false);
  expect(texts.some((text) => text.includes("s1-context://"))).toBe(false);
});

test("an existing chat keeps its agent and lists the others as locked", async () => {
  const app = await open("./App.tsx", { width: 1200, height: 800, storage: { scene: "final" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.press("id:agent-menu");
  await app.waitFor("id:picker-search");
  expect(app.enabled("id:agent-fake")).toBe(true);
  expect(app.enabled("id:agent-claude")).toBe(false);
  expect(app.enabled("id:agent-codex")).toBe(false);
});

test("model mentions in the composer show the logo and display name", async () => {
  const app = await open("./App.tsx", { width: 1200, height: 800, storage: { scene: "final" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.type("id:composer-input", "Ask @opus");
  await app.waitFor("id:mention-model:claude/opus");
  expect(app.texts()).toContain("Claude Opus 5.5");
  await app.press("id:mention-model:claude/opus");
  await app.waitFor("id:mention-chip-model:claude/opus");
  expect(app.texts()).toContain("Claude Opus 5.5");
});

for (const locale of ["en", "zh-CN"]) {
  test(`new chats follow the selected fake profile in ${locale}`, async () => {
    const app = await open("./App.tsx", { ...wide, storage: { scene: "final", locale } });
    await app.waitFor("id:agent-menu", { timeout: 10000 });
    await app.press("id:nav-new");
    await app.type("id:new-input", "preview");
    expect(app.enabled("id:new-send")).toBe(false);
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
