import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";
import { fakeRelay } from "../connect/relay.mjs";
import { startPeer } from "./daemon";

const connector = fileURLToPath(new URL("../connect/cloudflared.mjs", import.meta.url));

test("S1 Connect lists a machine while compatibility and connection requests are pending", async ({ page }) => {
  const checking = Promise.withResolvers<void>();
  const allowStatus = Promise.withResolvers<void>();
  const connecting = Promise.withResolvers<void>();
  const allowConnect = Promise.withResolvers<void>();
  const relay = await fakeRelay({
    approveDevice: true,
    reportStatus: async (status) => {
      checking.resolve();
      await allowStatus.promise;
      return status;
    },
  });
  const peer = await startPeer({
    S1_CLOUDFLARED: connector,
    S1CODE_RELAY_URL: relay.issuer,
    S1CODE_CLERK_URL: relay.issuer,
    S1CODE_CLERK_CLIENT_ID: "s1-cli",
  });
  try {
    await peer.run("connect", "login", "--headless");
    const linked = JSON.parse(await peer.run("connect", "link")) as { environment_id: string };
    await relay.untilReady(linked.environment_id);
    await page.route(`${relay.issuer}/v1/environments/${linked.environment_id}/connect`, async (route) => {
      connecting.resolve();
      await allowConnect.promise;
      await route.continue();
    });

    await page.addInitScript((config) => {
      localStorage.setItem("nsh:dev.s1code.app:connect-config", config);
    }, JSON.stringify({ relay: relay.issuer, clerk: relay.issuer, clientId: "s1-web" }));
    await page.goto("/");
    await page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true }).click();
    await page.getByTestId("settings-nav-machines").click();

    await page.getByTestId("connect-account-sign-in").click();
    await expect(page.getByTestId("connect-account")).toBeVisible();
    await expect(page.getByTestId("connect-setup")).toBeVisible();
    await checking.promise;
    await expect(page.getByTestId(`connect-setup-env-${linked.environment_id}`)).toBeVisible();
    await page.getByTestId("connect-setup-done").click();
    await expect(page.getByTestId("connect-setup")).toBeHidden();
    allowStatus.resolve();
    await connecting.promise;
    await page.getByTestId("connect-account").click();
    await page.getByTestId("connect-account-open").click();
    const registered = page.getByTestId(`connect-registered-${linked.environment_id}`);
    await expect(registered).toBeVisible();
    await Promise.all([
      page.waitForResponse(`${relay.issuer}/v1/environments`),
      page.getByTestId("connect-account-refresh").click(),
    ]);
    await expect(registered).toBeVisible();
    allowConnect.resolve();
    const dialog = page.getByTestId("connect-account-dialog");
    await dialog.getByTestId("dialog-close").click();
    await expect(dialog).toBeHidden();
    await page.getByTestId(`env-map-node-${linked.environment_id}`).click();
    await expect(page.getByTestId(`env-remote-status-${linked.environment_id}`)).toHaveText("Connected · S1 Connect");
    await expect(page.getByTestId(`connect-env-${linked.environment_id}`)).toHaveCount(0);

    await expect(page.getByTestId("sharing-connect-state")).toContainText("Reachable from your other devices");
    const approval = page.getByTestId("sharing-connect-approval");
    await approval.click();
    await expect(approval).toBeChecked();

    await page.getByTestId("connect-account").click();
    await page.getByTestId("connect-sign-out").click();
    await expect(page.getByTestId("connect-account-sign-in")).toBeVisible();
  } finally {
    allowStatus.resolve();
    allowConnect.resolve();
    await peer.stop();
    relay.close();
  }
});

const allScopes = [
  "orchestration:read", "orchestration:operate", "settings:write", "providers:manage",
  "relay:read", "relay:write", "relay:configure", "access:read", "access:write",
  "environment:maintain", "diagnostics:read", "terminal:read", "terminal:operate",
  "preview:forward", "source-control:write", "filesystem:read", "filesystem:write",
];

