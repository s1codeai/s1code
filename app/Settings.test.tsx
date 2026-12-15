import { expect, open, test } from "nsh/test";
import { missingKeys, wide } from "./LiveTestKit";

const settingsPages = ["general", "providers", "usage", "chat", "workspaces", "source-control", "archived", "shortcuts", "environment", "about"];

for (const locale of ["en", "zh-CN"]) {
  test(`every settings page renders in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale } });
    await app.waitFor("id:sidebar", { timeout: 10000 });
    await app.press("id:nav-settings");
    for (const page of settingsPages) {
      await app.press(`id:settings-nav-${page}`);
      await app.waitFor(page === "usage" ? "id:usage-page" : `id:settings-page-${page}`);
      expect(missingKeys(app.texts())).toEqual([]);
      if (page === "shortcuts") {
        expect(app.texts()).toContain(locale === "en" ? "Terminal" : "终端");
      }
      if (page === "source-control") {
        await app.waitFor("id:setting-review-guides");
        expect(app.texts()).toContain(locale === "en" ? "Review guides" : "评审导览");
        await app.waitFor("id:settings-source-control-git");
        await app.waitFor("id:settings-source-control-github");
        await app.press("id:settings-source-control-github");
        await app.waitFor("id:github-app-sign-in");
      }
    }
    await app.press("id:settings-back");
    await app.waitFor("id:settings", { state: "gone" });
    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog");
    const sourceControl = locale === "en" ? "Source control" : "源码托管";
    await app.type("id:search-command", sourceControl);
    await app.waitFor(`id:search-dialog >> text:${sourceControl}`);
    await app.keyboard.press("enter");
    await app.waitFor("id:settings-page-source-control");
    await app.waitFor("id:settings-source-control-github");
  });
}

for (const [locale, reason] of [
  ["en", "This daemon was started by hand, so restart it where you started it"],
  ["zh-CN", "这个 Daemon 是手动启动的，请在启动它的地方重启"],
] as const) {
  test(`a daemon that cannot restart itself disables Restart and says why in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale } });
    await app.waitFor("id:sidebar", { timeout: 10000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-environment");
    await app.waitFor("id:env-map");
    await app.press("id:env-local-menu");
    await app.waitFor(`text:${reason}`);
    expect(app.enabled("id:env-restart")).toBe(false);
  });
}

