import { expect, open, test } from "nsh/test";
import { missingKeys, wide } from "./LiveTestKit";

const desktops = ["macos", "windows", "linux"] as const;
const settingsPages = ["general", "appearance", "chat", "shortcuts", "agents", "permissions", "browser", "usage", "projects", "git", "diffs", "worktrees", "machines", "about"];

for (const platform of desktops) {
  for (const locale of ["en", "zh-CN"]) {
    test(`every settings page renders in ${locale} on ${platform}`, async () => {
      const app = await open("./App.tsx", { reducedMotion: true, platform, ...wide, storage: { locale } });
      await app.waitFor("id:sidebar", { timeout: 10000 });
      await app.press("id:nav-settings");
      for (const page of settingsPages) {
        await app.press(`id:settings-nav-${page}`);
        await app.waitFor(page === "usage" ? "id:usage-page" : `id:settings-page-${page}`);
        expect(missingKeys(app.texts())).toEqual([]);
        if (page === "shortcuts") {
          expect(app.texts()).toContain(locale === "en" ? "Terminal" : "终端");
        }
        if (page === "git") {
          expect(app.texts()).toContain(locale === "en" ? "Review guides" : "评审导览");
          await app.waitFor("id:settings-source-control-github");
          await app.waitFor("id:github-app-sign-in");
        }
      }
      await app.press("id:settings-back");
      await app.waitFor("id:settings", { state: "gone" });
      await app.keyboard.press("mod+k");
      await app.waitFor("id:search-dialog");
      await app.type("id:search-command", locale === "en" ? "source control" : "源码托管");
      await app.waitFor("id:search-dialog >> text:Git");
      await app.keyboard.press("enter");
      await app.waitFor("id:settings-page-git");
      await app.waitFor("id:settings-source-control-github");
    });
  }
}

for (const [locale, reason] of [
  ["en", "s1code was started by hand here, so restart it where you started it"],
  ["zh-CN", "这里的 s1code 是手动启动的，请在启动它的地方重启"],
] as const) {
  test(`a daemon that cannot restart itself disables Restart and says why in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale } });
    await app.waitFor("id:sidebar", { timeout: 10000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-machines");
    await app.waitFor("id:env-map-details");
    await app.waitFor(`text:${reason}`);
    await app.press("id:env-remote-menu-local");
    await app.waitFor("id:env-restart");
    expect(app.enabled("id:env-restart")).toBe(false);
  });
}

for (const platform of desktops) {
  test(`a desktop explains what to turn on before it can make a link for another computer on ${platform}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform, ...wide, storage: { locale: "en" } });
    await app.waitFor("id:sidebar", { timeout: 10000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-machines");
    await app.waitFor("id:env-local-switch");
    await app.press("id:machines-add");
    await app.waitFor("id:add-machine");
    await app.press("id:add-machine-way-link");
    await app.press("id:add-machine-make-link");
    await app.waitFor("id:add-machine-unreachable");
    expect(app.shows("id:add-machine-invite-copy")).toBe(false);
    await app.press("id:add-machine-dismiss");
    await app.waitFor("id:add-machine-link-form");
    await app.press("id:add-machine-dismiss");
    await app.waitFor("id:add-machine", { state: "gone" });
    await app.waitFor("id:way-lan >> id:sharing-network");
    expect(missingKeys(app.texts())).toEqual([]);
  });

  for (const [locale, portReason, hostReason] of [
    ["en", "Enter a port between 1 and 65535.", "Check the address. It looks like 203.0.113.10 or server.example.com."],
    ["zh-CN", "请输入 1 到 65535 之间的端口号。", "地址格式不对，应类似 203.0.113.10 或 server.example.com。"],
  ] as const) {
    test(`the SSH form checks what was typed and keeps it while another way is open in ${locale} on ${platform}`, async () => {
      const app = await open("./App.tsx", { reducedMotion: true, platform, ...wide, storage: { locale } });
      await app.waitFor("id:sidebar", { timeout: 10000 });
      await app.press("id:nav-settings");
      await app.press("id:settings-nav-machines");
      await app.press("id:machines-add");
      await app.waitFor("id:add-machine-ssh");
      expect(missingKeys(app.texts())).toEqual([]);
      expect(app.enabled("id:add-machine-submit")).toBe(false);
      const height = app.layout("id:add-machine-ssh")!.y;
      await app.type("id:add-machine-host", "me@-server");
      expect(app.enabled("id:add-machine-submit")).toBe(true);
      await app.type("id:add-machine-port", "65536");
      await app.waitFor(`id:add-machine >> text:${portReason}`);
      expect(app.enabled("id:add-machine-submit")).toBe(false);
      await app.press("id:add-machine-way-link");
      await app.waitFor("id:add-machine-ssh", { state: "gone" });
      await app.type("id:add-machine-link", "example.test");
      await app.waitFor("id:add-machine-code");
      expect(app.enabled("id:add-machine-submit")).toBe(false);
      await app.press("id:add-machine-way-ssh");
      await app.waitFor(`id:add-machine >> text:${portReason}`);
      expect(app.shows("id:add-machine-code")).toBe(false);
      await app.clear("id:add-machine-port");
      await app.waitFor("id:add-machine-error", { state: "gone" });
      expect(app.layout("id:add-machine-ssh")!.y).toBe(height);
      await app.press("id:add-machine-submit");
      await app.waitFor(`id:add-machine >> text:${hostReason}`);
      await app.press("id:add-machine-dismiss");
      await app.waitFor("id:add-machine", { state: "gone" });
    });
  }
}

