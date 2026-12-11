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
        const app = await open("../App.tsx", { reducedMotion: true, width: size.width, height: size.height, storage: { locale, theme } });
        await app.waitFor("id:agent-menu", { timeout: 10000 });
        await app.press("id:agent-menu");
        await app.waitFor("id:picker-search");
        await app.wait(300);
        await capture(app, `app/shots/picker-${locale}-${theme}-${size.tier}.png`);
      }, 60000);
    }
  }
}

test("composer mention", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, width: 1000, height: 640, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.type("id:composer-input", "Hand this to @tools-rich");
  await app.waitFor("id:mention-model:fake/tools-rich");
  await capture(app, `app/shots/mention-list.png`);
  await app.press("id:mention-model:fake/tools-rich");
  await app.type("id:composer-input", "and check ");
  await app.wait(300);
  await capture(app, `app/shots/mention-chip.png`);
}, 60000);

for (const locale of ["en", "zh-CN"]) {
  test(`picker comparison ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, width: 1000, height: 640, platform: "macos", storage: { locale, theme: "light" } });
    await app.waitFor("id:agent-menu", { timeout: 10000 });
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.waitFor("id:new-agent-claude");
    await app.press("id:new-agent-claude");
    await app.press("id:model-opus");
    await app.waitFor("id:picker-search", { state: "gone" });
    await app.press("id:new-agent-menu");
    await capture(app, `app/shots/picker-fast-${locale}.png`);
    await app.press("id:model-haiku");
    await app.waitFor("id:picker-search", { state: "gone" });
    await app.press("id:new-agent-menu");
    expect(app.enabled("id:picker-speed-fast")).toBe(false);
    await app.hover("id:picker-speed");
    await app.waitFor(locale === "en" ? "text:This model has no fast mode." : "text:这个模型不支持快速模式。");
    await capture(app, `app/shots/picker-no-fast-${locale}.png`);
    await app.press("id:new-agent-codex");
    expect(app.shows("id:permission-menu")).toBe(true);
    await capture(app, `app/shots/picker-other-agent-${locale}.png`);
    await app.hover("id:model-o9-mini");
    await app.press("id:favorite-o9-mini");
    await app.press("id:new-agent-claude");
    await app.hover("id:model-sonnet");
    await app.press("id:favorite-sonnet");
    expect(app.shows("id:new-agent-menu >> text:Haiku")).toBe(true);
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
  const app = await open("../App.tsx", { reducedMotion: true, width: 1000, height: 640, storage: { locale: "en" } });
  await app.waitFor("id:agent-menu", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.press("id:new-agent-claude");
  await app.press("id:model-sonnet");
  await app.waitFor("id:picker-search", { state: "gone" });
  await app.press("id:new-agent-menu");
  await app.press("id:effort-high");
  await app.press("id:picker-speed-fast");
  await app.press("id:new-agent-codex");
  await app.press("id:model-gpt-6-luna");
  await app.waitFor("id:picker-search", { state: "gone" });
  await app.press("id:new-agent-menu");
  await app.press("id:new-agent-claude");
  await app.press("id:model-sonnet");
  await app.waitFor("id:picker-search", { state: "gone" });
  await app.press("id:new-agent-menu");
  expect(app.shows("id:new-agent-menu-effort")).toBe(true);
  expect(app.accessibility("id:picker-speed-fast")?.selected).toBe(true);
}, 60000);