test("without a local environment the environments page lists only remote machines and the empty state offers a way back", async () => {
  const app = await open("./RemoteOnlyHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.waitFor("id:env-map");
  await app.waitFor("id:env-map-details >> id:env-remote-studio");
  expect(app.shows("id:env-map-node-local")).toBe(false);
  expect(app.shows("id:harness-local-details")).toBe(false);
  await app.press("id:env-show-list");
  await app.waitFor("id:env-list");
  expect(app.shows("id:harness-local-details")).toBe(false);
  await app.waitFor("id:computer-off >> text:Local environment is off");
  expect(app.shows("id:computer-off-settings")).toBe(true);
  expect(app.shows("id:computer-off-add")).toBe(true);
});

test("the environment map shows route states and opens the selected environment details", async () => {
  const app = await open("./EnvironmentHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.waitFor("id:env-map");
  const routes = [
    ["studio-tailnet-in-use", "In use"],
    ["studio-lan-standby", "Standby"],
    ["studio-internet-refused", "Sign-in refused"],
    ["build-build-lan-trying", "Connecting"],
    ["unlinked-relay-down", "Not connected"],
    ["lab-lab-lan-idle", "Not in use"],
    ["spare-offer-offered", "Not added"],
  ];
  for (const [id, label] of routes) await app.waitFor(`id:env-map-wire-${id} >> text:${label}`);
  await app.waitFor("id:connect-env-status-spare");
  expect(app.texts()).toContain("Not added · Online");
  expect(app.accessibility("id:env-show-map")?.selected).toBe(true);
  await app.press("id:env-map-node-build");
  const details = "id:env-map-details";
  await app.waitFor(`${details} >> id:env-diagnosis-build`);
  await app.waitFor(`${details} >> id:env-route-build-lan`);
  await app.waitFor(`${details} >> text:/retrying in \\d+s · attempt 3/`);
  expect(app.shows(`${details} >> id:env-remote-retry-build`)).toBe(true);
  expect(app.shows(`${details} >> id:env-route-add-build`)).toBe(true);
  expect(app.layout(details)!.y).toBeGreaterThan(app.layout("id:env-map")!.y);
  await app.press("id:env-show-list");
  await app.waitFor("id:env-list");
  await app.waitFor("id:env-map", { state: "gone" });
  await app.press("id:env-show-map");
  await app.waitFor(`${details} >> id:env-diagnosis-build`);
  await app.setViewport(480, 900);
  await app.waitFor("id:env-list");
  expect(app.shows("id:env-show-map")).toBe(false);
  await app.setViewport(wide.width, wide.height);
  await app.waitFor(`${details} >> id:env-diagnosis-build`);
});

test("an unlinked relay-only environment offers removal without a reconnect spinner", async () => {
  const app = await open("./EnvironmentHarness.tsx", { reducedMotion: true, platform: "macos", width: 480, height: 900, storage: { locale: "en" } });
  const row = "id:env-remote-unlinked";
  const status = `${row} >> id:env-remote-status-unlinked`;
  const remove = `${row} >> id:env-remote-remove-unlinked-unlinked`;
  await app.waitFor(status);
  expect(app.texts()).toContain("This environment is no longer linked to the account");
  expect(app.shows("id:env-show-map")).toBe(false);
  expect(app.shows(`${row} >> id:env-status-glyph-spin`)).toBe(false);
  expect(app.shows(`${row} >> id:env-status-glyph-destructive`)).toBe(true);
  expect(app.shows(remove)).toBe(true);
  await app.press(remove);
  await app.waitFor("id:confirm-dialog >> text:Remove Old workstation from this device?");
  expect(app.texts().some((text) => text.includes("It’s no longer on your S1 Connect account."))).toBe(true);
  await app.press("id:confirm-cancel");
  await app.waitFor("id:confirm-dialog", { state: "gone" });
  expect(app.shows(row)).toBe(true);
});

test("turning a cleanup rule on saves the number it shows without a toast", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-workspaces");
  await app.press("id:worktree-cache-idle");
  await app.waitFor("id:worktree-cache-idle-days");
  await app.press("id:settings-nav-general");
  await app.waitFor("id:settings-page-general");
  await app.press("id:settings-nav-workspaces");
  await app.waitUntil(() => app.value("id:worktree-cache-idle-days") === "8");
  expect(app.shows("id:toast")).toBe(false);
  await app.press("id:worktree-cache-idle");
  await app.waitFor("id:worktree-cache-idle-days", { state: "gone" });
  await app.press("id:settings-nav-general");
  await app.press("id:settings-nav-workspaces");
  await app.waitFor("id:worktree-cache-idle");
  expect(app.shows("id:worktree-cache-idle-days")).toBe(false);
});

test("client preferences persist, reset, and search jumps to a specific row", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.press("id:nav-settings");
  await app.press("id:setting-notify-done");
  await app.waitUntil(() => JSON.parse(app.storage().prefs ?? "{}").notifyDone === true);
  await app.press("id:settings-nav-chat");
  await app.press("id:send-mod-enter");
  await app.waitUntil(() => JSON.parse(app.storage().prefs ?? "{}").sendKey === "mod-enter");
  await app.press("id:settings-row-settings.sendKey-reset");
  await app.waitUntil(() => JSON.parse(app.storage().prefs ?? "{}").sendKey === "enter");
  expect(app.shows("id:toast")).toBe(false);
  await app.press("id:settings-nav-shortcuts");
  await app.waitFor("id:settings-page-shortcuts");
  await app.type("id:settings-search", "keep awake");
  await app.waitFor("id:settings-results");
  await app.press("id:settings-result-settings.env.keepAwake");
  await app.waitFor("id:settings-page-environment");
  expect(app.shows("id:setting-keep-awake")).toBe(true);
  await app.type("id:settings-search", "侧聊");
  await app.press("id:settings-result-settings.key.newSideChat");
  await app.waitFor("id:settings-row-settings.key.newSideChat");
  await app.type("id:settings-search", "launch arguments");
  await app.press("id:settings-result-settings.agent.launchArgs-fake");
  await app.waitFor("id:provider-detail-fake >> id:settings-row-settings.agent.launchArgs-fake");
  await app.type("id:settings-search", "默认模型");
  await app.press("id:settings-result-settings.model.default-fake");
  await app.waitFor("id:settings-row-settings.model.default-fake");
});

