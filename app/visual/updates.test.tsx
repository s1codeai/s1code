import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`an app update shows in the sidebar card without providers in ${locale}`, async () => {
    const offer = JSON.stringify({ stable: { kind: "package", version: "0.2.0", build: 42 } });
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 820,
      storage: { locale, "app-updater-fixture": offer } });
    await app.waitFor("id:sidebar-updates", { timeout: 20000 });
    await app.hover("id:sidebar-updates");
    await app.waitFor("id:updates-card");
    await app.waitFor("id:updates-notice-popover");
    expect(app.texts().some((text) => text.includes("0.2.0"))).toBe(true);
    expect(app.shows("id:updates-notice-popover >> text:Fake Agent")).toBe(false);
    expect(app.shows("id:confirm-dialog")).toBe(false);
    await app.setColorScheme("light");
    await app.screenshot(`app/shots/updates-after-app-${locale}.png`);
    await app.setColorScheme("dark");
    await app.screenshot(`app/shots/updates-after-app-dark-${locale}.png`);
  }, 30000);

  test(`provider updates and a retained failure in ${locale}`, async () => {
    const options = { width: 1200, height: 820, storage: { locale } };
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", ...options });
    const shot = (name: string) => app.screenshot(`app/shots/updates-after-${name}-${locale}.png`);
    const group = locale === "en" ? "Updates" : "更新";
    const checkSwitch = "id:setting-agent-update-checks";
    const interval = "id:setting-health-interval";
    const failure = locale === "en" ? "The update command exited with code 7." : "更新命令退出，退出码为 7。";
    const agent = "id:update-agent-local-fake";
    await app.waitFor("id:nav-settings", { timeout: 20000 });
    await app.setColorScheme("light");
    await app.press("id:nav-search");
    await app.waitFor("id:search-dialog");
    await app.type("id:search-command", locale === "en" ? "update" : "更新");
    await app.waitFor(`id:search-dialog >> text:${locale === "en" ? "Check for updates" : "检查更新"}`);
    await shot("search");
    await app.clear("id:search-command");
    await app.keyboard.press("escape");
    await app.waitFor("id:search-dialog", { state: "gone" });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-machines");
    await app.waitFor("id:env-status");
    await shot("machines");
    await app.press("id:settings-nav-agents");
    await app.waitFor("id:agent-update-fake");
    await app.waitFor(`id:settings-agent-updates-group >> text:${group}`);
    await app.waitFor("id:settings-nav-agents >> text:1");
    await shot("agents-available");
    await app.press("id:agent-update-fake");
    await app.waitFor("id:agent-update-fake-failed");
    await shot("agents");
    await app.setColorScheme("dark");
    await shot("agents-dark");
    await app.setColorScheme("light");
    await app.press("id:provider-row-fake");
    await app.waitFor("id:provider-detail-fake");
    await app.waitFor(`id:settings-agent-updates-group >> text:${group}`);
    await app.waitFor(`${agent} >> text:${failure}`);
    await shot("agent-detail");
    expect(app.shows(`${agent} >> text:fake-agent`)).toBe(false);
    await app.press("id:settings-subpage-back");
    await app.waitFor(checkSwitch);
    await app.scroll("id:settings-page-scroll", 1000);
    await app.waitFor(`text:${locale === "en" ? "Check for agent updates" : "检查智能体更新"}`);
    expect(app.accessibility(checkSwitch)?.checked).toBe("true");
    await shot("agents-health");
    await app.press(checkSwitch);
    await app.waitUntil(() => app.accessibility(checkSwitch)?.checked === "false");
    await app.press(interval);
    await app.press(`${interval}-15`);
    const fifteen = locale === "en" ? "Every 15 minutes" : "每 15 分钟";
    await app.waitFor(`${interval} >> text:${fifteen}`);
    expect(app.accessibility(checkSwitch)?.checked).toBe("false");
    await app.setViewport(400, 820);
    await app.waitFor("id:settings-narrow-back");
    await app.scroll("id:settings-page-scroll", 1000);
    await app.setColorScheme("dark");
    await shot("agents-health-narrow-dark");
    await app.setColorScheme("light");
    await app.setViewport(options.width, options.height);
    await app.waitFor("id:settings-nav-about");
    await app.press("id:settings-nav-about");
    await app.waitFor("id:about-check-updates");
    await shot("about");

    const reopened = await open("../App.tsx", { reducedMotion: true, platform: "macos", ...options });
    await reopened.waitFor("id:nav-settings");
    await reopened.press("id:nav-settings");
    await reopened.press("id:settings-nav-agents");
    await reopened.waitFor(`${interval} >> text:${fifteen}`);
    expect(reopened.accessibility(checkSwitch)?.checked).toBe("false");
    await reopened.press(checkSwitch);
    await reopened.waitUntil(() => reopened.accessibility(checkSwitch)?.checked === "true");
    await reopened.press(interval);
    await reopened.press(`${interval}-5`);
    await reopened.waitFor(`${interval} >> text:${locale === "en" ? "Every 5 minutes" : "每 5 分钟"}`);
  }, 60000);

  test(`restart plan and agent command progress in ${locale}`, async () => {
    const shot = (app: Awaited<ReturnType<typeof open>>, name: string) => app.screenshot(`app/shots/updates-after-${name}-${locale}.png`);
    const plan = await open("./UpdatesHarness.tsx", { reducedMotion: true, platform: "macos", width: 1000, height: 760, storage: { locale, updatesVisualFixture: "plan" } });
    await plan.waitFor(`id:update-plan-local >> text:${locale === "en" ? "2 running threads" : "2 个对话运行中"}`);
    expect(plan.shows("id:update-plan-agent-only")).toBe(false);
    await plan.setColorScheme("light");
    await shot(plan, "dialog-restart");
    await plan.setViewport(400, 760);
    await plan.waitUntil(() => (plan.layout("id:updates-fixture-dialog")?.width ?? 1000) <= 400);
    await plan.waitFor("id:update-plan-local >> text:0.0.9 → 0.2.0");
    await plan.setColorScheme("dark");
    await shot(plan, "dialog-restart-narrow-dark");

    const agents = await open("./UpdatesHarness.tsx", { reducedMotion: true, platform: "macos", width: 760, height: 380, storage: { locale, updatesVisualFixture: "progress" } });
    await agents.waitFor("id:update-agent-agent-only-codex >> text:Waiting for the package manager");
    await agents.waitFor("id:update-agent-agent-only-claude >> text:Validating the downloaded package");
    await agents.waitFor(`id:update-agent-agent-only-opencode >> text:${locale === "en" ? "The update command exited with code 7." : "更新命令退出，退出码为 7。"}`);
    expect(agents.shows("text:Stale progress line")).toBe(false);
    await agents.setColorScheme("light");
    await shot(agents, "agent-progress");
  }, 30000);

  test(`about keeps a failed check on one line in ${locale}`, async () => {
    const fixture = JSON.stringify({ canSwitchChannel: true, stable: null, nightly: null, checkFailure: { nightly: "releaseNotFound" } });
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 820, storage: { locale, "app-updater-fixture": fixture } });
    const shot = (name: string) => app.screenshot(`app/shots/updates-after-${name}-${locale}.png`);
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-about");
    await app.waitFor("id:about-update-channel");
    await app.waitFor("id:about-app-checking", { state: "gone" });
    await app.setColorScheme("light");
    await shot("about-current");
    await app.press("id:about-update-channel");
    await app.press("id:about-update-channel-nightly");
    await app.waitFor("id:about-app-update-failure");
    await shot("about-failure");
    await app.setColorScheme("dark");
    await shot("about-failure-dark");
  }, 30000);
}
