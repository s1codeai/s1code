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
    await page.getByRole("button", { name: "Environments", exact: true }).click();

    await page.getByTestId("connect-account-sign-in").click();
    await expect(page.getByTestId("connect-account-trigger")).toBeVisible();
    await expect(page.getByTestId("connect-setup")).toBeVisible();
    await checking.promise;
    await expect(page.getByTestId(`connect-setup-env-${linked.environment_id}`)).toBeVisible();
    await page.getByTestId("connect-setup-done").click();
    await expect(page.getByTestId("connect-setup")).toBeHidden();
    allowStatus.resolve();
    await connecting.promise;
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
    await page.getByTestId("env-show-list").click();
    await expect(page.getByTestId(`env-remote-status-${linked.environment_id}`)).toHaveText("Connected · S1 Connect");
    await expect(page.getByTestId(`connect-env-${linked.environment_id}`)).toHaveCount(0);

    await page.getByTestId("settings-nav-sharing").click();
    await page.getByTestId("sharing-target").click();
    await page.getByRole("menuitemradio").nth(1).click();
    await expect(page.getByTestId("sharing-connect-state")).toContainText("Reachable from your other devices");
    const approval = page.getByTestId("sharing-connect-approval");
    await approval.click();
    await expect(approval).toBeChecked();

    await page.getByRole("button", { name: "Environments", exact: true }).click();
    await page.getByTestId("connect-account-trigger").click();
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
  "preview:read", "preview:operate", "source-control:write", "filesystem:read", "filesystem:write",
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
    await page.getByRole("button", { name: "Environments", exact: true }).click();

    const line = peer.command("pair", "--label", "Linker", ...allScopes.flatMap((scope) => ["--scope", scope]))
      .split("\n").find((entry) => entry.startsWith("Pairing URL: "));
    await page.getByTestId("env-remote-add").click();
    const pairing = page.getByTestId("pair-dialog");
    await pairing.getByTestId("pair-link").locator("input").fill(line!.slice("Pairing URL: ".length));
    await pairing.getByTestId("pair-continue").click();
    await expect(pairing.getByTestId("pair-preview")).toBeVisible();
    await pairing.getByTestId("pair-device-name").locator("input").fill("Browser fixture");
    await pairing.getByTestId("pair-connect").click();
    await expect(pairing).toBeHidden();

    await page.getByTestId("connect-account-sign-in").click();
    await expect(page.getByTestId("connect-account-trigger")).toBeVisible();
    const setup = page.getByTestId("connect-setup");
    await expect(setup).toBeVisible();
    await setup.getByTestId(/^connect-setup-(later|done)$/).click();
    await expect(setup).toBeHidden();

    await page.getByTestId("settings-nav-sharing").click();
    await page.getByTestId("sharing-target").click();
    await page.getByRole("menuitemradio").nth(1).click();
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