test("Usage follows Providers and saves and removes a price override", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.press("id:nav-settings");
  expect(app.layout("id:settings-nav-providers")!.y).toBeLessThan(app.layout("id:settings-nav-usage")!.y);
  expect(app.layout("id:settings-nav-usage")!.y).toBeLessThan(app.layout("id:settings-nav-chat")!.y);
  await app.type("id:settings-search", "price overrides");
  await app.press("id:settings-result-usage.group.prices");
  await app.waitUntil(() => app.enabled("id:usage-price-add"));
  await app.press("id:usage-price-add");
  await app.type("id:usage-price-model", "example-test-model");
  await app.type("id:usage-price-input", "1.25");
  await app.type("id:usage-price-output", "5");
  await app.type("id:usage-price-cache_read", "0");
  await app.press("id:usage-price-save");
  await app.waitFor("id:usage-price-edit");
  await app.waitFor("id:usage-price-editor", { state: "gone" });
  await app.press("id:usage-price-edit");
  await app.press("id:usage-price-remove");
  await app.waitFor("id:usage-price-edit", { state: "gone" });
  await app.press("id:settings-back");
  await app.keyboard.press("mod+k");
  await app.type("id:search-command", "Open usage");
  await app.keyboard.press("enter");
  await app.waitFor("id:usage-page");
  await app.press("id:usage-tab-summary");
  await app.waitFor("id:usage-total", { timeout: 10000 });
  await app.waitFor("id:usage-summary-today");
  await app.waitFor("id:usage-summary-week");
  await app.waitFor("id:usage-summary-month");
  await app.waitFor("id:usage-summary-limits");
  await app.press("id:usage-heat-requests");
  await app.waitFor("id:usage-calendar-grid");
  await app.press("id:usage-view-limits");
  await app.waitFor("id:usage-limits");
  expect(app.shows("id:usage-summary-today")).toBe(false);
});

test("keyboard activation closes an interactive hover card", async () => {
  const app = await open("./visual/HoverCardKeyboardFixture.tsx", { reducedMotion: true, width: 540, height: 420, platform: "web" });
  await app.keyboard.press("tab");
  await app.keyboard.press("enter");
  await app.waitFor("id:keyboard-card-action");
  await app.waitFor("id:keyboard-card-focused");
  await app.keyboard.press("enter");
  await app.waitFor("id:keyboard-card-activated");
  expect(app.shows("id:keyboard-card-action")).toBe(false);
});

test("the overview toggles a provider and a first instance skips the account step", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-providers");
  await app.waitFor("id:provider-toggle-fake");
  const enabled = app.accessibility("id:provider-toggle-fake")?.checked;
  await app.press("id:provider-toggle-fake");
  await app.waitUntil(() => app.accessibility("id:provider-toggle-fake")?.checked !== enabled);
  await app.press("id:provider-toggle-fake");
  await app.waitUntil(() => app.accessibility("id:provider-toggle-fake")?.checked === enabled);
  await app.press("id:provider-add");
  await app.press("id:provider-driver-pi");
  await app.waitFor("id:provider-setup-check");
  expect(app.shows("id:provider-account-form")).toBe(false);
  await app.press("id:provider-wizard-finish");
  await app.waitFor("id:provider-detail-pi");
  await app.press("id:provider-menu");
  await app.press("id:provider-remove");
  await app.press("id:confirm-accept");
  await app.waitFor("id:provider-row-pi", { state: "gone" });
});

