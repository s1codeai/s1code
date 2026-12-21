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
  const remote = id("add-project-repository-search").getByRole("textbox");
  const parent = id("add-project-place");
  const leaf = id("add-project-leaf").getByRole("textbox");
  await id("add-project-repository").click();
  await expect(remote).toBeFocused();
  await remote.fill("org/repo");
  await id("add-project-clone-org/repo").click();
  await expect(parent).toHaveAccessibleName(/\/github\.com\/org$/);
  await expect(leaf).toHaveValue("repo");
  await expect(id("add-project-name").getByRole("textbox")).toHaveValue("repo");
  await id("add-project-repository").click();
  await remote.fill("https://github.com/org/repo/pull/12");
  await id("add-project-clone-org/repo").click();
  await expect(parent).toHaveAccessibleName(/\/github\.com\/org$/);
  await id("add-project-repository").click();
  await remote.fill(`file://${repository}`);
  await id(`add-project-clone-file://${repository}`).click();
  await expect(parent).not.toHaveAccessibleName(/github\.com/);
  await expect(leaf).toHaveValue("repo");
  await leaf.fill("web-clone");
  await id("add-project-submit").click();
  await expect(id("add-project")).toBeHidden();
  await expect(id("new-project-menu").filter({ visible: true }).last()).toContainText("web-clone");
  await expect(id("new-worktree-toggle").filter({ visible: true }).last()).toBeVisible();
});

test("a GitHub clone the app cannot read points to the install page from the new chat", async ({ page, context }) => {
  let repository = "";
  await context.route("https://github.com/**", (route) => route.fulfill({ contentType: "text/html", body: "" }));
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (frame.op === "sourceControl.appAccess") {
        route.send(JSON.stringify({ id: frame.id, ok: true, result: { status: "not-covered" } }));
        return;
      }
      if (frame.op === "projectClone.start") frame.params.remoteUrl = `file://${repository}`;
      server.send(JSON.stringify(frame));
    });
  });
  await page.goto("/");
  const id = (key: string) => page.getByTestId(key);
  await id("nav-settings").click();
  await id("settings-nav-workspaces").click();
  const source = id("settings-page-workspaces").getByText(/\/repo$/).first();
  await expect(source).toBeVisible();
  repository = (await source.textContent()) ?? "";
  if (!repository) throw new Error("Missing sandbox repository path");
  await id("settings-back").click();
  await expect(id("settings")).toBeHidden();

  await id("nav-search").click();
  await id("search-command").getByRole("textbox").fill("clone repository");
  await id("search-dialog").getByText("Clone repository", { exact: true }).click();
  await id("add-project-repository").click();
  await id("add-project-repository-search").getByRole("textbox").fill("https://github.com/org/repo");
  await id("add-project-clone-org/repo").click();
  await id("add-project-place").click();
  await id("folder-chooser-search").getByRole("textbox").fill(`${repository.slice(0, -"/repo".length)}/`);
  await expect(id("folder-chooser-row-repo")).toBeVisible();
  await id("folder-chooser-choose").click();
  await id("add-project-leaf").getByRole("textbox").fill("app-access-clone");
  await id("add-project-submit").click();
  await expect(id("add-project")).toBeHidden();
  await expect(id("new-project-menu").filter({ visible: true }).last()).toContainText("app-access-clone");

  const chip = id("github-app-access").filter({ visible: true });
  await expect(chip).toContainText("Give s1code-app access to org");
  const opened = page.waitForEvent("popup");
  await chip.click();
  await (await opened).waitForURL(/github\.com\/apps\/s1code-app\/installations\/new/);
  await id("github-app-access-dismiss").filter({ visible: true }).click();
  await expect(id("github-app-access")).toHaveCount(0);

  await id("sidebar").getByRole("button", { name: "app-access-clone", exact: true }).click({ button: "right" });
  await id("workspace-menu-remove").click();
  await id("confirm-accept").click();
  await expect(id("sidebar").getByRole("button", { name: "app-access-clone", exact: true })).toHaveCount(0);
});
