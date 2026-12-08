import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";
import { fakeRelay } from "../connect/relay.mjs";
import { startPeer } from "./daemon";

const connector = fileURLToPath(new URL("../connect/cloudflared.mjs", import.meta.url));

test("signing in to S1 Connect discovers a linked machine and connects to it through the relay", async ({ page }) => {
  const relay = await fakeRelay({ approveDevice: true });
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

    await page.addInitScript((config) => {
      localStorage.setItem("nsh:dev.s1code.app:connect-config", config);
    }, JSON.stringify({ relay: relay.issuer, clerk: relay.issuer, clientId: "s1-web" }));
    await page.goto("/");
    await page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true }).click();
    await page.getByRole("button", { name: "Environments", exact: true }).click();

    await page.getByTestId("connect-sidebar-sign-in").click();
    await expect(page.getByTestId("connect-account-trigger")).toBeVisible();
    await expect(page.getByTestId("connect-setup")).toBeVisible();
    await page.getByTestId("connect-setup-done").click();
    await expect(page.getByTestId("connect-setup")).toBeHidden();
    const discovered = page.getByTestId(`connect-env-${linked.environment_id}`);
    await expect(discovered).toBeVisible();
    await page.getByTestId(`connect-env-join-${linked.environment_id}`).click();
    await expect(page.getByTestId(`env-remote-status-${linked.environment_id}`)).toHaveText("Connected via S1 Connect");
    await expect(discovered).toHaveCount(0);

    await page.getByRole("button", { name: "Sharing & access", exact: true }).click();
    await page.getByTestId("sharing-target").click();
    await page.getByRole("menuitemradio").nth(1).click();
    await expect(page.getByTestId("sharing-connect-state")).toContainText("available to your other devices through S1 Connect");
    const approval = page.getByTestId("sharing-connect-approval");
    await approval.click();
    await expect(approval).toBeChecked();

    await page.getByTestId("connect-account-trigger").click();
    await page.getByTestId("connect-sign-out").click();
    await expect(page.getByTestId("connect-sidebar-sign-in")).toBeVisible();
  } finally {
    await peer.stop();
    relay.close();
  }
});
