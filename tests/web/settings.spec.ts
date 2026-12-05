import { expect, test, type WebSocketRoute } from "@playwright/test";

test("compact settings keep the search focused and return to the originating result or section", async ({ page }) => {
  await page.setViewportSize({ width: 440, height: 600 });
  await page.goto("/");
  const id = (key: string) => page.getByTestId(key);
  await id("open-drawer").click();
  await id("nav-settings").click();

  const search = id("settings-search").getByRole("textbox");
  await search.press("t");
  await expect(search).toBeFocused();
  await search.pressSequentially("erminal");
  const terminal = id("settings-result-settings.key.toggleTerminal");
  await terminal.press("Enter");
  const row = id("settings-row-settings.key.toggleTerminal");
  await expect(row).toBeFocused();
  await expect(row).toBeInViewport();
  await id("settings-narrow-back").click();
  await expect(terminal).toBeFocused();

  await search.fill("侧聊");
  await id("settings-result-settings.key.newSideChat").click();
  await expect(id("settings-row-settings.key.newSideChat")).toBeFocused();
  await id("settings-narrow-back").click();
  await search.fill("");

  const general = id("settings-nav-general");
  const agents = id("settings-nav-agents");
  const about = id("settings-nav-about");
  await general.focus();
  await general.press("ArrowDown");
  await expect(agents).toBeFocused();
  await agents.press("End");
  await expect(about).toBeFocused();
  await about.press("Home");
  await expect(general).toBeFocused();
  await agents.press("ArrowUp");
  await expect(general).toBeFocused();
  await agents.press("Enter");
  await expect(id("settings-page-agents")).toBeVisible();
  await id("settings-narrow-back").click();
  await expect(agents).toBeFocused();
});

test("follow-up settings reset across clients and provider links focus the matching rows", async ({ page }) => {
  const other = await page.context().newPage();
  let socket: WebSocketRoute | undefined;
  await other.routeWebSocket(/\/s1-dev\/socket\?/, (route) => {
    socket = route.connectToServer();
  });
  const resume = Promise.withResolvers<void>();
  try {
    await Promise.all([page.goto("/"), other.goto("/")]);
    for (const client of [page, other]) {
      await client.getByTestId("nav-settings").click();
      await client.getByTestId("settings-nav-chat").click();
    }
    const id = (key: string) => page.getByTestId(key);
    const otherFollowUp = other.getByTestId("setting-follow-up").filter({ visible: true }).last();
    await id("setting-follow-up").filter({ visible: true }).last().click();
    await id("setting-follow-up-steer").click();
    await expect(otherFollowUp).toContainText("Steer");
    await expect(id("toast").filter({ hasText: "Setting saved" })).toBeVisible();
    await other.route("**/s1-dev/ticket", async (route) => {
      await resume.promise;
      await route.continue();
    });
    const reconnecting = other.waitForRequest("**/s1-dev/ticket");
    if (!socket) throw new Error("Expected the second client to connect to the daemon");
    await socket.close();
    await reconnecting;
    const resetLabel = "Reset Messages while working to default";
    const reset = page.getByRole("button", { name: resetLabel, exact: true });
    await reset.hover();
    await expect(page.getByText(resetLabel, { exact: true })).toBeVisible();
    await reset.press("Enter");
    await expect(id("settings-row-settings.followUp")).toBeFocused();
    await expect(id("settings-row-settings.followUp-reset")).toBeHidden();
    await expect(otherFollowUp).toContainText("Steer");
    resume.resolve();
    await expect(otherFollowUp).toContainText("Queue");

    await id("settings-nav-agents").click();
    const input = id("agent-fake-args").getByRole("textbox");
    await input.fill("--help");
    await input.press("Enter");
    const args = id("settings-row-settings.agent.launchArgs-fake");
    await id("settings-row-settings.agent.launchArgs-fake-reset").press("Enter");
    await expect(args).toBeFocused();
    await expect(input).toHaveValue("");
    for (const provider of ["fake", "claude", "codex", "agy"]) {
      if (provider !== "fake" && !(await id(`agent-${provider}-enabled`).count())) continue;
      await id(`agent-${provider}-open-models`).click();
      const model = id(`settings-row-settings.model.default-${provider}`);
      await expect(model).toBeFocused();
      await expect(model).toBeInViewport();
      await id(`agent-${provider}-open-agents`).click();
      const agent = id(`settings-row-settings.agent.enabled-${provider}`);
      await expect(agent).toBeFocused();
      await expect(agent).toBeInViewport();
    }
  } finally {
    resume.resolve();
    await other.close();
  }
});
