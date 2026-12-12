import { expect, open, test } from "nsh/test";

async function capture(app: Awaited<ReturnType<typeof open>>, path: string) {
  try {
    await app.screenshot(path);
  } catch (error) {
    if (!String(error).includes("a screenshot needs a real platform")) throw error;
  }
}

const sizes = [
  { tier: "wide", width: 1000, height: 640 },
  { tier: "compact", width: 720, height: 640 },
  { tier: "narrow", width: 420, height: 760 },
];

for (const locale of ["en", "zh-CN"]) {
  for (const theme of ["light", "dark"]) {
    for (const size of sizes) {
      test(`picker ${locale} ${theme} ${size.tier}`, async () => {
        const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: size.width, height: size.height, storage: { locale, theme } });
        await app.setViewport(size.width, size.height);
        await app.waitFor("id:agent-menu", { timeout: 10000 });
        await app.press("id:agent-menu");
        await app.waitUntil(() => app.enabled("id:agent-claude"), { timeout: 10000 });
        await app.press("id:agent-claude");
        await app.waitFor("id:model-opus");
        await app.press("id:model-opus");
        await app.waitFor("id:effort-high");
        await app.press("id:effort-high");
        await app.waitUntil(() => app.accessibility("id:effort-high")?.selected === true);
        const model = app.layout("id:model-opus")!;
        const effort = app.layout("id:effort-high")!;
        expect(size.tier === "narrow" ? effort.y > model.y + model.height : effort.x > model.x + model.width).toBe(true);
        expect(app.layout("id:picker-search")?.clipped).toBe(false);
        await capture(app, `app/shots/picker-${locale}-${theme}-${size.tier}.png`);
      }, 60000);
    }
  }
}

test("composer mention", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1000, height: 640, storage: {} });
  await app.setViewport(1280, 820);
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.type("id:composer-input", "Hand this to @tools-rich");
  await app.waitFor("id:mention-model:fake/tools-rich");
  await capture(app, `app/shots/mention-list.png`);
  await app.press("id:mention-model:fake/tools-rich");
  await app.waitFor("id:mention-chip-model:fake/tools-rich");
  await app.type("id:composer-input", "and check ");
  await capture(app, `app/shots/mention-chip.png`);
}, 60000);

test("Claude exposes older models by scrolling and by their original IDs", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", storage: { locale: "zh-CN", theme: "light" } });
  await app.setViewport(1280, 820);
  await app.waitFor("id:agent-menu", { timeout: 10000 });
  await app.press("id:agent-menu");
  await app.waitUntil(() => app.enabled("id:agent-claude"), { timeout: 10000 });
  await app.press("id:agent-claude");
  await app.waitFor("id:model-opus");
  await app.waitFor("id:picker-model-count");
  expect(app.shows("id:model-haiku >> text:Haiku 5.5")).toBe(true);
  await capture(app, "app/shots/picker-claude-start.png");
  await app.scroll("id:picker-models", 10000);
  await app.waitUntil(() => app.layout("id:model-claude-sonnet-4-6")?.clipped === false);
  await capture(app, "app/shots/picker-claude-end.png");
  await app.type("id:picker-search", "claude-opus-4-6");
  await app.waitFor("id:model-opus", { state: "gone" });
  await app.press("id:model-claude-opus-4-6");
  await app.waitFor("id:agent-menu >> text:Opus 4.6");
  expect(app.shows("id:effort-xhigh")).toBe(false);
  await app.press("id:effort-max");
  await app.waitFor("id:agent-menu >> text:最高");
  expect(app.value("id:picker-search")).toBe("claude-opus-4-6");
  await capture(app, "app/shots/picker-claude-search.png");
}, 60000);

