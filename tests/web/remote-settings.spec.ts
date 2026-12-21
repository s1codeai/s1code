import { expect, test } from "@playwright/test";
import { connect } from "node:net";
import { once } from "node:events";
import { framedSession } from "../connect/session.mjs";
import { startPeer } from "./daemon";
import { pairFromEnvironments, pairInSettings } from "./pairing";
import { holdUsage } from "./usage";

test("read-only connections explain browser access without suggesting another update", async ({ page }) => {
  const peer = await startPeer();
  const id = (key: string) => page.getByTestId(key);
  try {
    await page.goto("/");
    await id("nav-settings").click();
    await id("settings-nav-environment").click();
    await pairFromEnvironments(page, peer.invitation("orchestration:read").href);
    await id("settings-nav-sharing").click();
    await id("sharing-target").click();
    await page.getByTestId(/^sharing-target-(?!local$)/).click();
    await expect(page.getByTestId(/^env-permissions-/)).toContainText("Read only");
    await expect(id("sharing-no-access")).toBeVisible();
    await expect(id("sharing-create")).toHaveCount(0);
    await id("settings-nav-browser").click();
    await expect(id("setting-browser-access")).toBeDisabled();
    await expect(id("settings-page-browser")).toContainText("This connection doesn't have browser access.");
  } finally {
    await peer.stop();
  }
});

test("sidebar Done rules respect each machine's settings permission", async ({ page }) => {
  const peer = await startPeer();
  const id = (key: string) => page.getByTestId(key);
  try {
    await page.goto("/");
    await pairInSettings(page, peer.invitation("orchestration:read").href);
    await id("sidebar-options").click();
    await id("sidebar-auto-done").hover();
    await page.getByTestId(/^sidebar-auto-env-(?!local$)/).hover();
    await expect(id("sidebar-auto-merge")).toBeDisabled();
    await expect(id("sidebar-auto-days-7")).toBeDisabled();
    await id("sidebar-auto-env-local").hover();
    await expect(id("sidebar-auto-merge")).toBeEnabled();
    await expect(id("sidebar-auto-days-7")).toBeEnabled();
  } finally {
    await peer.stop();
  }
});

test("remote access separates browsing, settings changes and device administration", async ({ page }) => {
  const peer = await startPeer();
  const id = (key: string) => page.getByTestId(key);
  try {
    const scopes = ["orchestration:read", "access:read", "preview:forward"];
    await page.goto("/");
    await id("nav-settings").click();
    await id("settings-nav-environment").click();
    await pairFromEnvironments(page, peer.invitation(...scopes).href);
    await id("env-show-list").click();
    const row = page.getByTestId(/^env-remote-toggle-/);
    const envId = (await row.getAttribute("data-testid"))!.slice("env-remote-toggle-".length);
    await row.click();
    await expect(id(`env-remote-body-${envId}`)).toContainText("Custom");
    await id(`env-permissions-${envId}`).click();
    await expect(id(`env-remote-body-${envId}`)).toContainText(/Port forwarding\s*Allowed/);
    await expect(id(`env-remote-body-${envId}`)).toContainText(/Change settings\s*Not granted/);
    const enabled = id(`env-remote-switch-${envId}`);
    await enabled.click();
    await expect(id(`env-remote-body-${envId}`)).toContainText("Connect to see permissions");
    await enabled.click();
    await expect(id(`env-permissions-${envId}`)).toContainText("Custom");
    await id(`env-remote-menu-${envId}`).click();
    await id(`env-remote-sharing-${envId}`).click();
    await expect(id("sharing-clients")).toContainText("Browser fixture (this device)");
    await expect(id("sharing-machine")).toHaveCount(0);
    await expect(id("sharing-create")).toHaveCount(0);
    await expect(page.getByTestId(/^sharing-client-revoke-/)).toHaveCount(0);
    await id("settings-nav-browser").click();
    await expect(id("setting-browser-access")).toBeDisabled();
    await expect(id("settings-page-browser")).toContainText("This connection doesn't have browser access.");
    await id("settings-nav-chat").click();
    await expect(id("setting-follow-up")).toBeDisabled();
    await id("settings-nav-providers").click();
    await expect(id("provider-add")).toBeDisabled();
    await id("providers-target").click();
    await id("providers-target-local").click();
    await expect(id("provider-add")).toBeEnabled();
    await id("settings-nav-browser").click();
    await expect(id("setting-browser-access")).toBeEnabled();
  } finally {
    await peer.stop();
  }
});

