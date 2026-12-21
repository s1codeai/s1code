import { expect, test } from "@playwright/test";
import { pickScenario } from "./scenarios";

test("confirmations identify the target and cancel safely before applying an action", async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem("nsh:dev.s1code.app:prefs", JSON.stringify({ confirmArchive: true }));
  });
  await page.goto("/");
  const sidebar = page.getByTestId("sidebar");
  const workspace = sidebar.getByRole("button", { name: "repo", exact: true });
  await workspace.click({ button: "right" });
  await page.getByTestId("workspace-menu-remove").click();
  const dialog = page.getByTestId("confirm-dialog");
  const cancel = dialog.getByTestId("confirm-cancel");
  const accept = dialog.getByTestId("confirm-accept");
  const target = dialog.getByTestId("confirm-target");
  await expect(target).toHaveText("repo");
  await expect(cancel).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(workspace).toBeVisible();

  const title = "Verify the done confirmation target";
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("new-agent-fake").click();
  await pickScenario(page, "profile");
  await page.locator("textarea").fill(title);
  await page.getByTestId("new-send").click();
  await expect(page.getByText(/"profile":"fake"/).filter({ visible: true }).last()).toBeVisible();
  const thread = sidebar.getByRole("button", { name: title, exact: true });
  const threadTestId = await thread.getAttribute("data-testid");
  if (!threadTestId?.startsWith("thread-")) throw new Error("Missing thread id");
  const archive = async () => {
    await page.getByTestId("thread-title").click({ button: "right" });
    await page.getByTestId("thread-menu-archive").click();
    await expect(target).toHaveText(title);
  };
  await archive();
  await cancel.click();
  await expect(dialog).toBeHidden();
  await expect(thread).toBeVisible();
  await archive();
  await accept.click();
  await expect(dialog).toBeHidden();
  await expect(thread).toBeHidden();
  await expect(page.getByTestId("thread-title")).not.toHaveAccessibleName(title);

  await page.getByTestId("done-toggle").click();
  const done = page.getByTestId("done-section").getByTestId(threadTestId);
  await expect(done).toBeVisible();
  const remove = async () => {
    await done.click({ button: "right" });
    await page.getByTestId("thread-menu-delete").click();
  };
  await remove();
  await expect(target).toHaveText(title);
  await expect(dialog.getByTestId("confirm-consequence")).toContainText("permanently deleted");
  await cancel.click();
  await expect(dialog).toBeHidden();
  await expect(done).toBeVisible();
  await remove();
  await expect(cancel).toBeFocused();
  await accept.click();
  await expect(done).toBeHidden();
});
