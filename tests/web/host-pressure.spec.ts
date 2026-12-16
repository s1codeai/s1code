import { expect, test } from "@playwright/test";
import { startPeer } from "./daemon";
import { openEnvironments, pairInSettings } from "./pairing";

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

    await page.reload();
    await openEnvironments(page);
    await page.getByTestId("env-show-list").click();
    await expect(page.getByTestId(/^env-remote-status-/)).toHaveText([/^Connected · /, /^Connected · /]);
    await page.getByTestId("settings-back").click();
    await expect(page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true })).toBeVisible();
    await expect(warning).toHaveCount(0);
  } finally {
    await busy.stop();
    await strained.stop();
  }
});
