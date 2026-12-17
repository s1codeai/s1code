import { expect, open, test } from "nsh/test";
import { dismissPicker, pressLevel, searchModels } from "./PickerTestKit";

const wide = { width: 1000, height: 720 };

test("model search selects a fake scenario for an existing chat and returns to the card", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:worked");
  await app.press("id:agent-menu");
  await app.waitFor("id:picker-card");
  expect(app.shows("id:model-default")).toBe(false);
  await searchModels(app, "tools-rich");
  await app.press("id:model-tools-rich");
  await app.waitFor("id:agent-menu >> text:tools-rich");
  await app.waitFor("id:picker-search", { state: "gone" });
  expect(app.shows("id:picker-card >> text:tools-rich")).toBe(true);
  await app.press("id:picker-open-search");
  await app.waitFor("id:picker-search");
  expect(app.value("id:picker-search")).toBe("");
  await dismissPicker(app);
});

test("the card stays open across provider, model, and level choices until dismissed", async () => {
  const app = await open("./PickerHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.waitFor("id:harness-menu-logo");
  await app.press("id:harness-menu");
  await app.press("id:harness-agy-preview");
  await app.waitFor("id:harness-menu >> text:Gemini 4 Neon");
  expect(app.shows("id:harness-menu >> text:Low")).toBe(true);
  expect(app.shows("id:effort-default")).toBe(false);
  await pressLevel(app, "high");
  await app.waitFor("id:harness-menu >> text:High");
  expect(app.shows("id:picker-level >> text:High")).toBe(true);
  await app.press("id:harness-acp-preview");
  await app.waitFor("id:harness-menu >> text:ACP Model");
  await app.press("id:model-gateway/alpha");
  await app.waitFor("id:harness-menu >> text:Research Preview");
  expect(app.shows("id:picker-card")).toBe(true);
  await dismissPicker(app);
  expect(app.shows("id:harness-menu >> text:Research Preview")).toBe(true);
});

test("new chat keeps the picker open after a shortcut and accepts input after dismissal", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:agent-menu", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.type("id:new-input", "Keep the draft visible");
  await app.press("id:new-agent-menu");
  await app.waitFor("id:picker-panel");
  const panel = app.layout("id:picker-panel")!;
  expect(app.layout("id:new-agent-menu")!.y - panel.y - panel.height).toBe(9);
  await searchModels(app, "tools-rich");
  await app.waitFor("id:model-tools-rich");
  await app.keyboard.press("mod+1");
  await app.waitFor("id:new-agent-menu >> text:tools-rich");
  expect(app.shows("id:picker-card")).toBe(true);
  await dismissPicker(app);
  await app.type("id:new-input", " after picking");
  expect(app.value("id:new-input")).toBe("Keep the draft visible after picking");
});

