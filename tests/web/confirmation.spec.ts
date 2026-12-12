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

  const title = "Verify the archived confirmation target";
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("new-agent-fake").click();
  await page.getByPlaceholder("Search test scenarios…").fill("profile");
  await pickScenario(page, "profile");
  await page.locator("textarea").fill(title);
  await page.getByTestId("new-send").click();
  await expect(page.getByText(/"profile":"fake"/).filter({ visible: true }).last()).toBeVisible();
  const thread = sidebar.getByRole("button", { name: title, exact: true });
  const threadTestId = await thread.getAttribute("data-testid");
  if (!threadTestId?.startsWith("thread-")) throw new Error("Missing thread id");
  const archivedId = threadTestId.replace(/^thread-/, "archived-");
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
  await expect(page.getByTestId("new-thread")).toBeVisible();
  await expect(thread).toBeHidden();

  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-archived").click();
  const archived = page.getByTestId(archivedId);
  await expect(archived).toBeVisible();
  await page.setViewportSize({ width: 420, height: 820 });
  const remove = page.getByTestId(`${archivedId}-delete`);
  await remove.click();
  await expect(target).toHaveText(title);
  await expect(dialog.getByTestId("confirm-consequence")).toContainText("permanently deleted");
  await cancel.click();
  await expect(dialog).toBeHidden();
  await expect(archived).toBeVisible();
  await remove.click();
  await expect(cancel).toBeFocused();
  await accept.click();
  await expect(archived).toBeHidden();
});
