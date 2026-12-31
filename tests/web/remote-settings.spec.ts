import { expect, test } from "@playwright/test";
import { connect } from "node:net";
import { once } from "node:events";
import { framedSession } from "../connect/session.mjs";
import { call, startPeer } from "./daemon";
import { deviceName, openMachines, pairFromMachines, pairInSettings } from "./pairing";
import { clickAndWaitForHistory } from "./scenarios";
import { holdUsage } from "./usage";

test("read-only connections explain browser access without suggesting another update", async ({ page }) => {
  const peer = await startPeer();
  const id = (key: string) => page.getByTestId(key);
  try {
    await page.goto("/");
    await id("nav-settings").click();
    await id("settings-nav-machines").click();
    await pairFromMachines(page, peer.invitation("orchestration:read").href);
    await expect(page.getByTestId(/^env-permissions-/)).toContainText("Read only");
    await expect(id("sharing-no-access")).toBeVisible();
    await expect(id("sharing-create")).toHaveCount(0);
    await id("settings-nav-browser").click();
    await expect(id("setting-browser-access")).toBeDisabled();
    await expect(id("settings-page-browser")).toContainText("This connection doesn’t have browser access.");
  } finally {
    await peer.stop();
  }
});

test("sidebar Done rules cover every machine and name the ones they cannot change", async ({ page }) => {
  const peer = await startPeer();
  const id = (key: string) => page.getByTestId(key);
  try {
    await page.goto("/");
    await pairInSettings(page, peer.invitation("orchestration:read").href);
    await id("sidebar-options").click();
    await id("sidebar-auto-done").hover();
    await expect(id("sidebar-auto-merge")).toBeEnabled();
    await expect(id("sidebar-auto-days-7")).toBeEnabled();
    await expect(id("sidebar-auto-not-applied")).toContainText("(read-only)");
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
    await id("settings-nav-machines").click();
    await pairFromMachines(page, peer.invitation(...scopes).href);
    const card = page.getByTestId(/^env-map-node-[0-9a-f]{8}-/);
    const envId = (await card.getAttribute("data-testid"))!.slice("env-map-node-".length);
    const permissions = id(`env-permissions-${envId}`);
    const details = id("env-map-details");
    await expect(permissions).toContainText("Custom");
    await permissions.click();
    await expect(details).toContainText(/Port forwarding\s*Allowed/);
    await expect(details).toContainText(/Change settings\s*Not granted/);
    await id(`env-remote-menu-${envId}`).click();
    await clickAndWaitForHistory(id(`env-remote-switch-${envId}`));
    await expect(id(`env-remote-status-${envId}`)).toHaveText("Off");
    await expect(permissions).toHaveCount(0);
    await id(`env-remote-switch-${envId}`).click();
    await expect(permissions).toContainText("Custom");
    await id("sharing-devices").click();
    await expect(id("sharing-clients")).toContainText(deviceName + " (this device)");
    await id("ways-add").click();
    await expect(id("ways-add-link")).toBeVisible();
    await expect(id("ways-add-connect")).toHaveCount(0);
    await expect(id("ways-add-tailnet")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(id("sharing-create")).toHaveCount(0);
    await expect(page.getByTestId(/^sharing-client-revoke-/)).toHaveCount(0);
    await id("settings-nav-browser").click();
    await expect(id("setting-browser-access")).toBeDisabled();
    await expect(id("settings-page-browser")).toContainText("This connection doesn’t have browser access.");
    await id("settings-nav-chat").click();
    await expect(id("setting-follow-up-queue")).toBeDisabled();
    await id("settings-nav-agents").click();
    await expect(page.getByTestId(/^provider-toggle-/).first()).toHaveAttribute("aria-disabled", "true");
    await id("providers-target").click();
    await id("providers-target-local").click();
    await expect(page.getByTestId(/^provider-toggle-/).first()).not.toHaveAttribute("aria-disabled", "true");
    await id("settings-nav-browser").click();
    await expect(id("setting-browser-access")).toBeEnabled();
  } finally {
    await peer.stop();
  }
});

test("the machine name peers see survives renaming, switching views and reopening the editor", async ({ page, baseURL }) => {
  const peer = await startPeer();
  const id = (key: string) => page.getByTestId(key);
  const origin = baseURL ?? "";
  const prior = await call<{ environment_name?: string }>(origin, "settings.get");
  expect(prior.ok).toBe(true);
  const set = async (environment_name: string) => {
    expect((await call(origin, "settings.update", { environment_name })).ok).toBe(true);
  };
  try {
    await set("Office notebook");
    await page.goto("/");
    await openMachines(page);
    await pairFromMachines(page, peer.invitation().href);
    const node = id("env-map-node-local");
    await node.click();
    await expect(node).toHaveAccessibleName("Office notebook");
    await expect(id("env-remote-local")).toContainText("Host computer");
    const input = id("env-rename-input").locator("input");
    const edit = async () => {
      await id("env-remote-menu-local").click();
      await id("env-remote-rename-local").click();
    };
    await edit();
    await expect(input).toHaveValue("Office notebook");
    await input.fill("Travel notebook");
    await id("env-rename-save").click();
    await expect(id("env-rename-dialog")).toHaveCount(0);
    await expect(id("env-remote-local")).toContainText("Travel notebook");
    await expect(node).toHaveAccessibleName("Travel notebook");
    await id("env-map-list").click();
    await expect(node).toHaveAccessibleName("Travel notebook");
    await edit();
    await expect(input).toHaveValue("Travel notebook");
    await id("dialog-close").click();
    await expect(id("env-rename-dialog")).toHaveCount(0);
  } finally {
    await set(prior.result?.environment_name ?? "");
    await peer.stop();
  }
});

test("a remote machine can be renamed, pinned, switched off and shared from Machines", async ({ page }) => {
  const peer = await startPeer();
  const id = (key: string) => page.getByTestId(key);
  try {
    await page.goto("/");
    await openMachines(page);
    await pairFromMachines(page, peer.invitation().href);
    await expect(id("add-machine")).toHaveCount(0);
    const card = page.getByTestId(/^env-map-node-[0-9a-f]{8}-/);
    const envId = (await card.getAttribute("data-testid"))!.slice("env-map-node-".length);
    const status = id(`env-remote-status-${envId}`);
    await expect(card).toHaveAttribute("aria-selected", "true");
    await expect(status).toHaveText(/^Connected · /);
    await expect(id(`env-map-wire-${envId}-up`)).toHaveCount(1);
    const ways = id(`env-ways-${envId}`);
    await expect(ways.getByTestId("way-loopback")).toContainText("In use");
    await expect(page.getByTestId(/^ways-grip-/)).toHaveCount(0);
    await ways.getByTestId("way-loopback").hover();
    await ways.getByTestId("way-loopback-menu").click();
    await expect(id("way-loopback-copy")).toBeVisible();
    await expect(id("way-loopback-first")).toHaveCount(0);
    await expect(id("way-loopback-remove")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(id("way-loopback-copy")).toHaveCount(0);

    await id(`env-remote-menu-${envId}`).click();
    await id(`env-remote-rename-${envId}`).click();
    await id("env-rename-input").locator("input").fill("Build box");
    await id("env-rename-save").click();
    await expect(id("env-rename-dialog")).toBeHidden();
    await expect(card).toContainText("Build box");
    await expect(id(`env-remote-${envId}`)).toContainText("Build box");

    const menu = id(`env-remote-menu-${envId}`);
    const pin = id(`env-remote-pin-${envId}`);
    await menu.click();
    await expect(pin).toHaveText("Pin");
    await clickAndWaitForHistory(pin);
    await menu.click();
    await expect(pin).toHaveText("Unpin");
    await clickAndWaitForHistory(pin);

    await menu.click();
    await clickAndWaitForHistory(id(`env-remote-switch-${envId}`));
    await expect(status).toHaveText("Off");
    await expect(id(`env-map-wire-${envId}-off`)).toHaveCount(1);
    await id(`env-remote-switch-${envId}`).click();
    await expect(status).toHaveText(/^Connected · /);

    await id("sharing-devices").click();
    await expect(id("env-map-details")).toContainText(deviceName + " (this device)");
    await expect(page.getByTestId(/^sharing-client-revoke-/)).toHaveCount(0);
    await page.getByTestId(/^sharing-client-details-/).click();
    const grants = page.getByTestId(/^sharing-client-scopes-/);
    await expect(grants).toContainText("View workspaces and chats");
    await expect(grants).toContainText("View terminal output");
    await page.getByTestId(/^sharing-client-details-/).click();
    await expect(grants).toHaveCount(0);
    await id("sharing-create").click();
    await expect(id("sharing-create-dialog")).toContainText("Build box");
    await expect(id("sharing-create-dialog")).toContainText("one-way");
    await id("sharing-label").locator("input").fill("Phone");
    await id("sharing-create-link").click();
    const pending = page.getByTestId(/^sharing-link-(?!revoke)/).filter({ hasText: "Phone" });
    await expect(pending).toHaveCount(1);
    await expect(id("sharing-issued")).toContainText("Each link works once");
    await expect(id("sharing-issued-endpoint").first()).toBeVisible();
    await id("sharing-create-close").click();
    await pending.getByRole("button", { name: "Remove Phone" }).click();
    await expect(pending).toHaveCount(0);
  } finally {
    await peer.stop();
  }
});

test("agent links use a separate grant and can be removed without disconnecting this app", async ({ page }) => {
  await page.clock.install();
  const source = await startPeer();
  const target = await startPeer();
  const id = (name: string) => page.getByTestId(name);
  try {
    await target.run("environment", "name", "Peer destination");
    await page.goto("/");
    await openMachines(page);
    await pairFromMachines(page, source.invitation().href);
    await id("peer-add-menu").click();
    await id("peer-add").click();
    await id("peer-target").click();
    await id("peer-target-manual").click();
    await expect(id("peer-return")).toHaveCount(0);
    await id("peer-access").click();
    await id("peer-access-readOnly").click();
    const address = id("peer-address").locator("input");
    await address.fill("https://first.invalid");
    await id("peer-code").locator("input").fill("ONLY-FOR-FIRST");
    await address.fill("https://second.invalid");
    await expect(id("peer-code").locator("input")).toHaveValue("");
    await expect(id("peer-confirm")).toBeDisabled();
    const initial = target.invitation("orchestration:read");
    await address.fill(initial.href);
    await expect(id("peer-code")).toHaveCount(0);
    await id("peer-confirm").click();
    await expect(id("peer-dialog")).toBeHidden();
    const row = page.getByTestId(/^peer-row-/).filter({ hasText: "Peer destination" });
    await expect(row).toContainText("Read only");
    await expect(row).not.toContainText("Each link works once");
    const indirect = page.getByTestId(/^env-map-via-/);
    await expect(indirect).toContainText("Peer destination");
    await indirect.click();
    await expect(id("env-map-link-details")).toContainText("Read only");
    await expect(id("env-map-pair")).toHaveCount(0);
    await expect(page.getByTestId(/^env-map-path-/)).toHaveAccessibleName(/→ Peer destination$/);
    await expect(page.getByTestId(/^peer-pair-/)).toHaveCount(0);
    await id("env-map-link-details").getByRole("button", { name: "Change access" }).click();
    const dialog = id("peer-dialog");
    await expect(dialog).toContainText("Current access stays active");
    await expect(id("peer-access")).toContainText("Read only");
    await expect(address).toHaveValue(initial.origin);
    await id("peer-access").click();
    await id("peer-access-approvalRequired").click();
    const upgrade = target.invitation("orchestration:read", "orchestration:operate");
    await address.fill(source.invitation().href);
    await id("peer-confirm").click();
    await expect(id("peer-link-error")).toContainText("A different machine answered");
    await expect(id("env-map-link-details")).toContainText("Read only");
    await address.fill(upgrade.href);
    await expect(address).toHaveAttribute("type", "password");
    await expect(page.locator("body")).not.toContainText(upgrade.hash.slice(7));
    await id("peer-confirm").click();
    await expect(dialog).toBeHidden();
    await expect(id("env-map-link-details")).toContainText("Ask every time");
    await expect(id("env-map-link-details")).not.toContainText("Read only");
    await expect(page.locator("body")).not.toContainText(upgrade.hash.slice(7));
    const devices = target.command("devices", "list");
    const active = devices.split("\n").filter(line => line.includes("\tpaired\ts1code"));
    expect(active).toHaveLength(1);
    const device = active[0]!.split("\t")[0];
    await page.getByTestId(/^env-map-path-/).click();
    await expect(id("env-map-link-details")).toHaveCount(0);
    await expect(row).toContainText("Ask every time");
    await expect(row).not.toContainText("Read only");
    await target.run("devices", "revoke", device);
    await page.clock.fastForward(11_000);
    await indirect.click();
    await expect(row).toHaveCount(0);
    await expect(id("env-map-link-details")).toContainText("Access expired");
    await id("env-map-refresh").click();
    await expect(id("env-map-refresh")).toBeEnabled();
    await expect(id("env-map-link-details")).toContainText("Access expired");
    await id("env-map-collapse").click();
    await expect(row).toContainText("Access expired");
    await row.getByRole("button", { name: "Relink" }).click();
    await expect(id("peer-access")).toContainText("Ask every time");
    await address.fill(target.invitation("orchestration:read", "orchestration:operate").href);
    await id("peer-confirm").click();
    await expect(dialog).toBeHidden();
    await expect(row).not.toContainText("Access expired");
    await row.getByTestId(/^peer-level-/).click();
    await page.getByTestId(/^peer-level-.+-none$/).click();
    await expect(row).toHaveCount(0);
    await expect(indirect).toHaveCount(0);
    await expect(id("env-map-link-details")).toHaveCount(0);
    await expect(id("sharing-devices")).toContainText("1 device");
  } finally {
    await Promise.all([source.stop(), target.stop()]);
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
    await id("settings-nav-machines").click();
    await pairFromMachines(page, peer.invitation().href);

    await id("settings-nav-agents").click();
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
    await id("usage-machine").click();
    const away = page.getByTestId(/^usage-machine-(?!local$|all$)/);
    await expect(away).toHaveText(name);
    await peer.stop();
    await expect(away.getByRole("img")).toHaveAccessibleDescription(/Reconnecting/);
    await expect(away).toHaveText(name);
    await page.keyboard.press("Escape");
    await page.clock.fastForward(3_000);
    await expect.poll(usage.limitChecks).toBeGreaterThan(checks);
    await expect(id("usage-note")).toHaveText(hint);
    expect(usage.reads()).toBe(1);

    await page.clock.fastForward(60_000);
    (await usage.next()).answer(13);
    await expect(id("usage-note")).toHaveText(`Not counted: ${name}`);
    await expect(id("usage-summary-today")).toContainText("13M");

    await id("settings-nav-agents").click();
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
    await id("settings-nav-machines").click();
    await pairFromMachines(page, peer.invitation().href);
    await expect(page.getByTestId(/^env-remote-status-/)).toHaveText(/^Connected · /);
    await id("settings-nav-about").click();
    await expect(id("about-app-update-available")).toBeVisible();
    const machines = id("about-update-machines");
    await expect(machines).toContainText("Update it on that machine");
    await host.call("desktopUpdate.register", { version: hello.daemon_version, capability: "available" });
    await expect(machines).not.toContainText("Update it on that machine");
    await expect(machines).toContainText(hello.daemon_version);
    await expect(id("about-check-updates")).toHaveText("Update all");
    await expect(id("about-check-updates")).toBeEnabled();
    await id("settings-nav-agents").click();
    const remoteAgent = page.getByTestId(/^update-agent-(?!local-|start-).+-fake$/);
    await id("providers-target").click();
    await id("providers-target-local").click();
    await expect(id("update-agent-local-fake")).toContainText("Fake Agent · ");
    await expect(remoteAgent).toContainText("Fake Agent · ");
    await expect(id("agents-update-all")).toBeEnabled();
    await page.getByTestId(/^update-agent-start-(?!local-).+-fake$/).click();
    await expect(remoteAgent).toHaveCount(0);
    await expect(id("update-agent-local-fake")).toBeVisible();
    await expect(id("agents-update-all")).toHaveCount(0);
    await id("settings-nav-machines").click();
    await expect(id("environments-update-all")).toHaveText("Update all");
    await id("settings-back").click();
    await id("sidebar-updates").click();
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

test("a machine that fails to download does not hold back the other updates", async ({ page }) => {
  const release = { S1_TEST_RELEASE_VERSION: "9.0.0" };
  const peers = await Promise.all([startPeer(release, true), startPeer(release, true)]);
  const id = (key: string) => page.getByTestId(key);
  const sockets = peers.map((peer) => connect(peer.socket));
  try {
    const hosts = await Promise.all(sockets.map(async (socket) => {
      await once(socket, "connect");
      const host = framedSession((data: Buffer) => socket.write(data));
      socket.on("data", host.receive);
      const hello = await host.call("hello", { version: { major: 1, minor: 0 }, client_name: "desktop", client_version: "0" });
      await host.call("env.subscribe");
      await host.call("desktopUpdate.register", { version: hello.daemon_version, capability: "available" });
      return host;
    }));
    await page.addInitScript(() => {
      localStorage.setItem("nsh:dev.s1code.app:app-updater-fixture", JSON.stringify({ stable: { version: "9.0.0" } }));
    });
    await page.goto("/");
    await id("nav-settings").click();
    await id("settings-nav-machines").click();
    for (const peer of peers) await pairFromMachines(page, peer.invitation().href);
    await expect(page.getByTestId(/^env-map-node-[0-9a-f]{8}-/)).toHaveCount(2);
    await id("settings-back").click();
    await id("sidebar-updates").hover();
    const rows = id("updates-panel").getByTestId(/^update-machine-/);
    await expect(rows).toHaveCount(3);
    await id("updates-action").click();
    const started = await Promise.all(hosts.map(async (host) => {
      const frame = await host.event((entry) => entry.event?.desktop?.update?.phase === "checking");
      return { host, update_id: frame.event.desktop.update.update_id };
    }));
    const [good, bad] = started;
    if (!good || !bad) throw new Error("Both machines should prepare the update");
    await good.host.call("desktopUpdate.report", { update_id: good.update_id, phase: "downloading", progress_percent: 43 });
    await expect(rows.filter({ hasText: "Downloading… · 43%" })).toHaveCount(1);
    await good.host.call("desktopUpdate.report", { update_id: good.update_id, phase: "ready" });
    await expect(id("updates-panel")).toContainText("2/3 ready");
    const waiting = await id("updates-panel").boundingBox();
    await bad.host.call("desktopUpdate.report", { update_id: bad.update_id, phase: "failed", failure: "download_failed" });
    await expect(id("updates-action")).toHaveText("Restart and update");
    await expect(id("updates-panel")).toContainText("1 machine failed");
    await expect(rows.filter({ hasText: "The download failed." })).toHaveCount(1);
    await expect(rows.filter({ hasText: "Ready" })).toHaveCount(2);
    await expect.poll(() => id("updates-panel").boundingBox()).toEqual(waiting);
    await id("updates-action").click();
    const installing = await good.host.event((entry) => entry.event?.desktop?.update?.phase === "installing");
    expect(installing.event.desktop.update.update_id).toBe(good.update_id);
  } finally {
    for (const socket of sockets) socket.destroy();
    await Promise.all(peers.map((peer) => peer.stop()));
  }
});

test("choosing a machine keeps the page where it is", async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 420 });
  const peer = await startPeer();
  const id = (key: string) => page.getByTestId(key);
  try {
    await page.goto("/");
    await id("nav-settings").click();
    await id("settings-nav-machines").click();
    await pairFromMachines(page, peer.invitation().href);
    const remote = page.getByTestId(/^env-map-node-[0-9a-f]{8}-/);
    await expect(remote).toBeVisible();
    await page.mouse.move(700, 300);
    await page.mouse.wheel(0, -2_000);
    const local = id("env-map-node-local");
    await expect(id("settings-page-machines").getByText("Machines", { exact: true }).first()).toBeInViewport();
    const place = await local.boundingBox();
    for (const node of [local, remote, remote, local]) {
      await node.click();
      await expect(node).toHaveAttribute("aria-selected", "true");
      await page.evaluate(() => new Promise((settled) => requestAnimationFrame(() => requestAnimationFrame(settled))));
      await expect.poll(() => local.boundingBox()).toEqual(place);
    }
  } finally {
    await peer.stop();
  }
});
