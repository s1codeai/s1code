import { expect, open, test } from "nsh/test";

const wide = { width: 1000, height: 720 };

test("model search selects a fake scenario for an existing chat", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:worked");
  await app.press("id:agent-menu");
  expect(app.shows("id:model-default")).toBe(false);
  await app.type("id:picker-search", "tools-rich");
  await app.press("id:model-tools-rich");
  await app.waitFor("id:agent-menu >> text:tools-rich");
  expect(app.value("id:picker-search")).toBe("tools-rich");
  await app.keyboard.press("escape");
  await app.waitFor("id:picker-search", { state: "gone" });
});

test("the picker stays open across model and reasoning choices until dismissed", async () => {
  const app = await open("./PickerHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:harness-menu-logo");
  await app.press("id:harness-menu");
  await app.press("id:harness-agy-preview");
  expect(app.shows("id:harness-menu >> text:profile")).toBe(true);
  await app.press("id:model-gemini-4-neon-low");
  await app.waitFor("id:effort-low");
  expect(app.shows("id:harness-menu >> text:Gemini 4 Neon")).toBe(true);
  expect(app.shows("id:harness-menu >> text:Low")).toBe(true);
  expect(app.shows("id:picker-search")).toBe(true);
  expect(app.shows("id:effort-default")).toBe(false);
  expect(app.layout("id:effort-high")!.x > app.layout("id:model-gemini-4-neon-low")!.x).toBe(true);
  await app.press("id:effort-high");
  await app.waitFor("id:harness-menu >> text:High");
  expect(app.shows("id:picker-search")).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("id:picker-search", { state: "gone" });
  expect(app.shows("id:harness-menu >> text:High")).toBe(true);
});

test("new chat keeps the picker open after a shortcut and accepts input after dismissal", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:agent-menu", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.type("id:new-input", "Keep the draft visible");
  await app.press("id:new-agent-menu");
  await app.waitFor("id:picker-panel");
  const panel = app.layout("id:picker-panel")!;
  expect(app.layout("id:new-composer-bar")!.y - panel.y - panel.height).toBe(9);
  await app.press("id:new-agent-fake");
  await app.type("id:picker-search", "tools-rich");
  await app.waitFor("id:model-tools-rich");
  await app.keyboard.press("mod+1");
  await app.waitFor("id:new-agent-menu >> text:tools-rich");
  expect(app.shows("id:picker-search")).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("id:picker-search", { state: "gone" });
  await app.type("id:new-input", " after picking");
  expect(app.value("id:new-input")).toBe("Keep the draft visible after picking");
});

