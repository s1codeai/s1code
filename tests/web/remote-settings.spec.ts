import { expect, test, type Page } from "@playwright/test";
import { startPeer } from "./daemon";

async function pair(page: Page, link: string) {
  await page.getByTestId("env-remote-add").click();
  const dialog = page.getByTestId("pair-dialog");
  await dialog.getByTestId("pair-link").locator("input").fill(link);
  await dialog.getByTestId("pair-continue").click();
  await expect(dialog.getByTestId("pair-preview")).toBeVisible();
  await dialog.getByTestId("pair-device-name").locator("input").fill("Browser fixture");
  await dialog.getByTestId("pair-connect").click();
  await expect(dialog).toBeHidden();
}

test("remote environments can be renamed, switched off and shared from Settings", async ({ page }) => {
  const peer = await startPeer();
  try {
    await page.goto("/");
    await page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true }).click();
    await page.getByRole("button", { name: "Environments", exact: true }).click();
    await pair(page, peer.invitation().href);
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
