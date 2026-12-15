import { expect, test, type Page } from "@playwright/test";
import { startPeer } from "./daemon";

async function pair(page: Page, link: string, name: string) {
  await page.getByTestId("env-remote-add").click();
  const dialog = page.getByTestId("pair-dialog");
  await dialog.getByTestId("pair-link").locator("input").fill(link);
  await dialog.getByTestId("pair-continue").click();
  await expect(dialog.getByTestId("pair-preview")).toBeVisible();
  await dialog.getByTestId("pair-device-name").locator("input").fill(name);
  await dialog.getByTestId("pair-connect").click();
  await expect(dialog).toBeHidden();
}

async function pairInSettings(page: Page, link: string) {
  await page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true }).click();
  await page.getByRole("button", { name: "Environments", exact: true }).click();
  await pair(page, link, "Browser fixture");
  await page.getByTestId("settings-back").click();
}

test("strained remote machines share one warning beside Settings and hide together", async ({ page }) => {
  const strained = await startPeer({ S1_FAKE_HOST_PRESSURE: "memory,disk" });
  const busy = await startPeer({ S1_FAKE_HOST_PRESSURE: "cpu" });
  try {
    await page.goto("/");
    const warning = page.getByTestId("sidebar-host-pressure");
    await expect(page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true })).toBeVisible();
    await expect(warning).toHaveCount(0);

    const strainedLink = strained.invitation();
    await pairInSettings(page, strainedLink.href);
    await expect(warning).toHaveAttribute("aria-label", /: Low on memory · Almost out of disk space$/);

    const busyLink = busy.invitation();
    await pairInSettings(page, busyLink.href);
    await expect(warning).toHaveAttribute("aria-label", "2 machines need attention");

    await warning.hover();
    await expect(page.getByText("2 machines need attention").first()).toBeVisible();
    await warning.click();
    await expect(page.getByTestId(/^host-pressure-machine-/)).toHaveCount(2);
    await expect(page.getByTestId("host-pressure-summary")).toContainText("Machine overloaded");
    await expect(page.getByTestId("host-pressure-summary")).toContainText("2.1 GB free");
    const menuClosed = page.waitForEvent("framenavigated", frame => frame === page.mainFrame());
    await page.getByTestId("host-pressure-hide-untilClear").click();
    await menuClosed;
    await expect(warning).toHaveCount(0);

    const restored = [strainedLink, busyLink].map(link =>
      page.waitForEvent("websocket", ws => new URL(ws.url()).host === link.host)
        .then(ws => ws.waitForEvent("framereceived", frame => frame.payload.toString().includes('"host_pressure"'))),
    );
    await Promise.all([page.reload(), ...restored]);
    await expect(page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true })).toBeVisible();
    await expect(warning).toHaveCount(0);
  } finally {
    await busy.stop();
    await strained.stop();
  }
});
