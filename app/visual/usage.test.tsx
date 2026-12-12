import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`Usage with one machine in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1100, height: 900, storage: { locale } });
    await app.waitFor("id:nav-settings", { timeout: 20000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-usage");
    await app.waitFor("id:usage-total", { timeout: 10000 });
    expect(app.shows("id:usage-machine-filter")).toBe(false);
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`app/shots/usage-after-${locale}-${theme}.png`);
    }
    await app.hover("id:usage-calendar-grid");
    await app.waitFor("id:usage-chart-reading");
    await app.screenshot(`app/shots/usage-reading-${locale}.png`);
  }, 60000);
}

for (const locale of ["en", "zh-CN"]) {
  test(`the usage popup fits context and plan limits in two rows in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1000, height: 680, storage: { locale, theme: locale === "en" ? "light" : "dark" } });
    await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
    await app.press("id:nav-new");
    await app.waitFor("id:new-agent-menu");
    await app.press("id:new-agent-menu");
    await app.waitFor("id:picker-search");
    await app.type("id:picker-search", "context");
    await app.waitFor("id:model-context");
    await app.press("id:model-context");
    await app.keyboard.press("escape");
    await app.waitFor("id:picker-search", { state: "gone" });
    await app.type("id:new-input", "Check usage");
    await app.waitUntil(() => app.enabled("id:new-send"));
    await app.press("id:new-send");
    await app.waitFor("text:Context: 42000 / 200000 tokens", { timeout: 15000 });
    await app.waitFor("id:context-ring");
    await app.hover("id:context-ring");
    await app.waitFor("id:usage-card-limit-weekly");
    expect(app.layout("id:usage-card")!.height).toBeLessThanOrEqual(60);
    await app.screenshot(`app/shots/usage-card-${locale}.png`);
  }, 30000);
}

for (const locale of ["en", "zh-CN"]) {
  test(`the trend tooltip shows the total and largest series in two lines in ${locale}`, async () => {
    const app = await open("./HoverReadingFixture.tsx", { reducedMotion: true, platform: "macos", storage: { locale, theme: locale === "en" ? "light" : "dark" } });
    await app.setViewport(650, 460);
    await app.waitFor("id:sample-trend");
    await app.hover("id:sample-trend");
    await app.waitFor("id:usage-chart-reading >> text:Codex");
    expect(app.layout("id:usage-chart-reading")!.height).toBeLessThanOrEqual(52);
    await app.screenshot(`app/shots/usage-trend-sample-${locale}.png`);
    await app.hover("id:sample-status");
    await app.waitFor("id:hint-text");
    expect(app.layout("id:hint-text")!.height).toBeLessThanOrEqual(36);
    await app.screenshot(`app/shots/usage-warning-sample-${locale}.png`);
  });
}
