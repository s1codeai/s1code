import { open, test } from "nsh/test";
import { appReady } from "../LiveTestKit";

const stage = "after";
const shots = `app/shots/audit-${stage}`;
const pages = [
  ["general", "id:setting-locale"],
  ["appearance", "id:appearance-preview"],
  ["chat", "id:setting-send-key"],
  ["shortcuts", "id:settings-page-shortcuts"],
  ["agents", "id:setting-health-interval"],
  ["permissions", "id:settings-page-permissions"],
  ["browser", "id:setting-browser-access"],
  ["usage", "id:usage-total"],
  ["projects", "id:workspace-add"],
  ["git", "id:settings-source-control-github"],
  ["diffs", "id:setting-diff-layout"],
  ["worktrees", "id:worktree-cleanup-auto"],
  ["machines", "id:sharing-machine"],
  ["about", "id:about-check-updates"],
] as const;
const themes = ["light", "dark"] as const;

for (const locale of ["en", "zh-CN"]) {
  test(`every settings page in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 1400, storage: { locale } });
    await appReady(app);
    await app.screenshot(`${shots}-sidebar-${locale}.png`);
    await app.press("id:nav-settings");
    for (const [page, ready] of pages) {
      await app.press(`id:settings-nav-${page}`);
      await app.waitFor(ready);
      for (const theme of locale === "en" ? themes : themes.slice(0, 1)) {
        await app.setColorScheme(theme);
        await app.screenshot(`${shots}-${page}-${locale}-${theme}.png`);
      }
    }
  }, 180000);

  test(`machine map with remote machines in ${locale}`, async () => {
    const app = await open("../EnvironmentHarness.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: { locale } });
    await app.waitFor("id:env-map");
    for (const theme of themes) {
      await app.setColorScheme(theme);
      await app.screenshot(`${shots}-map-${locale}-${theme}.png`);
    }
    await app.press("id:env-map-node-build");
    await app.waitFor("id:env-map-details >> id:env-remote-line-build");
    await app.screenshot(`${shots}-map-selected-${locale}.png`);
    await app.press("id:machines-add");
    await app.waitFor("id:add-machine");
    await app.screenshot(`${shots}-map-add-${locale}.png`);
  }, 60000);
}

for (const locale of ["en", "zh-CN"]) {
  test(`remote-only machines and the empty state in ${locale}`, async () => {
    const app = await open("../RemoteOnlyHarness.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 1500, storage: { locale } });
    await app.waitFor("id:env-map");
    await app.waitFor("id:computer-off");
    await app.screenshot(`${shots}-remote-only-${locale}.png`);
  }, 60000);
}

for (const [name, width, height] of [["compact", 760, 800], ["narrow", 400, 820]] as const) {
  test(`sidebar footer, machines and worktrees at ${name} width`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width, height, storage: { locale: "en" } });
    await app.setViewport(width, height);
    const narrow = name === "narrow";
    await appReady(app);
    await app.waitFor(narrow ? "id:open-drawer" : "id:sidebar", { timeout: 20000 });
    if (narrow) await app.press("id:open-drawer");
    await app.waitFor("id:nav-settings");
    await app.screenshot(`${shots}-${name}-sidebar.png`);
    await app.press("id:nav-settings");
    for (const [page, ready] of pages.filter(([page]) => page === "machines" || page === "worktrees")) {
      await app.press(`id:settings-nav-${page}`);
      await app.waitFor(ready);
      await app.screenshot(`${shots}-${name}-${page}.png`);
      if (narrow) await app.press("id:settings-narrow-back");
    }
  }, 60000);
}