test("remote environments can be renamed, switched off and shared from Settings", async ({ page }) => {
  const peer = await startPeer();
  try {
    await page.goto("/");
    await page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true }).click();
    await page.getByRole("button", { name: "Environments", exact: true }).click();
    await pairFromEnvironments(page, peer.invitation().href);
    await page.getByTestId("env-show-list").click();

    const status = page.getByTestId(/^env-remote-status-/);
    await expect(status).toHaveText(/^Connected · /);
    const row = page.getByTestId(/^env-remote-[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/);
    const envId = (await row.getAttribute("data-testid"))!.replace("env-remote-", "");

    await page.getByTestId(`env-remote-toggle-${envId}`).click();
    await expect(page.getByTestId(`env-remote-body-${envId}`)).toContainText("In use");

    await page.getByTestId(`env-remote-menu-${envId}`).click();
    await page.getByTestId(`env-remote-rename-${envId}`).click();
    await page.getByTestId("env-rename-input").locator("input").fill("Build box");
    await page.getByTestId("env-rename-save").click();
    await expect(page.getByTestId("env-rename-dialog")).toBeHidden();
    await expect(row).toContainText("Build box");

    await page.getByTestId(`env-remote-menu-${envId}`).click();
    await page.getByTestId(`env-remote-pin-${envId}`).click();
    await expect(page.getByTestId("env-pinned-group")).toContainText("Build box");
    await page.getByTestId(`env-remote-menu-${envId}`).click();
    await page.getByTestId(`env-remote-pin-${envId}`).click();
    await expect(page.getByTestId("env-pinned-group")).toHaveCount(0);

    await page.getByTestId(`env-remote-switch-${envId}`).click();
    await expect(status).toHaveText("Off");
    await page.getByTestId(`env-remote-switch-${envId}`).click();
    await expect(status).toHaveText(/^Connected · /);

    await page.getByTestId("settings-nav-sharing").click();
    await page.getByTestId("sharing-target").click();
    await page.getByRole("menuitemradio", { name: "Build box" }).click();
    await expect(page.getByTestId("sharing-clients")).toContainText("Browser fixture (this device)");
    await expect(page.getByTestId(`env-permissions-${envId}`)).toContainText("Standard");
    await expect(page.getByTestId(/^sharing-client-revoke-/)).toHaveCount(0);
    await page.getByTestId("sharing-create").click();
    await page.getByTestId("sharing-label").locator("input").fill("Phone");
    await page.getByTestId("sharing-create-link").click();
    const pending = page.getByTestId(/^sharing-link-(?!revoke)/).filter({ hasText: "Phone" });
    await expect(pending).toHaveCount(1);
    await expect(page.getByTestId("sharing-issued")).toContainText("Each link works once");
    await expect(page.getByTestId("sharing-issued-endpoint").first()).toBeVisible();
    await page.getByTestId("sharing-create-close").click();
    await pending.getByRole("button", { name: "Revoke" }).click();
    await expect(pending).toHaveCount(0);
  } finally {
    await peer.stop();
  }
});

test("usage opens on the machine picked elsewhere and keeps its totals until a dropped machine misses a reading", async ({ page }) => {
  const peer = await startPeer({ CLAUDE_CONFIG_DIR: "/tmp/s1-no-usage", CODEX_HOME: "/tmp/s1-no-usage" });
  const id = (key: string) => page.getByTestId(key);
  try {
    const usage = await holdUsage(page);
    await page.clock.install();
    await page.goto("/");
    await id("nav-settings").click();
    await id("settings-nav-environment").click();
    await pairFromEnvironments(page, peer.invitation().href);

    await id("settings-nav-providers").click();
    await id("providers-target").click();
    const choice = page.getByTestId(/^providers-target-(?!local$)/);
    const name = (await choice.innerText()).trim();
    await choice.click();
    await id("settings-nav-usage").click();
    await expect(id("usage-machine")).toHaveText(name);
    await expect(id("usage-total")).toBeVisible();
    expect(usage.reads()).toBe(0);

    await id("usage-machine").click();
    await id("usage-machine-all").click();
    await expect(id("usage-machine")).toHaveText("All machines");
    (await usage.next()).answer(12);
    await expect(id("usage-summary-today")).toContainText("12M");
    const hint = await id("usage-note").innerText();

    const checks = usage.limitChecks();
    await peer.stop();
    await id("usage-machine").click();
    await expect(page.getByTestId(/^usage-machine-(?!local$|all$)/)).toContainText("Offline");
    await page.keyboard.press("Escape");
    await page.clock.fastForward(3_000);
    await expect.poll(usage.limitChecks).toBeGreaterThan(checks);
    await expect(id("usage-note")).toHaveText(hint);
    expect(usage.reads()).toBe(1);

    await page.clock.fastForward(60_000);
    (await usage.next()).answer(13);
    await expect(id("usage-note")).toHaveText(`Not counted: ${name}`);
    await expect(id("usage-summary-today")).toContainText("13M");

    await id("settings-nav-providers").click();
    await id("providers-target").click();
    await id("providers-target-local").click();
    await id("settings-nav-usage").click();
    await expect(id("usage-machine")).not.toHaveText("All machines");
  } finally {
    await peer.stop();
  }
});