test("browsing another provider in the catalog never retargets the active model", async () => {
  const app = await open("./PickerHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  await app.press("id:harness-menu");
  await app.press("id:picker-open-search");
  await app.press("id:harness-acp-preview");
  await app.waitFor("id:model-acp-model");
  expect(app.shows("id:harness-menu >> text:profile")).toBe(true);
  await app.press("id:picker-back");
  await app.waitFor("id:picker-card >> text:profile");
  await app.press("id:picker-open-search");
  await app.press("id:harness-acp-preview");
  await app.press("id:model-acp-model");
  await app.waitFor("id:harness-menu >> text:ACP Model");
  expect(app.shows("id:picker-card >> text:ACP Model")).toBe(true);
});

test("a custom level and fast mode keep their own state", async () => {
  const app = await open("./PickerHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  await app.press("id:harness-menu");
  await searchModels(app, "gateway/alpha");
  await app.waitFor("id:model-gateway/alpha");
  await app.submit("id:picker-search");
  await app.waitFor("id:harness-menu >> text:Research Preview");
  await app.waitFor("id:picker-level >> text:Default");
  await pressLevel(app, "deep");
  await app.waitFor("id:harness-menu >> text:Think longer");
  expect(app.accessibility("id:picker-effort")?.value).toBe("Think longer");
  expect(app.accessibility("id:picker-effort")?.description).toBe("Spend more time on difficult tasks.");
  await app.press("id:picker-speed");
  await app.waitUntil(() => app.accessibility("id:picker-speed")?.selected === true);
  expect(app.accessibility("id:picker-speed")?.label).toBe("Speed, Fast");
  await app.waitFor("id:harness-menu-fast");
  expect(app.accessibility("id:harness-menu")?.label).toBe("Research Preview, Think longer, Fast");
  expect(app.shows("id:harness-menu >> text:Think longer")).toBe(true);
  await app.press("id:picker-speed");
  await app.waitUntil(() => app.accessibility("id:picker-speed")?.selected === false);
  expect(app.shows("id:harness-menu >> text:Think longer")).toBe(true);
  expect(app.shows("id:harness-menu-fast")).toBe(false);
});

test("the persistent button returns to the level it replaced", async () => {
  const app = await open("./PickerHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  await app.press("id:harness-menu");
  await app.press("id:harness-acp-preview");
  await app.waitFor("id:harness-menu >> text:ACP Model");
  expect(app.shows("id:picker-persistent")).toBe(false);
  await app.press("id:model-gateway/alpha");
  await pressLevel(app, "low");
  await app.waitFor("id:harness-menu >> text:Low");
  expect(app.shows("id:effort-persistent")).toBe(false);
  await app.press("id:picker-persistent");
  await app.waitFor("id:harness-menu >> text:Persistent");
  expect(app.accessibility("id:picker-persistent")?.selected).toBe(true);
  await app.press("id:picker-persistent");
  await app.waitFor("id:harness-menu >> text:Low");
});

test("dragging previews each level and commits only where it is released", async () => {
  const app = await open("./PickerHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  await app.press("id:harness-menu");
  await app.press("id:harness-agy-preview");
  await app.waitFor("id:harness-menu >> text:Low");
  const track = app.layout("id:picker-effort")!;
  await app.touch([{ id: 1, actions: [
    { type: "down", target: "id:picker-effort", position: { x: 12, y: 14 } },
    { type: "move", position: { x: track.x + track.width - 12, y: track.y + 14 } },
  ] }]);
  await app.waitFor("id:picker-level >> text:High");
  expect(app.shows("id:harness-menu >> text:Low")).toBe(true);
  await app.touch([{ id: 1, actions: [{ type: "up" }] }]);
  await app.waitFor("id:harness-menu >> text:High");
});

test("a provider's short name waits for a rest, then follows the pointer until it leaves", async () => {
  const app = await open("./PickerHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" }, clock: {} });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  await app.press("id:harness-menu");
  await app.waitFor("id:picker-card");
  const label = "id:harness-dock-label";
  const shown = () => app.viewStyle(label)?.opacity === 1;
  const names = (text: string) => app.viewStyle(`${label} >> text:${text}`)?.effectiveOpacity === 1;
  const under = (tile: string) => {
    const [name, icon] = [app.layout(label)!, app.layout(`id:${tile}`)!];
    return Math.abs(name.x + name.width / 2 - icon.x - icon.width / 2) <= 1;
  };
  app.clock!.pause();
  for (const id of ["harness-fake", "harness-agy-preview", "harness-acp-preview", "harness-agy-preview"]) {
    await app.hover(`id:${id}`);
    await app.clock!.runFor(400);
    expect(shown()).toBe(false);
  }
  await app.clock!.runFor(400);
  expect(shown()).toBe(true);
  expect(names("Gemini")).toBe(true);
  expect(under("harness-agy-preview")).toBe(true);
  await app.hover("id:harness-acp-preview");
  expect(names("ACP")).toBe(true);
  expect(names("Gemini")).toBe(false);
  expect(under("harness-acp-preview")).toBe(true);
  await app.press("id:harness-acp-preview");
  await app.clock!.runFor(1000);
  expect(names("ACP")).toBe(true);
  await app.hover("id:picker-level");
  await app.clock!.runFor(100);
  expect(shown()).toBe(true);
  await app.clock!.runFor(400);
  expect(shown()).toBe(false);
});

test("the card's star keeps the current model as a favorite without moving the reel", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:worked");
  await app.press("id:agent-menu");
  await searchModels(app, "tools-rich");
  await app.press("id:model-tools-rich");
  await app.waitFor("id:picker-card >> text:tools-rich");
  expect(app.enabled("id:agent-favorites")).toBe(false);
  const before = app.layout("id:model-tools-rich")!.x;
  await app.press("id:picker-favorite");
  await app.waitUntil(() => app.enabled("id:agent-favorites"));
  expect(app.accessibility("id:picker-favorite")?.label).toBe("Remove from favorites");
  expect(app.layout("id:model-tools-rich")!.x).toBe(before);
  await app.press("id:agent-favorites");
  await app.waitUntil(() => app.accessibility("id:agent-favorites")?.selected === true);
  await app.press("id:picker-favorite");
  await app.waitUntil(() => app.accessibility("id:agent-fake")?.selected === true);
  expect(app.enabled("id:agent-favorites")).toBe(false);
  expect(app.accessibility("id:picker-favorite")?.label).toBe("Favorite model");
  expect(app.shows("id:agent-menu >> text:tools-rich")).toBe(true);
  await dismissPicker(app);
});

test("permission lives in the picker right of speed and keeps a child within its parent's tier", async () => {
  const app = await open("./PickerHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.waitFor("id:harness-menu-logo", { timeout: 10000 });
  expect(app.shows("id:permission-menu")).toBe(false);
  await app.press("id:harness-menu");
  await app.waitFor("id:picker-card");
  const speed = app.layout("id:picker-speed")!;
  const permission = app.layout("id:permission-menu")!;
  expect(permission.x).toBe(speed.x + speed.width + 2);
  expect(permission.y).toBe(speed.y);
  expect(permission.width).toBe(permission.height);
  expect(app.accessibility("id:permission-menu")?.label).toBe("Permission, Ask every time");
  expect(app.viewStyle("id:permission-menu")?.backgroundColor).toBeFalsy();
  await app.press("id:permission-menu");
  await app.waitFor("id:permission-autoAcceptEdits");
  expect(app.enabled("id:permission-autoAcceptEdits")).toBe(true);
  expect(app.enabled("id:permission-fullAccess")).toBe(false);
  expect(app.texts()).toContain("Can't go broader than the parent chat");
  await app.press("id:permission-autoAcceptEdits");
  await app.waitFor("id:permission-autoAcceptEdits", { state: "gone" });
  await app.waitUntil(() => app.accessibility("id:permission-menu")?.label?.includes("Ask every time") === false);
  expect(app.shows("id:picker-card")).toBe(true);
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
  await app.type("id:composer-input", "Review parser changes. ");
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
  expect(app.accessibility("id:composer-input >> role:textbox")?.value).toBe("Ask tools-rich ");
});

for (const locale of ["en", "zh-CN"]) {
  test(`new chats expose the single fake agent and all its modes in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale } });
    await app.waitFor("id:agent-menu", { timeout: 10000 });
    await app.press("id:nav-new");
    await app.type("id:new-input", "preview");
    expect(app.enabled("id:new-send")).toBe(true);
    await app.press("id:new-agent-menu");
    await app.waitFor("id:new-agent-fake");
    expect(app.shows("id:new-agent-fake-claude")).toBe(false);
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
  await app.waitFor("id:picker-card");
  await dismissPicker(app);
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
    expect(texts).toContain(locale === "en" ? "Choose a model for the next message" : "选择下一条消息使用的模型");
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
  await app.waitFor("id:mention-chip-skill:/review >> text:review");
  await app.waitUntil(() => (app.storage()["composer-drafts"] ?? "").includes("/review"));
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
    await app.waitFor("id:harness-menu >> text:ACP Model");
    try {
      await app.screenshot(`app/shots/acp-effort-${locale}.png`);
    } catch (error) {
      if (!String(error).includes("a screenshot needs a real platform")) throw error;
    }
    expect(app.shows(`id:picker-level >> text:${locale === "en" ? "Default" : "默认"}`)).toBe(true);
    await pressLevel(app, "off");
    await app.waitFor("id:harness-menu >> text:Disabled");
    expect(app.shows("id:picker-level >> text:Disabled")).toBe(true);
  });
}