test("browsing another agent never retargets the active model's settings", async () => {
  const app = await open("./PickerHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  await app.press("id:harness-menu");
  await app.press("id:harness-agy-preview");
  expect(app.shows("id:effort-low")).toBe(false);
  await app.press("id:model-gemini-4-neon-low");
  await app.waitFor("id:effort-high");
  await app.press("id:harness-acp-preview");
  await app.waitFor("id:model-acp-model");
  expect(app.shows("id:effort-off")).toBe(false);
  await app.press("id:effort-high");
  await app.waitFor("id:harness-menu >> text:High");
  expect(app.shows("id:harness-menu >> text:Gemini 4 Neon")).toBe(true);
  expect(app.shows("id:model-acp-model")).toBe(true);
  await app.press("id:model-acp-model");
  await app.waitFor("id:effort-off");
  expect(app.shows("id:effort-high")).toBe(false);
  expect(app.accessibility("id:effort-default")?.selected).toBe(true);
  await app.press("id:effort-off");
  await app.waitFor("id:harness-menu >> text:Disabled");
  await app.press("id:effort-default");
  await app.waitFor("id:harness-menu >> text:Default");
});

test("search keeps custom reasoning names and supports returning to the provider default", async () => {
  const app = await open("./PickerHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  await app.press("id:harness-menu");
  await app.type("id:picker-search", "gateway/alpha");
  await app.waitFor("id:model-gateway/alpha");
  await app.submit("id:picker-search");
  await app.waitFor("id:harness-menu >> text:Research Preview");
  expect(app.shows("id:effort-deep >> text:Think longer")).toBe(true);
  expect(app.accessibility("id:effort-default")?.selected).toBe(true);
  await app.press("id:effort-deep");
  await app.waitFor("id:harness-menu >> text:Think longer");
  await app.press("id:picker-speed-fast");
  await app.waitUntil(() => app.accessibility("id:picker-speed-fast")?.selected === true);
  await app.press("id:effort-default");
  await app.waitUntil(() => app.accessibility("id:effort-default")?.selected === true);
  expect(app.shows("id:harness-menu >> text:Think longer")).toBe(false);
  expect(app.accessibility("id:picker-speed-fast")?.selected).toBe(true);
  expect(app.value("id:picker-search")).toBe("gateway/alpha");
  await app.keyboard.press("escape");
  await app.waitFor("id:picker-search", { state: "gone" });
});

test("the permission menu keeps a child within its parent's tier", async () => {
  const app = await open("./PickerHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  await app.press("id:harness-menu");
  await app.press("id:permission-menu");
  await app.waitFor("id:permission-autoAcceptEdits");
  expect(app.enabled("id:permission-autoAcceptEdits")).toBe(true);
  expect(app.enabled("id:permission-fullAccess")).toBe(false);
  expect(app.texts()).toContain("Can't go broader than the parent chat");
  await app.press("id:permission-autoAcceptEdits");
  await app.waitFor("id:permission-autoAcceptEdits", { state: "gone" });
  expect(app.shows("id:picker-search")).toBe(true);
});

test("sent messages show mentions inline and keep unknown tokens as text", async () => {
  const app = await open("./PickerHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  const texts = app.texts();
  expect(texts).toContain("profile");
  expect(texts).toContain("tools-rich");
  expect(texts).toContain("fix parser");
  expect(texts.some((text) => text.includes("model:fake/unknown-example"))).toBe(true);
  expect(texts.some((text) => text.includes("model:fake/profile"))).toBe(false);
  expect(texts.some((text) => text.includes("s1-context://"))).toBe(false);
});

test("delegating from the composer inserts an editable model mention without sending", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 800, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.type("id:composer-input", "Review parser changes.");
  await app.press("id:plus-menu");
  await app.waitFor("id:composer-delegate");
  await app.press("id:composer-delegate");
  await app.waitFor("id:mention-list");
  await app.type("id:composer-input", "tools-rich");
  await app.waitFor("id:mention-model:fake/tools-rich");
  await app.press("id:mention-model:fake/tools-rich");
  await app.waitFor("id:mention-chip-model:fake/tools-rich");
  await app.waitUntil(() => (app.storage()["composer-drafts"] ?? "").includes("Review parser changes. Delegate this task to model:fake/tools-rich"));
  expect(app.shows("id:stop")).toBe(false);
});

test("model mentions in the composer show the logo and display name", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 800, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  const transcript = app.layout("id:conversation");
  await app.type("id:composer-input", "Ask @tools-rich");
  await app.waitFor("id:mention-model:fake/tools-rich");
  expect(app.layout("id:conversation")).toEqual(transcript);
  expect(app.texts()).toContain("tools-rich");
  await app.press("id:mention-model:fake/tools-rich");
  await app.waitFor("id:mention-chip-model:fake/tools-rich");
  expect(app.texts()).toContain("tools-rich");
});

for (const locale of ["en", "zh-CN"]) {
  test(`new chats expose the single fake agent and all its modes in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale } });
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

test("project file mentions work before the first turn and slash commands use the keyboard", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:composer-input", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.type("id:new-input", "@parser");
  await app.waitFor("id:mention-src/parser.rs");
  await app.keyboard.press("tab");
  await app.waitFor("id:mention-list", { state: "gone" });
  expect(app.enabled("id:new-send")).toBe(true);
  await app.type("id:new-input", "/model");
  await app.waitFor("id:mention-command-model");
  await app.keyboard.press("enter");
  await app.waitFor("id:picker-search");
  await app.keyboard.press("escape");
  expect(app.shows("id:new-input")).toBe(true);
});

for (const locale of ["en", "zh-CN"]) {
  test(`the slash menu lists agent commands and skills and toggles plan mode in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale } });
    await app.waitFor("id:composer-input", { timeout: 10000 });
    await app.press("id:nav-new");
    await app.type("id:new-input", "/");
    await app.waitFor("id:mention-provider-compact");
    expect(app.shows("id:mention-skill-review")).toBe(true);
    expect(app.shows("id:mention-command-model")).toBe(true);
    expect(app.shows("id:mention-command-side")).toBe(false);
    const texts = app.texts();
    expect(texts).toContain(locale === "en" ? "Switch the model for this chat" : "切换本对话的模型");
    expect(texts).toContain("Summarize the conversation and reduce context usage");
    expect(texts.filter((text) => text.startsWith("en.") || text.startsWith("zh-CN."))).toEqual([]);
    await app.press("id:mention-command-plan");
    await app.waitFor("id:new-plan-mode");
    await app.type("id:new-input", "/");
    await app.waitFor("id:mention-command-default");
    expect(app.shows("id:mention-command-plan")).toBe(false);
    await app.keyboard.press("escape");
    await app.press("id:new-plan-mode");
    await app.waitFor("id:new-plan-mode", { state: "gone" });
  });
}

test("a chat with no workspace still lists the agent's commands and skills", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:composer-input", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-project-menu");
  await app.press("id:new-no-workspace-local");
  await app.waitFor("id:new-status-line >> text:No workspace");
  await app.type("id:new-input", "/");
  await app.waitFor("id:mention-provider-compact");
  expect(app.shows("id:mention-skill-review")).toBe(true);
});

test("choosing a skill inserts its invocation and provider commands only appear at the start", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:composer-input", { timeout: 10000 });
  await app.type("id:composer-input", "/rev");
  await app.waitFor("id:mention-skill-review");
  await app.keyboard.press("enter");
  await app.waitFor("id:mention-list", { state: "gone" });
  expect(app.texts().some((text) => text.includes("/review"))).toBe(true);
  for (const key of "then /") await app.type("id:composer-input", key);
  await app.waitFor("id:mention-command-model");
  expect(app.shows("id:mention-provider-compact")).toBe(false);
  for (const key of "comp") await app.type("id:composer-input", key);
  await app.waitFor("id:mention-list", { state: "gone" });
});


for (const locale of ["en", "zh-CN"]) {
  test(`ACP reasoning names appear in ${locale}`, async () => {
    const app = await open("./PickerHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale, theme: "light" } });
    await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
    await app.press("id:harness-menu");
    await app.press("id:harness-acp-preview");
    await app.press("id:model-acp-model");
    await app.waitFor("id:effort-off");
    try {
      await app.screenshot(`app/shots/acp-effort-${locale}.png`);
    } catch (error) {
      if (!String(error).includes("a screenshot needs a real platform")) throw error;
    }
    const texts = app.texts();
    expect(app.shows(`id:effort-default >> text:${locale === "en" ? "Default" : "默认"}`)).toBe(true);
    expect(texts).toContain("Disabled");
    await app.press("id:effort-off");
    await app.waitFor("id:harness-menu >> text:Disabled");
  });
}
