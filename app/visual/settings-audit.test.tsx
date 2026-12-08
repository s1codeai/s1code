import { open, test } from "nsh/test";

const stage = "after";
const shots = `app/shots/audit-${stage}`;
const pages = ["general", "providers", "usage", "chat", "workspaces", "source-control", "diffs", "archived", "shortcuts", "environment", "sharing", "about"];
const themes = ["light", "dark"] as const;

for (const locale of ["en", "zh-CN"]) {
  test(`every settings page in ${locale}`, async () => {
    const app = await open("../App.tsx", { width: 1200, height: 1400, storage: { locale } });
    await app.waitFor("id:sidebar", { timeout: 20000 });
    await app.screenshot(`${shots}-sidebar-${locale}.png`);
    await app.press("id:nav-settings");
    for (const page of pages) {
      await app.press(`id:settings-nav-${page}`);
      await app.waitFor(page === "usage" ? "id:settings-content" : `id:settings-page-${page}`);
      await app.wait(600);
      for (const theme of locale === "en" ? themes : themes.slice(0, 1)) {
        await app.setColorScheme(theme);
        await app.screenshot(`${shots}-${page}-${locale}-${theme}.png`);
      }
    }
  }, 180000);

  test(`environment map with remote machines in ${locale}`, async () => {
    const app = await open("../EnvironmentHarness.tsx", { width: 1200, height: 860, storage: { locale } });
    await app.waitFor("id:env-map");
    for (const theme of themes) {
      await app.setColorScheme(theme);
      await app.screenshot(`${shots}-map-${locale}-${theme}.png`);
    }
    await app.press("id:env-map-node-build");
    await app.waitFor("id:env-map-details >> id:env-diagnosis-build");
    await app.screenshot(`${shots}-map-selected-${locale}.png`);
    await app.press("id:env-show-list");
    await app.waitFor("id:env-list");
    await app.screenshot(`${shots}-list-${locale}.png`);
  }, 60000);
}

for (const [name, width, height] of [["compact", 760, 800], ["narrow", 400, 820]] as const) {
  test(`sidebar footer, environments and sharing at ${name} width`, async () => {
    const app = await open("../App.tsx", { width, height, storage: { locale: "en" } });
    await app.setViewport(width, height);
    const narrow = name === "narrow";
    await app.waitFor(narrow ? "id:open-drawer" : "id:sidebar", { timeout: 20000 });
    if (narrow) await app.press("id:open-drawer");
    await app.waitFor("id:nav-settings");
    await app.screenshot(`${shots}-${name}-sidebar.png`);
    await app.press("id:nav-settings");
    for (const page of ["environment", "sharing", "workspaces"]) {
      await app.press(`id:settings-nav-${page}`);
      await app.waitFor(`id:settings-page-${page}`);
      await app.wait(600);
      await app.screenshot(`${shots}-${name}-${page}.png`);
      if (narrow) await app.press("id:settings-narrow-back");
    }
  }, 60000);
}