test("S1 Connect shows the switch as linking while the relay registers the machine", async ({ page }) => {
  const registering = Promise.withResolvers<void>();
  const allowRegister = Promise.withResolvers<void>();
  const relay = await fakeRelay({ approveDevice: true });
  const peer = await startPeer({
    S1_CLOUDFLARED: connector,
    S1CODE_RELAY_URL: relay.issuer,
    S1CODE_CLERK_URL: relay.issuer,
    S1CODE_CLERK_CLIENT_ID: "s1-cli",
  });
  try {
    await page.route(`${relay.issuer}/v1/client/environment-links`, async (route) => {
      registering.resolve();
      await allowRegister.promise;
      await route.continue();
    });
    await page.addInitScript((config) => {
      localStorage.setItem("nsh:dev.s1code.app:connect-config", config);
    }, JSON.stringify({ relay: relay.issuer, clerk: relay.issuer, clientId: "s1-web" }));
    await page.goto("/");
    await page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true }).click();
    await page.getByTestId("settings-nav-machines").click();

    const line = peer.command("pair", "--label", "Linker", ...allScopes.flatMap((scope) => ["--scope", scope]))
      .split("\n").find((entry) => entry.startsWith("Pairing URL: "));
    await page.getByTestId("env-map-node-add").click();
    await page.getByTestId("add-machine-link").click();
    const pairing = page.getByTestId("pair-dialog");
    await pairing.getByTestId("pair-link").locator("input").fill(line!.slice("Pairing URL: ".length));
    await pairing.getByTestId("pair-continue").click();
    await expect(pairing.getByTestId("pair-preview")).toBeVisible();
    await pairing.getByTestId("pair-device-name").locator("input").fill("Browser fixture");
    await pairing.getByTestId("pair-connect").click();
    await expect(pairing).toBeHidden();

    await page.getByTestId("connect-account-sign-in").click();
    await expect(page.getByTestId("connect-account")).toBeVisible();
    const setup = page.getByTestId("connect-setup");
    await expect(setup).toBeVisible();
    await setup.getByTestId(/^connect-setup-(later|done)$/).click();
    await expect(setup).toBeHidden();

    const state = page.getByTestId("sharing-connect-state");
    const toggle = page.getByTestId("sharing-connect-switch");
    await expect(toggle).not.toBeChecked();
    await expect(toggle).toBeEnabled();
    await toggle.click();
    await registering.promise;
    await expect(state).toContainText("Linking this machine…");
    await expect(toggle).toBeDisabled();
    allowRegister.resolve();
    await expect(state).toContainText("Reachable from your other devices");
    await expect(toggle).toBeChecked();
    await expect(toggle).toBeEnabled();
  } finally {
    allowRegister.resolve();
    await peer.stop();
    relay.close();
  }
});

test("a slow machine does not delay connecting to the other machines on the same account", async ({ page }) => {
  const held = Promise.withResolvers<void>();
  const release = Promise.withResolvers<void>();
  let paused: string | undefined;
  let pendingChecks = 0;
  const relay = await fakeRelay({
    approveDevice: true,
    reportStatus: async (status) => {
      if (status.environmentId === paused) {
        pendingChecks++;
        held.resolve();
        await release.promise;
      }
      return status;
    },
  });
  const config = {
    S1_CLOUDFLARED: connector,
    S1CODE_RELAY_URL: relay.issuer,
    S1CODE_CLERK_URL: relay.issuer,
    S1CODE_CLERK_CLIENT_ID: "s1-cli",
  };
  const slow = await startPeer(config);
  const fast = await startPeer(config);
  const register = async (peer: typeof slow, name: string) => {
    await peer.run("environment", "name", name);
    await peer.run("connect", "login", "--headless");
    const { environment_id: id } = JSON.parse(await peer.run("connect", "link")) as { environment_id: string };
    await relay.untilReady(id);
    return id;
  };
  try {
    paused = await register(slow, "Offline lab");
    const online = await register(fast, "Available lab");
    const exchanges = new Map<string, number>();
    page.on("request", (request) => {
      if (request.url() === `${relay.issuer}/v1/client/dpop-token` && request.method() === "POST") {
        const scope = new URLSearchParams(request.postData() ?? "").get("scope") ?? "missing";
        exchanges.set(scope, (exchanges.get(scope) ?? 0) + 1);
      }
    });
    await page.addInitScript((value) => {
      localStorage.setItem("nsh:dev.s1code.app:connect-config", value);
    }, JSON.stringify({ relay: relay.issuer, clerk: relay.issuer, clientId: "s1-web" }));
    await page.goto("/");
    const id = (name: string) => page.getByTestId(name);
    await id("nav-settings").click();
    await id("settings-nav-machines").click();
    await id("connect-account-sign-in").click();
    await held.promise;
    await expect(id(`connect-setup-env-${paused}`)).toBeVisible();
    await id("connect-setup-done").click();
    await expect(id("connect-setup")).toBeHidden();
    await expect(id(`env-map-node-${online}`)).toBeVisible();
    await id(`env-map-node-${online}`).click();
    await expect(id(`env-remote-status-${online}`)).toHaveText("Connected · S1 Connect");
    expect(exchanges.get("environment:status")).toBe(1);
    expect(exchanges.get("environment:connect")).toBe(1);
    let attempts = 0;
    await page.route(`${relay.issuer}/v1/environments/${paused}/connect`, async (route) => {
      if (route.request().method() === "POST" && ++attempts === 1) {
        await route.fulfill({ status: 401, json: { code: "auth_invalid", reason: "invalid_bearer" } });
      } else await route.continue();
    });
    expect(pendingChecks).toBe(1);
    await expect(id(`env-map-node-${paused}`)).toHaveCount(0);
    release.resolve();
    await expect(id(`env-map-node-${paused}`)).toBeVisible();
    await id(`env-map-node-${paused}`).click();
    await expect(id(`env-remote-status-${paused}`)).toHaveText("Connected · S1 Connect");
    expect(exchanges.get("environment:status")).toBe(1);
    expect(attempts).toBe(2);
    expect(exchanges.get("environment:connect")).toBe(2);
  } finally {
    release.resolve();
    await Promise.all([slow.stop(), fast.stop()]);
    relay.close();
  }
});