test("provider pages retain the add draft and manage a custom ACP instance", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-providers");
  await app.waitFor("id:provider-row-fake");
  expect(app.shows("id:provider-detail-fake")).toBe(false);
  await app.press("id:setting-health-interval");
  await app.press("id:setting-health-interval-0");
  await app.waitFor("id:setting-health-interval >> text:Off");
  await app.press("id:setting-health-interval");
  await app.press("id:setting-health-interval-5");
  await app.waitFor("id:setting-health-interval >> text:5 min");
  await app.press("id:provider-row-fake");
  await app.waitFor("id:provider-detail-fake");
  expect(app.accessibility("id:provider-fake-auto-compact")?.checked).toBe("true");
  await app.press("id:provider-fake-auto-compact");
  await app.waitUntil(() => app.accessibility("id:provider-fake-auto-compact")?.checked === "false");
  await app.press("id:provider-fake-auto-compact");
  await app.waitUntil(() => app.accessibility("id:provider-fake-auto-compact")?.checked === "true");
  await app.press("id:provider-back");
  await app.press("id:provider-add");
  await app.press("id:provider-driver-codex");
  await app.waitFor("id:provider-setup-check");
  await app.press("id:provider-wizard-finish");
  await app.waitFor("id:provider-detail-codex");
  await app.press("id:provider-back");
  await app.press("id:provider-add");
  await app.press("id:provider-driver-codex");
  await app.clear("id:provider-wizard-name");
  await app.type("id:provider-wizard-name", "Codex Work");
  await app.waitFor("text:codex_work");
  expect(app.shows("id:provider-wizard-shadowHomePath")).toBe(false);
  await app.press("id:provider-advanced");
  await app.waitFor("id:provider-wizard-shadowHomePath");
  await app.press("id:provider-edit-id");
  await app.clear("id:provider-wizard-id");
  await app.type("id:provider-wizard-id", "!");
  expect(app.enabled("id:provider-wizard-create")).toBe(false);
  await app.press("id:provider-wizard-back");
  await app.press("id:provider-registry-custom");
  expect(app.enabled("id:provider-wizard-create")).toBe(false);
  await app.press("id:provider-wizard-back");
  await app.press("id:provider-driver-codex");
  await app.waitFor("text:!");
  expect(app.enabled("id:provider-wizard-create")).toBe(false);
  await app.press("id:provider-wizard-back");
  await app.press("id:provider-registry-custom");
  await app.clear("id:provider-wizard-name");
  await app.type("id:provider-wizard-name", "ACP Fixture");
  await app.waitFor("text:acp_fixture");
  await app.type("id:provider-wizard-binaryPath", "/usr/bin/false");
  await app.press("id:provider-wizard-back");
  await app.press("id:provider-registry-custom");
  expect(app.value("id:provider-wizard-binaryPath")).toBe("/usr/bin/false");
  await app.press("id:provider-wizard-create");
  await app.waitFor("id:provider-setup-check");
  await app.press("id:provider-wizard-finish");
  await app.waitFor("id:provider-detail-acp_fixture");
  await app.press("id:provider-enabled-acp_fixture");
  await app.waitFor("id:provider-detail-acp_fixture >> text:Disabled");
  await app.press("id:provider-models");
  await app.type("id:models-acp_fixture-search", "fixture-model");
  await app.press("id:provider-enabled-acp_fixture");
  await app.press("id:models-acp_fixture-add");
  await app.waitFor("id:model-acp_fixture-fixture-model");
  await app.press("id:model-acp_fixture-fixture-model-more");
  await app.press("id:provider-models");
  await app.waitFor("text:0 main · 1 in More · 0 off");
  await app.press("id:provider-models");
  await app.press("id:model-acp_fixture-fixture-model-off");
  await app.press("id:provider-models");
  await app.waitFor("text:0 main · 0 in More · 1 off");
  await app.press("id:provider-menu");
  await app.press("id:provider-remove");
  await app.press("id:confirm-accept");
  await app.waitFor("id:provider-row-fake");
  expect(app.shows("id:provider-row-acp_fixture")).toBe(false);
});