test("the sidebar prepares all environments and About activates the same update on demand", async ({ page }) => {
  const peer = await startPeer({ S1_TEST_RELEASE_VERSION: "9.0.0" }, true);
  const id = (key: string) => page.getByTestId(key);
  const socket = connect(peer.socket);
  try {
    await once(socket, "connect");
    const host = framedSession((data: Buffer) => socket.write(data));
    socket.on("data", host.receive);
    const hello = await host.call("hello", { version: { major: 1, minor: 0 }, client_name: "desktop", client_version: "0" });
    await host.call("env.subscribe");
    const phase = (name: string) => host.event((frame) => frame.event?.desktop?.update?.phase === name);
    await page.addInitScript(() => {
      localStorage.setItem("nsh:dev.s1code.app:app-updater-fixture", JSON.stringify({ stable: { version: "9.0.0" } }));
    });
    await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
      const server = route.connectToServer();
      route.onMessage((data) => {
        const request = JSON.parse(String(data));
        if (request.op === "daemon.release") route.send(JSON.stringify({ id: request.id, ok: true, result: null }));
        else server.send(data);
      });
      server.onMessage((data) => {
        const frame = JSON.parse(String(data));
        if (frame.result?.daemon_version) {
          frame.result.daemon_version = "9.0.0";
          frame.result.update = { agent_update_denied: true };
        }
        route.send(JSON.stringify(frame));
      });
    });
    await page.goto("/");
    await id("nav-settings").click();
    await id("settings-nav-environment").click();
    await pairFromEnvironments(page, peer.invitation().href);
    await id("env-show-list").click();
    await expect(page.getByTestId(/^env-remote-status-/)).toHaveText(/^Connected · /);
    await id("settings-nav-about").click();
    await expect(id("about-app-update-available")).toBeVisible();
    await id("about-update-details").click();
    const notice = id("updates-notice-popover");
    await expect(notice).not.toContainText("Open s1code on that machine");
    await id("updates-skipped").click();
    await expect(notice).toContainText("Open s1code on that machine");
    await host.call("desktopUpdate.register", { version: hello.daemon_version, capability: "available" });
    await expect(notice).not.toContainText("Open s1code on that machine");
    await expect(notice).toContainText("s1code on ");
    await expect(notice).not.toContainText("Fake Agent");
    await expect(notice).toContainText("→ 9.0.0");
    await expect(id("updates-notice-start")).toBeEnabled();
    await page.keyboard.press("Escape");
    await expect(notice).toBeHidden();
    await id("settings-nav-providers").click();
    const remoteAgent = page.getByTestId(/^update-agent-(?!local-|start-).+-fake$/);
    await expect(id("update-agent-local-fake")).toContainText("1.0.0 → 1.1.0");
    await expect(remoteAgent).toContainText("Fake Agent · ");
    await expect(id("agents-update-all")).toBeEnabled();
    await page.getByTestId(/^update-agent-start-(?!local-).+-fake$/).click();
    await expect(remoteAgent).toHaveCount(0);
    await expect(id("update-agent-local-fake")).toBeVisible();
    await expect(id("agents-update-all")).toHaveCount(0);
    await id("settings-nav-environment").click();
    await expect(id("environments-update-all")).toHaveText("Update all");
    await id("settings-back").click();
    await id("sidebar-updates").click();
    await expect(notice).toHaveCount(0);
    await expect(id("confirm-dialog")).toHaveCount(0);
    const { update_id, target_version } = (await phase("checking")).event.desktop.update;
    expect(target_version).toBe("9.0.0");
    await host.call("desktopUpdate.report", { update_id, phase: "downloading", progress_percent: 64 });
    await expect(id("sidebar-updates")).toHaveAccessibleName(/64%/);
    await host.call("desktopUpdate.report", { update_id, phase: "ready" });
    await expect(id("updates-ready")).toBeVisible();
    await id("nav-settings").click();
    await id("settings-nav-about").click();
    await expect(id("about-check-updates")).toHaveText("Restart and update");
    await expect(id("updates-floating")).toHaveCount(0);
    await expect(id("about-update-machines")).toContainText("Ready");
    await id("about-check-updates").click();
    await expect(id("confirm-dialog")).toHaveCount(0);
    expect((await phase("installing")).event.desktop.update.update_id).toBe(update_id);
    await host.call("desktopUpdate.report", { update_id, phase: "failed", failure: "install_failed" });
    await expect(page.getByText(/The update could not be installed\./).first()).toBeVisible();
  } finally {
    socket.destroy();
    await peer.stop();
  }
});
