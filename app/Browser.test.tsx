import { expect, open, test } from "nsh/test";
import { missingKeys, wide } from "./LiveTestKit";

for (const locale of ["en", "zh-CN"]) {
  test(`the desktop browser mounts a local WebView, restores a tab and closes locally in ${locale}`, async () => {
    const app = await open("./App.tsx", { platform: "macos", reducedMotion: true, ...wide, storage: { locale } });
    await app.waitFor("id:worked", { timeout: 10000 });
    await app.press("id:details-browser");
    await app.waitFor("id:browser-address");
    await app.type("id:browser-address", "https://example.invalid/test");
    await app.keyboard.press("enter");
    const surface = "id:browser-panel >> id:browser-surface";
    await app.waitFor(surface);
    expect(app.accessibility(surface)?.label).toBe(locale === "en" ? "Browser" : "浏览器");
    expect(app.layout(surface)?.height).toBeGreaterThan(0);
    await app.waitFor("id:browser-location");
    await app.press("id:workbench-add-trigger");
    await app.waitFor("id:add-files");
    await app.press("id:add-files");
    await app.waitFor("id:files-panel");
    await app.keyboard.press("mod+w");
    await app.waitFor("id:browser-location");
    expect(app.texts().some((text) => text.includes("example.invalid"))).toBe(true);
    await app.keyboard.press("mod+w");
    await app.waitFor("id:browser-panel", { state: "gone" });
    expect(app.count("id:workbench")).toBe(0);
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

test("hiding a browser shows a floating WebView and closing the tab removes both surfaces", async () => {
  const app = await open("./App.tsx", { platform: "macos", reducedMotion: true, ...wide });
  await app.waitFor("id:worked", { timeout: 10000 });
  await app.press("id:toggle-workbench");
  await app.waitFor("id:launch-browser");
  await app.press("id:launch-browser");
  await app.waitFor("id:browser-address");
  await app.type("id:browser-address", "localhost:3000/review");
  await app.keyboard.press("enter");
  await app.waitFor("id:browser-location");
  const tab = "id:workbench >> text:http://localhost:3000/review";
  await app.waitFor(tab);
  await app.press("id:close-workbench");
  await app.waitFor("id:browser-mini >> id:browser-surface");
  expect(app.shows("id:browser-panel")).toBe(false);
  await app.press("id:browser-mini-expand");
  await app.waitFor("id:browser-location");
  await app.waitFor("id:browser-mini", { state: "gone" });
  await app.press("id:browser-more");
  await app.waitFor("id:browser-open-incognito");
  await app.press("id:browser-open-incognito");
  await app.waitFor("id:browser-address");
  await app.keyboard.press("mod+w");
  await app.waitFor("id:browser-location");
  expect(app.texts().some((text) => text.includes("localhost:3000"))).toBe(true);
  await app.rightClick(tab);
  await app.waitFor("id:tab-menu-close");
  await app.press("id:tab-menu-close");
  await app.waitFor("id:workbench", { state: "gone" });
  expect(app.count("id:browser-surface")).toBe(0);
  expect(app.count("id:browser-mini")).toBe(0);
});

for (const locale of ["en", "zh-CN"]) {
  test(`the machine menu opens localhost elsewhere and keeps the mapped port in its menu in ${locale}`, async () => {
    const app = await open("./BrowserHarness.tsx", { platform: "macos", reducedMotion: true, ...wide, storage: { locale } });
    await app.waitFor("id:browser-machine");
    expect(app.count("id:browser-mapped")).toBe(0);
    await app.press("id:browser-machine");
    await app.waitFor("id:browser-machine-studio");
    expect(app.enabled("id:browser-machine-studio")).toBe(true);
    expect(app.enabled("id:browser-machine-build")).toBe(false);
    expect(app.enabled("id:browser-machine-viewer")).toBe(false);
    expect(app.count("id:browser-copy-mapped")).toBe(0);
    await app.press("id:browser-machine-studio");
    await app.waitFor("id:chosen >> text:studio");
    await app.waitFor("id:browser-machine-studio", { state: "gone" });
    await app.waitFor("id:browser-mapped");
    await app.press("id:browser-machine");
    await app.waitFor("id:browser-copy-mapped");
    await app.press("id:browser-copy-mapped");
    await app.waitUntil(() => app.clipboard() === "127.0.0.1:52000");
    expect(missingKeys(app.texts())).toEqual([]);
  });
}