test("without this computer the map lists only remote machines and the empty state offers a way back", async () => {
  const app = await open("./RemoteOnlyHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.waitFor("id:env-map-node-studio");
  await app.waitFor("id:env-map-details >> id:env-remote-studio");
  expect(app.shows("id:env-map-node-local")).toBe(false);
  await app.waitFor("id:computer-off >> text:This computer is off");
  expect(app.shows("id:computer-off-settings")).toBe(true);
  expect(app.shows("id:computer-off-add")).toBe(true);
  expect(app.shows("id:machines-add")).toBe(true);
});

test("the machine map shows one link per machine and opens the chosen machine below it", async () => {
  const app = await open("./EnvironmentHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.waitFor("id:env-map");
  for (const link of ["local-up", "studio-up", "build-trying", "unlinked-down", "travel-refused", "lab-off"]) await app.waitFor(`id:env-map-wire-${link}`);
  await app.waitFor("id:env-account-group >> id:connect-env-status-spare");
  expect(app.shows("id:env-map-node-local >> text:Notebook")).toBe(true);
  expect(app.shows("id:env-remote-local >> text:Notebook")).toBe(true);
  expect(app.shows("id:env-remote-local >> text:Online")).toBe(true);
  await app.press("id:env-map-node-build");
  const details = "id:env-map-details";
  await app.waitFor(`${details} >> id:env-remote-line-build >> text:Reconnecting…`);
  expect(app.accessibility("id:env-remote-line-build")?.description).toBe("Reconnecting: Address not found");
  expect(app.shows("id:env-diagnosis-build")).toBe(false);
  await app.waitFor(`${details} >> id:env-ways-build >> id:way-lan`);
  expect(app.shows(`${details} >> id:env-remote-retry-build`)).toBe(true);
  await app.press("id:ways-add");
  await app.waitFor("id:ways-add-ssh");
  await app.keyboard.press("escape");
  await app.waitFor("id:ways-add-ssh", { state: "gone" });
  expect(app.layout(details)!.y).toBeGreaterThan(app.layout("id:env-map")!.y);
  await app.press("id:env-map-node-studio");
  await app.waitFor(`${details} >> id:env-ways-studio >> id:way-tailnet >> text:In use`);
  await app.setViewport(480, 900);
  await app.waitFor("id:env-map-wire-studio-up", { state: "gone" });
  await app.waitFor("id:env-map-node-studio");
  await app.setViewport(wide.width, wide.height);
  await app.waitFor("id:env-map-wire-studio-up");
});

test("a crowded map can be searched and Escape clears the search first", async () => {
  const app = await open("./CrowdedMapHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.type("id:env-map-search", "render");
  await app.waitFor("id:env-map >> text:1/1");
  await app.keyboard.press("enter");
  await app.waitFor("id:env-map-details >> id:env-remote-crowd-0");
  await app.clear("id:env-map-search");
  await app.type("id:env-map-search", "missing");
  await app.waitFor("id:env-map >> text:No match");
  await app.keyboard.press("escape");
  await app.waitFor("id:env-map-count", { state: "gone" });
  expect(app.shows("id:env-remote-crowd-0")).toBe(true);
});

test("a machine reached in several ways lists each way with its own state and never offers to remove the last one", async () => {
  const app = await open("./EnvironmentHarness.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.press("id:env-map-node-studio");
  const ways = "id:env-ways-studio";
  await app.waitFor(`${ways} >> id:way-tailnet >> text:In use`);
  for (const [way, state] of [["way-ssh", "Ready"], ["way-connect", "Ready"], ["way-lan", "Connection timed out"], ["way-public", "Sign-in expired"]] as const) {
    await app.waitFor(`${ways} >> id:${way} >> text:${state}`);
  }
  await app.press("id:way-ssh-menu");
  await app.waitFor("id:way-ssh-first");
  expect(app.shows("id:way-ssh-remove")).toBe(true);
  await app.keyboard.press("escape");
  await app.waitFor("id:way-ssh-first", { state: "gone" });
  await app.press("id:env-map-node-build");
  await app.press("id:env-ways-build >> id:way-lan-menu");
  await app.waitFor("id:way-lan-copy");
  expect(app.shows("id:way-lan-remove")).toBe(false);
  expect(app.shows("id:way-lan-first")).toBe(false);
  expect(app.shows("id:ways-grip-lan")).toBe(false);
});

test("connections move by their handle or the whole row, and an order that is refused goes back and marks the handle", async () => {
  const app = await open("./EnvironmentHarness.tsx", { reducedMotion: false, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.press("id:env-map-node-studio");
  await app.waitFor("id:way-tailnet >> text:In use");
  const shown = () => ["tailnet", "ssh", "connect", "lan", "public"].toSorted((a, b) => app.layout(`id:way-${a}`)!.y - app.layout(`id:way-${b}`)!.y);
  const before = shown();
  expect(before).toEqual(["tailnet", "ssh", "connect", "lan", "public"]);
  const height = app.layout("id:way-ssh")!.height;
  for (const [held, way] of [["id:ways-grip-connect", "connect"], ["id:way-lan", "lan"]] as const) {
    await app.drag(held, { y: -2 * height });
    await app.waitFor(`id:ways-grip-${way}-failed`);
    await app.waitUntil(() => shown().join() === before.join());
  }
});

test("a machine with S1 Connect off waits quietly, and one that removed this device offers to ask again", async () => {
  const app = await open("./EnvironmentHarness.tsx", { reducedMotion: true, platform: "macos", width: 480, height: 900, storage: { locale: "en" } });
  await app.press("id:env-map-node-unlinked");
  const row = "id:env-remote-unlinked";
  await app.waitFor(`${row} >> id:env-remote-status-unlinked`);
  expect(app.shows(`${row} >> text:S1 Connect is off there`)).toBe(true);
  expect(app.shows(`${row} >> id:env-status-glyph-spin`)).toBe(false);
  expect(app.shows(`${row} >> id:env-status-glyph-idle`)).toBe(true);
  expect(app.shows("id:env-remote-request-unlinked")).toBe(false);
  await app.press("id:env-remote-menu-unlinked");
  await app.press("id:env-remote-forget-unlinked");
  await app.waitFor("id:confirm-dialog >> text:Remove Old workstation?");
  await app.press("id:confirm-cancel");
  await app.waitFor("id:confirm-dialog", { state: "gone" });
  expect(app.shows(row)).toBe(true);
  await app.press("id:env-map-node-travel");
  const removed = "id:env-remote-travel";
  await app.waitFor(`${removed} >> text:This device was removed`);
  expect(app.shows(`${removed} >> id:env-status-glyph-warning`)).toBe(true);
  expect(app.shows("id:env-remote-request-travel")).toBe(true);
  expect(app.shows("id:env-remote-retry-travel")).toBe(false);
});

test("cleanup rules live on their own page and survive leaving it", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-worktrees");
  await app.waitUntil(() => app.accessibility("id:worktree-cleanup-auto")?.checked === "true");
  await app.press("id:worktree-cleanup-rules");
  await app.press("id:worktree-cleanup-done-days");
  await app.press("id:worktree-cleanup-done-days-7");
  await app.waitFor("id:worktree-cleanup-done-days >> text:After 7 days");
  await app.press("id:settings-subpage-back");
  await app.waitFor("id:worktree-cleanup-rules >> text:5 rules on");
  await app.press("id:worktree-cleanup-rules");
  await app.press("id:worktree-cleanup-done-days");
  await app.press("id:worktree-cleanup-done-days-never");
  await app.waitFor("id:worktree-cleanup-done-days >> text:Never");
});

test("client preferences persist and search jumps to a specific row", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.press("id:nav-settings");
  await app.press("id:setting-notify-done");
  await app.waitUntil(() => JSON.parse(app.storage().prefs ?? "{}").notifyDone === true);
  await app.press("id:settings-nav-chat");
  await app.press("id:send-mod-enter");
  await app.waitUntil(() => JSON.parse(app.storage().prefs ?? "{}").sendKey === "mod-enter");
  await app.press("id:settings-nav-shortcuts");
  await app.waitFor("id:settings-page-shortcuts");
  await app.type("id:settings-search", "keep awake");
  await app.waitFor("id:settings-results");
  await app.press("id:settings-result-settings.env.keepAwake");
  await app.waitFor("id:settings-page-machines");
  expect(app.shows("id:setting-keep-awake")).toBe(true);
  await app.type("id:settings-search", "local network");
  await app.press("id:settings-result-route.lan");
  await app.waitFor("id:way-lan >> id:sharing-network");
  await app.type("id:settings-search", "侧聊");
  await app.press("id:settings-result-settings.key.newSideChat");
  await app.waitFor("id:settings-row-settings.key.newSideChat");
  await app.type("id:settings-search", "launch arguments");
  await app.press("id:settings-result-settings.agent.launchArgs-fake");
  await app.waitFor("id:agent-command-fake >> id:settings-row-settings.agent.launchArgs-fake");
  await app.type("id:settings-search", "默认模型");
  await app.press("id:settings-result-settings.model.default-fake");
  await app.waitFor("id:settings-row-settings.model.default-fake");
});

test("Usage sits with the agent pages and saves and removes a price override", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: {} });
  await app.waitFor("id:sidebar", { timeout: 10000 });
  await app.press("id:nav-settings");
  expect(app.layout("id:settings-nav-agents")!.y).toBeLessThan(app.layout("id:settings-nav-usage")!.y);
  expect(app.layout("id:settings-nav-usage")!.y).toBeLessThan(app.layout("id:settings-nav-projects")!.y);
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

test("the agents page switches an agent off and on and pauses background checks", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-agents");
  await app.waitFor("id:provider-toggle-fake");
  const enabled = app.accessibility("id:provider-toggle-fake")?.checked;
  await app.press("id:provider-toggle-fake");
  await app.waitUntil(() => app.accessibility("id:provider-toggle-fake")?.checked !== enabled);
  await app.press("id:provider-toggle-fake");
  await app.waitUntil(() => app.accessibility("id:provider-toggle-fake")?.checked === enabled);
  await app.press("id:setting-health-interval");
  await app.press("id:setting-health-interval-0");
  await app.waitFor("id:setting-health-interval >> text:Off");
  await app.press("id:setting-health-interval");
  await app.press("id:setting-health-interval-5");
  await app.waitFor("id:setting-health-interval >> text:Every 5 minutes");
  await app.press("id:provider-row-fake");
  await app.waitFor("id:provider-detail-fake");
  await app.press("id:provider-command");
  await app.waitFor("id:agent-command-fake");
  expect(app.accessibility("id:provider-fake-auto-compact")?.checked).toBe("true");
  await app.press("id:provider-fake-auto-compact");
  await app.waitUntil(() => app.accessibility("id:provider-fake-auto-compact")?.checked === "false");
  await app.press("id:provider-fake-auto-compact");
  await app.waitUntil(() => app.accessibility("id:provider-fake-auto-compact")?.checked === "true");
  await app.press("id:settings-subpage-back");
  await app.waitFor("id:provider-detail-fake");
  await app.press("id:settings-subpage-back");
  await app.waitFor("id:provider-row-fake");
});

test("your own command becomes an agent with its own switch, models and removal", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-agents");
  await app.press("id:provider-add");
  await app.press("id:provider-registry-custom");
  await app.waitFor("id:provider-custom-form");
  expect(app.enabled("id:provider-wizard-create")).toBe(false);
  await app.type("id:provider-wizard-name", "ACP Fixture");
  expect(app.enabled("id:provider-wizard-create")).toBe(false);
  await app.type("id:provider-wizard-binaryPath", "/usr/bin/false");
  await app.press("id:provider-wizard-create");
  await app.waitFor("id:provider-detail-acp_fixture");
  await app.press("id:provider-enabled-acp_fixture");
  await app.waitUntil(() => app.accessibility("id:provider-enabled-acp_fixture")?.checked === "false");
  await app.press("id:provider-enabled-acp_fixture");
  await app.type("id:models-acp_fixture-search", "fixture-model");
  await app.press("id:models-acp_fixture-add");
  await app.waitFor("id:model-acp_fixture-fixture-model-shown");
  await app.waitFor("text:1 of 1 in the picker");
  await app.press("id:model-acp_fixture-fixture-model-shown");
  await app.waitFor("text:0 of 1 in the picker");
  await app.press("id:provider-rename");
  await app.clear("id:provider-display-name");
  await app.type("id:provider-display-name", "Renamed Fixture");
  await app.keyboard.press("enter");
  await app.waitFor("id:provider-detail-acp_fixture >> text:Renamed Fixture");
  await app.press("id:provider-remove");
  await app.press("id:confirm-accept");
  await app.waitFor("id:provider-row-fake");
  await app.waitFor("id:provider-row-acp_fixture", { state: "gone" });
});

test("the registry confirms installation and opens the installed agent", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" } });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-agents");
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
  await app.waitFor("id:provider-detail-acp_cline");
  await app.press("id:settings-subpage-back");
  await app.press("id:provider-add");
  await app.waitFor("id:provider-registry-agent-cline >> text:Added");
  await app.press("id:settings-subpage-back");
  await app.press("id:provider-row-acp_cline");
  await app.press("id:provider-remove");
  await app.press("id:confirm-accept");
  await app.waitFor("id:provider-row-acp_cline", { state: "gone" });
});

for (const locale of ["en", "zh-CN"]) {
  for (const width of [390, 620, 1100]) {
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
  await app.waitFor("text:No agents report plan limits.");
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
