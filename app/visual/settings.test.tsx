import { expect, open, test } from "nsh/test";

const shots = "app/shots/settings";

async function capture(app: Awaited<ReturnType<typeof open>>, name: string): Promise<boolean> {
  try {
    await app.screenshot(`${shots}-${name}.png`);
    return true;
  } catch (error) {
    console.log(`[settings] screenshot ${name} failed: ${String(error)}`);
    return false;
  }
}

for (const locale of ["en", "zh-CN"]) {
  test(`source control discovery in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: { locale } });
    await app.waitFor("id:sidebar", { timeout: 20000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-source-control");
    await app.waitFor("id:settings-source-control-git");
    await app.waitFor("id:settings-source-control-github");
    expect(app.texts().some((text) => /(?:Version|版本) \d+\.\d+/.test(text))).toBe(true);
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`app/shots/m7-1-source-control-after-${locale}-${theme}.png`);
    }
    await app.press("id:settings-source-control-github");
    await app.waitFor("id:github-app-sign-in");
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`app/shots/b3-github-${locale}-${theme}.png`);
    }
    await app.press("id:settings-nav-workspaces");
    await app.waitFor("id:setting-worktrees-start-from-origin");
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`app/shots/b3-worktrees-${locale}-${theme}.png`);
    }
  }, 30000);

  test(`provider overview, setup, and model tiers in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: { locale } });
    const name = locale === "en" ? "Codex Work" : "Codex Studio";
    const id = locale === "en" ? "codex_work" : "codex_studio";
    await app.waitFor("id:sidebar", { timeout: 20000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-providers");
    await app.waitFor("id:providers-group-ready >> id:provider-row-codex");
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`${shots}-providers-${locale}-${theme}.png`);
    }
    await app.setColorScheme("light");
    await app.press("id:setting-health-interval");
    await app.screenshot(`${shots}-health-menu-${locale}.png`);
    await app.keyboard.press("escape");
    await app.press("id:provider-row-codex");
    await app.waitFor("id:provider-detail-codex");
    await app.screenshot(`${shots}-provider-detail-${locale}.png`);
    await app.press("id:provider-back");
    await app.press("id:provider-add");
    await app.waitFor("id:provider-choose");
    await app.screenshot(`${shots}-provider-choose-${locale}.png`);
    await app.press("id:provider-driver-codex");
    await app.clear("id:provider-wizard-name");
    await app.type("id:provider-wizard-name", name);
    await app.waitFor(`text:${id}`);
    await app.press("id:provider-account-another");
    await app.screenshot(`${shots}-provider-account-${locale}.png`);
    await app.press("id:provider-account-same");
    await app.press("id:provider-wizard-create");
    await app.waitFor("id:provider-setup-check");
    await app.waitFor("id:provider-start-chat", { timeout: 20000 });
    await app.waitFor(`id:agent-${id}-default-model`);
    expect(app.shows("id:provider-login-terminal")).toBe(false);
    await app.screenshot(`${shots}-provider-check-${locale}.png`);
    await app.press("id:provider-wizard-finish");
    await app.waitFor(`id:provider-detail-${id}`);
    await app.press("id:provider-models");
    await app.press("id:models-newest-only");
    await app.press("id:provider-models");
    await app.waitFor(`text:${locale === "en" ? "1 main · 1 in More · 0 off" : "主列表 1 · 更多 1 · 隐藏 0"}`);
    await app.press("id:provider-models");
    await app.screenshot(`${shots}-provider-models-${locale}.png`);
    await app.press("id:settings-back");
    await app.waitFor("id:settings", { state: "gone" });
    await app.press("id:nav-new");
    await app.waitFor("id:new-agent-menu");
    await app.press("id:new-agent-menu");
    await app.press(`id:new-agent-${id}`);
    await app.waitFor("id:picker-more-models");
    expect(app.shows("id:model-gpt-5.5")).toBe(false);
    await app.screenshot(`${shots}-picker-more-collapsed-${locale}.png`);
    await app.type("id:picker-search", "gpt-5.5");
    await app.waitFor("id:model-gpt-5.5");
    await app.clear("id:picker-search");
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
    await app.press("id:settings-nav-providers");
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
  test(`environment map and list in ${locale}`, async () => {
    const app = await open("../EnvironmentHarness.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: { locale } });
    await app.waitFor("id:env-map");
    await app.press("id:env-map-node-build");
    await app.waitFor("id:env-map-details >> id:env-diagnosis-build");
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`${shots}-environment-map-${locale}-${theme}.png`);
    }
    await app.press("id:env-show-list");
    await app.waitFor("id:env-list");
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`${shots}-environment-list-${locale}-${theme}.png`);
    }
  });
}

test("live settings pages", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: {} });
  if (!(await capture(app, "00-launch"))) return;
  await app.waitFor("id:sidebar", { timeout: 20000 });
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-page-general");
  await capture(app, "01-general");
  await app.press("id:setting-locale");
  await app.waitFor("id:setting-locale-en");
  await capture(app, "02-general-select-open");
  await app.press("id:setting-locale-en");
  await app.waitFor("text:Interface language");
  for (const page of ["providers", "chat", "workspaces", "source-control", "archived", "shortcuts", "environment", "about"]) {
    await app.press(`id:settings-nav-${page}`);
    await app.waitFor(`id:settings-page-${page}`);
    await capture(app, `03-${page}`);
  }
  await app.setColorScheme("dark");
  await app.setColorScheme("light");
  await app.press("id:settings-back");
  await app.waitFor("id:settings", { state: "gone" });
  await capture(app, "06-back-to-chat");
  await app.press("id:nav-new");
  await app.waitFor("id:new-agent-menu");
  await app.press("id:new-agent-menu");
  await app.press("id:new-agent-codex");
  await app.waitFor("id:model-gpt-6-luna");
  await capture(app, "07-new-chat-model-menu");
}, 180000);

test("a disabled provider explains why an existing chat cannot continue", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 860, storage: { locale: "en" } });
  await app.waitFor("id:sidebar >> text:Fix the flaky parser test", { timeout: 20000 });
  await app.press("id:sidebar >> text:Fix the flaky parser test");
  await app.type("id:composer-input", "Check the parser again");
  await app.press("id:send");
  await app.waitFor("text:This provider is disabled. Enable it in Settings › Providers.");
  await app.screenshot(`${shots}-provider-disabled-turn.png`);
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
    ["branch", "Worktree branch naming"],
    ["commit", "Commit, pull request, and branch writing"],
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
