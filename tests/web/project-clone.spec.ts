import { expect, test } from "@playwright/test";

test("clones a project through the command palette with the configured destination layout", async ({ page }) => {
  await page.goto("/");
  const id = (key: string) => page.getByTestId(key);
  await id("nav-settings").click();
  await id("settings-nav-workspaces").click();
  const source = id("settings-page-workspaces").getByText(/\/repo$/).first();
  await expect(source).toBeVisible();
  const repository = await source.textContent();
  if (!repository) throw new Error("Missing sandbox repository path");
  const base = repository.slice(0, -"/repo".length);
  const baseSetting = id("setting-clone-base").getByRole("textbox");
  await baseSetting.fill(base);
  await baseSetting.press("Enter");
  await id("setting-clone-host-folders").click();
  await id("settings-back").click();
  await expect(id("settings")).toBeHidden();

  await id("nav-search").click();
  await id("search-command").getByRole("textbox").fill("clone repository");
  await id("search-dialog").getByText("Clone repository", { exact: true }).click();
  const remote = id("clone-url").getByRole("textbox");
  const destination = id("clone-destination").getByRole("textbox");
  await remote.fill("org/repo");
  await expect(destination).toHaveValue(base + "/github.com/org/repo");
  await remote.fill("./repo");
  await expect(destination).toHaveValue(base + "/repo");
  await remote.fill("https://github.com/org/repo.git");
  await expect(destination).toHaveValue(base + "/github.com/org/repo");
  await remote.fill(repository);
  await expect(destination).toHaveValue(repository);
  await destination.fill(base + "/web-clone");
  await id("clone-submit").click();
  await expect(id("project-prompt")).toBeHidden();
  await expect(id("new-project-menu").filter({ visible: true }).last()).toContainText("web-clone");
  await expect(id("new-worktree-toggle").filter({ visible: true }).last()).toBeVisible();
});