test("the registry confirms installation and opens an installed ACP provider", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-providers");
  await app.press("id:provider-add");
  await app.waitFor("id:provider-registry-agent-cline");
  await app.press("id:provider-registry-show-all");
  await app.waitFor("id:provider-registry-agent-vtcode");
  await app.type("id:provider-registry-search", "cline");
  await app.waitFor("id:provider-registry-agent-vtcode", { state: "gone" });
  await app.press("id:provider-registry-agent-cline");
  await app.waitFor("id:provider-registry-confirmation");
  await app.press("id:provider-registry-cancel-install");
  await app.waitFor("id:provider-registry-agent-cline >> text:Install…");
  await app.press("id:provider-registry-agent-cline");
  await app.press("id:provider-registry-install");
  await app.waitFor("id:provider-wizard-name");
  expect(app.value("id:provider-wizard-name")).toBe("Cline");
  await app.press("id:provider-wizard-back");
  expect(app.value("id:provider-registry-search")).toBe("cline");
  await app.waitFor("id:provider-registry-agent-cline >> text:Add");
  await app.press("id:provider-registry-agent-cline");
  await app.waitFor("id:provider-wizard-create");
  await app.press("id:provider-wizard-create");
  await app.waitFor("id:provider-wizard-finish");
  await app.press("id:provider-wizard-finish");
  await app.waitFor("id:provider-detail-acp_cline");
  await app.press("id:provider-back");
  await app.press("id:provider-add");
  await app.waitFor("id:provider-registry-agent-cline >> text:Added");
  await app.press("id:provider-back");
  await app.press("id:provider-row-acp_cline");
  await app.press("id:provider-menu");
  await app.press("id:provider-remove");
  await app.press("id:confirm-accept");
  await app.waitFor("id:provider-row-acp_cline", { state: "gone" });
});

for (const locale of ["en", "zh-CN"]) {
  for (const width of [390, 1100]) {
    test(`usage skeletons stand as tall as the figures they replace in ${locale} at ${width} points`, async () => {
      const app = await open("./visual/UsageLoadingFixture.tsx", { width, height: 1400, reducedMotion: true, platform: "macos", storage: { locale } });
      for (const [tab, cards] of [["summary", ["usage-summary"]], ["cost", ["usage-tokens", "usage-trend"]], ["tokens", ["usage-tokens", "usage-trend"]]] as const) {
        await app.press(`id:usage-tab-${tab}`);
        await app.waitFor("id:usage-loading");
        const heights = () => cards.map((card) => app.layout(`id:${card}`)!.height);
        const skeleton = heights();
        await app.press("id:usage-refresh");
        await app.waitFor("id:usage-total");
        expect(heights()).toEqual(skeleton);
        await app.press("id:usage-refresh");
      }
    });
  }
}

test("summary and limits remove empty subscriptions and restore reported windows", async () => {
  const app = await open("./visual/UsageLimitsFixture.tsx", { width: 390, height: 640, reducedMotion: true, platform: "web" });
  await app.waitFor("id:usage-limits-sample");
  await app.waitFor("text:Fable");
  expect(app.texts()).not.toContain("OpenCode");
  expect(app.texts()).toContain("98%");
  await app.press("id:change-allowance");
  await app.waitFor("text:5h");
  expect(app.texts()).toContain("0%");
  expect(app.texts()).toContain("65%");
  expect(app.texts()).not.toContain("Fable");
  await app.press("id:change-allowance");
  await app.waitFor("text:85%");
  expect(app.texts()).not.toContain("5h");
  await app.press("id:change-allowance");
  await app.waitFor("text:—");
  expect(app.texts()).not.toContain("0%");
  await app.press("id:change-allowance");
  await app.waitFor("id:usage-limits-sample", { state: "gone" });
  await app.waitFor("text:No active providers report plan limits.");
  expect(app.shows("id:usage-summary-limits-sample")).toBe(false);
  expect(app.texts()).not.toContain("Claude Code");
  expect(app.texts()).not.toContain("Weekly");
  await app.press("id:change-allowance");
  await app.waitFor("id:usage-limits-sample");
  await app.waitFor("text:Fable");
  expect(app.texts()).not.toContain("Checked 4 min ago");
  await app.press("id:lose-machine");
  await app.waitUntil(() => app.texts().filter((text) => text === "Checked 4 min ago").length === 2);
  expect(app.texts()).toContain("98%");
  expect(missingKeys(app.texts())).toEqual([]);
});