for (const locale of ["en", "zh-CN"]) {
  test(`picker comparison ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, width: 1000, height: 640, platform: "macos", storage: { locale, theme: "light" } });
    await app.setViewport(1280, 820);
    await app.waitFor("id:agent-menu", { timeout: 10000 });
    await app.waitUntil(() => app.enabled("id:nav-new"));
    await app.press("id:nav-new");
    await app.waitFor("id:new-agent-menu");
    await app.press("id:new-agent-menu");
    await app.waitUntil(() => app.enabled("id:new-agent-claude"), { timeout: 10000 });
    await app.press("id:new-agent-claude");
    await app.waitFor("id:model-opus");
    await app.press("id:model-opus");
    await app.waitFor("id:effort-default");
    await app.press("id:effort-default");
    await app.waitUntil(() => app.accessibility("id:effort-default")?.selected === true);
    await capture(app, `app/shots/picker-fast-${locale}.png`);
    await app.press("id:model-claude-haiku-4-5-20251001");
    await app.waitFor("id:effort-high", { state: "gone" });
    expect(app.shows("id:picker-search")).toBe(true);
    expect(app.enabled("id:picker-speed-fast")).toBe(false);
    await app.hover("id:picker-speed");
    await app.waitFor(locale === "en" ? "text:This model has no fast mode." : "text:这个模型不支持快速模式。");
    await capture(app, `app/shots/picker-no-fast-${locale}.png`);
    await app.press("id:new-agent-codex");
    await app.waitFor("id:model-o9-mini");
    expect(app.enabled("id:picker-speed-fast")).toBe(false);
    expect(app.shows("id:permission-menu")).toBe(true);
    await capture(app, `app/shots/picker-other-agent-${locale}.png`);
    await app.hover("id:model-o9-mini");
    await app.press("id:favorite-o9-mini");
    await app.press("id:new-agent-claude");
    await app.hover("id:model-sonnet");
    await app.press("id:favorite-sonnet");
    expect(app.shows("id:new-agent-menu >> text:Haiku 4.5")).toBe(true);
    await app.press("id:new-agent-favorites");
    await app.waitFor("id:model-sonnet");
    await app.waitFor("id:model-o9-mini");
    await capture(app, `app/shots/picker-favorites-${locale}.png`);
    await app.press("id:new-agent-claude");
    await app.waitUntil(() => app.layout("id:model-sonnet")!.y < app.layout("id:model-opus")!.y);
    await app.hover("id:model-opus");
    await capture(app, `app/shots/picker-agent-favorites-${locale}.png`);
    await app.press("id:new-agent-favorites");
    await app.press("id:favorite-sonnet");
    await app.waitFor("id:model-sonnet", { state: "gone" });
    await app.press("id:favorite-o9-mini");
    await app.waitFor(locale === "en" ? "text:No favorites yet" : "text:还没有收藏");
    await capture(app, `app/shots/picker-no-favorites-${locale}.png`);
  }, 60000);
}

test("Claude restores its model and reasoning after a Codex round trip", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1000, height: 640, storage: { locale: "en" } });
  await app.setViewport(1280, 820);
  await app.waitFor("id:agent-menu", { timeout: 10000 });
  await app.waitUntil(() => app.enabled("id:nav-new"));
  await app.press("id:nav-new");
  await app.waitFor("id:new-agent-menu");
  await app.press("id:new-agent-menu");
  await app.waitUntil(() => app.enabled("id:new-agent-claude"), { timeout: 10000 });
  await app.press("id:new-agent-claude");
  await app.waitFor("id:model-fable");
  await app.press("id:model-fable");
  await app.waitFor("id:effort-high");
  await app.press("id:effort-high");
  await app.waitUntil(() => app.accessibility("id:effort-high")?.selected === true);
  await app.press("id:picker-speed-fast");
  await app.waitUntil(() => app.accessibility("id:picker-speed-fast")?.selected === true);
  await app.press("id:new-agent-codex");
  await app.waitFor("id:model-gpt-6-luna");
  expect(app.accessibility("id:effort-high")?.selected).toBe(true);
  await app.press("id:model-gpt-6-luna");
  await app.waitFor("id:effort-high", { state: "gone" });
  expect(app.shows("id:picker-search")).toBe(true);
  await app.press("id:new-agent-claude");
  await app.waitFor("id:model-fable");
  await app.press("id:model-fable");
  await app.waitUntil(() => app.accessibility("id:effort-high")?.selected === true);
  await app.keyboard.press("escape");
  await app.waitFor("id:picker-search", { state: "gone" });
  await app.press("id:new-agent-menu");
  await app.waitFor("id:effort-high");
  expect(app.shows("id:new-agent-menu >> text:High")).toBe(true);
  expect(app.accessibility("id:effort-high")?.selected).toBe(true);
  expect(app.accessibility("id:picker-speed-fast")?.selected).toBe(true);
}, 60000);
