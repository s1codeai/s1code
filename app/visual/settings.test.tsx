import { expect, open, test } from "nsh/test";

const shots = "app/shots/settings";

for (const locale of ["en", "zh-CN"]) {
  test(`Git accounts in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 1100, storage: { locale } });
    await app.waitFor("id:sidebar", { timeout: 20000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-git");
    await app.waitFor("id:settings-source-control-github");
    await app.waitFor("id:github-app-sign-in");
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`${shots}-git-${locale}-${theme}.png`);
    }
  }, 30000);

  test(`agent list, account page and a second account in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: { locale } });
    const id = "codex-work";
    await app.waitFor("id:sidebar", { timeout: 20000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-agents");
    await app.waitFor("id:provider-row-codex");
    await app.waitFor(`id:provider-row-${id}`);
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`${shots}-agents-${locale}-${theme}.png`);
    }
    await app.setColorScheme("light");
    await app.press("id:provider-row-codex");
    await app.waitFor("id:provider-detail-codex");
    await app.screenshot(`${shots}-agent-account-${locale}.png`);
    await app.press("id:provider-command");
    await app.waitFor("id:agent-command-codex");
    await app.screenshot(`${shots}-agent-command-${locale}.png`);
    await app.press("id:settings-subpage-back");
    await app.press("id:settings-subpage-back");
    await app.press("id:provider-add");
    await app.waitFor("id:provider-choose");
    await app.screenshot(`${shots}-agent-add-${locale}.png`);
    await app.press("id:provider-driver-codex");
    await app.waitFor("id:provider-account-another");
    await app.screenshot(`${shots}-agent-add-account-${locale}.png`);
    await app.press("id:settings-subpage-back");
    await app.press("id:settings-subpage-back");
    await app.press("id:provider-row-codex");
    await app.press("id:model-codex-gpt-5.5-tier");
    await app.press("id:model-codex-gpt-5.5-tier-more");
    await app.press("id:settings-back");
    await app.waitFor("id:settings", { state: "gone" });
    await app.press("id:nav-new");
    await app.waitFor("id:new-agent-menu");
    await app.press("id:new-agent-menu");
    await app.press("id:picker-open-search");
    await app.press("id:new-agent-codex");
    await app.waitFor("id:picker-more-models");
    expect(app.shows("id:model-gpt-5.5")).toBe(false);
    await app.press("id:picker-more-models");
    await app.waitFor("id:model-gpt-5.5");
    await app.screenshot(`${shots}-picker-more-${locale}.png`);
  }, 90000);
}

for (const locale of ["en", "zh-CN"]) {
  test(`ACP Registry and custom command in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: { locale } });
    await app.setColorScheme("light");
    await app.waitFor("id:sidebar", { timeout: 20000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-agents");
    await app.press("id:provider-add");
    await app.waitFor("id:provider-registry-agent-cline");
    await app.screenshot(`${shots}-registry-${locale}.png`);
    await app.type("id:provider-registry-search", "cline");
    await app.waitFor("id:provider-registry-agent-qwen-code", { state: "gone" });
    await app.screenshot(`${shots}-registry-search-${locale}.png`);
    await app.press("id:provider-registry-agent-cline");
    await app.waitFor("id:provider-registry-confirmation");
    await app.screenshot(`${shots}-registry-install-${locale}.png`);
    await app.press("id:provider-registry-cancel-install");
    await app.press("id:provider-registry-custom");
    await app.waitFor("id:provider-wizard-binaryPath");
    await app.screenshot(`${shots}-registry-custom-${locale}.png`);
  }, 90000);
}

for (const locale of ["en", "zh-CN"]) {
  test(`machine map in ${locale}`, async () => {
    const app = await open("../EnvironmentHarness.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: { locale } });
    await app.waitFor("id:env-map");
    await app.press("id:env-map-node-build");
    await app.waitFor("id:env-map-details >> id:env-remote-line-build");
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`${shots}-machine-map-${locale}-${theme}.png`);
    }
  });
}

test("live settings pages", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: {} });
  await app.screenshot(`${shots}-00-launch.png`);
  await app.waitFor("id:sidebar", { timeout: 20000 });
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-page-general");
  await app.screenshot(`${shots}-01-general.png`);
  await app.press("id:setting-locale");
  await app.waitFor("id:setting-locale-en");
  await app.screenshot(`${shots}-02-general-select-open.png`);
  await app.press("id:setting-locale-en");
  await app.waitFor("text:Language");
  for (const page of ["appearance", "chat", "shortcuts", "agents", "permissions", "browser", "projects", "git", "diffs", "worktrees", "machines", "about"]) {
    await app.press(`id:settings-nav-${page}`);
    await app.waitFor(`id:settings-page-${page}`);
    await app.screenshot(`${shots}-03-${page}.png`);
  }
  await app.setColorScheme("dark");
  await app.setColorScheme("light");
  await app.press("id:settings-back");
  await app.waitFor("id:settings", { state: "gone" });
  await app.screenshot(`${shots}-06-back-to-chat.png`);
  await app.press("id:nav-new");
  await app.waitFor("id:new-agent-menu");
  await app.press("id:new-agent-menu");
  await app.press("id:new-agent-codex");
  await app.waitFor("id:model-gpt-6-luna");
  await app.screenshot(`${shots}-07-new-chat-model-menu.png`);
}, 180000);

test("a disabled agent explains why an existing chat cannot continue", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: { locale: "en" } });
  await app.waitFor("id:sidebar >> text:Fix the flaky parser test", { timeout: 20000 });
  await app.press("id:sidebar >> text:Fix the flaky parser test");
  await app.type("id:composer-input", "Check the parser again");
  await app.press("id:send");
  await app.waitFor("text:This agent is turned off. Turn it on in Settings › Agents.");
  await app.screenshot(`${shots}-agent-disabled-turn.png`);
}, 60000);

test("Git settings and commands precede matching conversation titles in search", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: { locale: "en" } });
  const collision = "git github branch commit conversation 16";
  await app.waitFor(`id:sidebar >> text:${collision}`);
  await app.press(`id:sidebar >> text:${collision}`);
  await app.waitFor(`id:thread-title >> text:${collision}`);
  for (const [query, setting] of [
    ["git", "Git"],
    ["github", "GitHub"],
    ["branch", "Branch names"],
    ["commit", "Commit style"],
  ] as const) {
    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog");
    await app.type("id:search-command", query);
    await app.waitFor("id:search-dialog >> text:Git settings");
    await app.waitFor("id:search-dialog >> text:Git commands");
    await app.waitFor(`id:search-dialog >> text:${setting}`);
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`app/shots/b3-search-${query}-${theme}.png`);
    }
    await app.keyboard.press("enter");
    await app.waitFor("id:settings");
    await app.press("id:settings-back");
    await app.waitFor("id:settings", { state: "gone" });
  }
}, 30000);
