import { expect, test as base, type Page } from "@playwright/test";
import { observePeer, startPeer, type Peer } from "./daemon";
import { closeAddMachine, openMachines, pairFromMachines } from "./pairing";

async function controls(page: Page, peer: Peer) {
  const observer = await observePeer(peer);
  const id = (key: string) => page.getByTestId(key);
  try {
    const first = await observer.call("env.subscribe");
    let seq = first.env_seq;
    const edit = (name: string, press: () => Promise<void> = () => id(name).click()) => base.step("Save " + name, async () => {
      const change = observer.event((frame) => frame.seq > seq && frame.event?.type === "settings_changed");
      await press();
      const next = await change;
      seq = next.seq;
      return next.event.settings;
    });
    const choose = async (control: string, value: string) => {
      await id(control).click();
      return edit(control + "-" + value);
    };
    const changeSwitch = async (control: string) => {
      const before = await id(control).isChecked();
      await edit(control);
      await expect(id(control)).toBeChecked({ checked: !before });
      return !before;
    };
    await peer.run("environment", "name", "Test machine");
    await page.goto("/");
    await openMachines(page);
    await pairFromMachines(page, peer.invitation().href);
    const card = page.getByTestId(/^env-map-node-[0-9a-f]{8}-/);
    await expect(card).toHaveAttribute("aria-selected", "true");
    const envId = (await card.getAttribute("data-testid"))!.slice("env-map-node-".length);
    const reload = async () => {
      await page.reload();
      await openMachines(page);
      await card.click();
      await expect(id("env-remote-status-" + envId)).toHaveText(/^Connected · /);
    };
    const go = async (section: string) => {
      await id("settings-nav-" + section).click();
      await expect(id("settings-page-" + section)).toBeVisible();
      await expect(id(section === "agents" ? "providers-target" : "settings-scope-machine")).toContainText("Test machine");
    };
    return { id, envId, go, edit, choose, changeSwitch, reload, close: observer.close };
  } catch (error) {
    observer.close();
    throw error;
  }
}

const test = base.extend<{ machine: Awaited<ReturnType<typeof controls>> }>({
  machine: async ({ page }, use) => {
    const peer = await startPeer();
    try {
      const machine = await controls(page, peer);
      try { await use(machine); } finally { machine.close(); }
    } finally { await peer.stop(); }
  },
});

test("chat defaults, permissions, Git and agents survive reconnect only on the chosen machine", async ({ machine }) => {
  const { go, id, edit, choose, changeSwitch, reload } = machine;
  await go("chat");
  await edit("setting-default-workspace-worktree");
  await edit("setting-follow-up-steer");
  const resume = await changeSwitch("setting-continue-after-restart");
  await go("permissions");
  await edit("setting-default-permission-autoAcceptEdits");
  await expect(id("setting-default-permission-autoAcceptEdits")).toBeChecked();
  await go("git");
  await edit("setting-commit-style-conventionalCommits");
  await choose("setting-default-merge-method", "squash");
  const switches = ["setting-remove-agent-credits", "setting-follow-pr-templates", "setting-review-guides", "settings-auto-pull"];
  const changed = new Map<string, boolean>();
  for (const name of switches) changed.set(name, await changeSwitch(name));
  await choose("setting-git-fetch-interval", "0");
  await go("agents");
  await choose("setting-health-interval", "15");
  const checks = await changeSwitch("setting-agent-update-checks");
  await reload();
  await go("agents");
  await expect(id("setting-health-interval")).toContainText("15");
  await expect(id("setting-agent-update-checks")).toBeChecked({ checked: checks });
  await go("git");
  await expect(id("setting-commit-style-conventionalCommits")).toHaveAttribute("aria-selected", "true");
  await expect(id("setting-default-merge-method")).toContainText("Squash");
  for (const [name, value] of changed) await expect(id(name)).toBeChecked({ checked: value });
  await expect(id("setting-git-fetch-interval")).toHaveText("Off");
  await go("permissions");
  await expect(id("setting-default-permission-autoAcceptEdits")).toBeChecked();
  await go("chat");
  await expect(id("setting-continue-after-restart")).toBeChecked({ checked: resume });
  await expect(id("setting-follow-up-steer")).toHaveAttribute("aria-selected", "true");
  await expect(id("setting-default-workspace-worktree")).toHaveAttribute("aria-selected", "true");
  await id("settings-scope-machine").click();
  await id("settings-scope-machine-local").click();
  await expect(id("setting-default-workspace-local")).toHaveAttribute("aria-selected", "true");
  await id("settings-nav-permissions").click();
  await expect(id("setting-default-permission-approvalRequired")).toBeChecked();
});

test("worktree cleanup and storage choices survive leaving and returning without running cleanup", async ({ machine }) => {
  const { go, id, edit, choose, changeSwitch, reload } = machine;
  await go("worktrees");
  const origin = await changeSwitch("setting-worktrees-start-from-origin");
  await choose("setting-worktree-submodules", "none");
  await changeSwitch("worktree-cleanup-auto");
  await expect(id("worktree-cleanup-auto")).not.toBeChecked();
  await changeSwitch("worktree-budget");
  const budget = id("worktree-budget-days").getByRole("textbox");
  await budget.fill("0");
  await budget.press("Enter");
  await expect(budget).not.toHaveValue("0");
  await budget.fill("7");
  await edit("worktree budget", () => budget.press("Enter"));
  await id("worktree-cleanup-rules").click();
  const switches = ["worktree-cleanup-on-delete", "worktree-cleanup-on-merge", "worktree-cleanup-unchanged"];
  const changed = new Map<string, boolean>();
  for (const name of switches) changed.set(name, await changeSwitch(name));
  await choose("worktree-cleanup-settled-days", "7");
  await choose("worktree-cleanup-after-days", "60");
  await choose("worktree-cache-idle-days", "14");
  await id("settings-subpage-back").click();
  await id("worktree-list-open").click();
  await expect(id("settings-managed-worktrees")).toBeVisible();
  await id("settings-subpage-back").click();
  await reload();
  await go("worktrees");
  await expect(id("worktree-cleanup-auto")).not.toBeChecked();
  await expect(budget).toHaveValue("7");
  await expect(id("setting-worktrees-start-from-origin")).toBeChecked({ checked: origin });
  await expect(id("setting-worktree-submodules")).toContainText("Skip");
  await id("worktree-cleanup-rules").click();
  for (const [name, value] of changed) await expect(id(name)).toBeChecked({ checked: value });
  await expect(id("worktree-cleanup-settled-days")).toContainText("7 days");
  await expect(id("worktree-cleanup-after-days")).toContainText("60 days");
  await expect(id("worktree-cache-idle-days")).toContainText("14 days");
  await id("settings-subpage-back").click();
  await changeSwitch("worktree-budget");
  await expect(budget).toHaveCount(0);
});

test("browser access and a new profile can be changed, cancelled and restored to private browsing", async ({ page, machine }) => {
  const { go, id, changeSwitch, edit, reload } = machine;
  await go("browser");
  await changeSwitch("setting-browser-access");
  await changeSwitch("setting-browser-access");
  await id("setting-browser-source").click();
  await id("setting-browser-source-connected").click();
  await expect(id("browser-connection-risk")).toBeVisible();
  await id("browser-source-input").getByRole("textbox").fill("not a URL");
  await expect(id("browser-source-save")).toBeDisabled();
  await id("dialog-close").click();
  await expect(id("setting-browser-source")).toContainText("Automatic");
  await id("setting-browser-profile").click();
  await id("browser-profile-add").click();
  await expect(id("browser-editor-save")).toBeDisabled();
  const input = id("browser-editor-input").getByRole("textbox");
  await input.fill("Review profile");
  await edit("browser-editor-save");
  const list = id("settings-page-browser");
  await expect(list).toContainText("Review profile");
  await edit("default profile", () => page.getByTestId(/^browser-profile-use-[0-9A-Z]{26}$/).click());
  const more = page.getByTestId(/^browser-profile-[0-9A-Z]{26}$/);
  await more.click();
  await id("browser-profile-rename").click();
  await input.fill("Saved profile");
  await edit("browser-editor-save");
  await expect(list).toContainText("Saved profile");
  await reload();
  await go("browser");
  await expect(id("setting-browser-profile")).toContainText("Saved profile");
  await id("setting-browser-profile").click();
  await more.click();
  await id("browser-profile-remove").click();
  await id("confirm-cancel").click();
  await expect(list).toContainText("Saved profile");
  await more.click();
  await id("browser-profile-remove").click();
  await edit("confirm-accept");
  await expect(list).not.toContainText("Saved profile");
  await id("settings-subpage-back").click();
  await expect(id("setting-browser-profile")).toContainText("Incognito");
});

test("an in-flight browser permission change stays on its original machine", async ({ page }) => {
  const peer = await startPeer();
  const observer = await observePeer(peer);
  const id = (key: string) => page.getByTestId(key);
  const release = Promise.withResolvers<void>();
  const requested = Promise.withResolvers<void>();
  const localWrite = Promise.withResolvers<"local">();
  try {
    await observer.call("settings.update", { browser: { kind: "agent_access", enabled: false } });
    await observer.call("env.subscribe");
    await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
      const server = route.connectToServer();
      let settings: { browser: { source: string; agent_access: boolean } };
      server.onMessage((wire) => {
        const frame = JSON.parse(String(wire));
        if (frame.result?.settings) {
          settings = frame.result.settings;
          settings.browser = { source: "disabled", agent_access: false };
        }
        route.send(JSON.stringify(frame));
      });
      route.onMessage(async (wire) => {
        const message = JSON.parse(String(wire));
        const change = message.op === "settings.update" && message.params.browser;
        if (change?.kind === "source") {
          requested.resolve();
          await release.promise;
          settings.browser.source = "automatic";
          route.send(JSON.stringify({ id: message.id, ok: true, result: settings }));
        } else if (change?.kind === "agent_access") {
          localWrite.resolve("local");
          settings.browser.agent_access = true;
          route.send(JSON.stringify({ id: message.id, ok: true, result: settings }));
        } else server.send(wire);
      });
    });
    await page.goto("/");
    await openMachines(page);
    await pairFromMachines(page, peer.invitation().href);
    await expect(page.getByTestId(/^env-remote-status-/)).toHaveText(/^Connected · /);
    await id("settings-nav-browser").click();
    await id("settings-scope-machine").click();
    await id("settings-scope-machine-local").click();
    await expect(id("setting-browser-access")).not.toBeChecked();
    await expect(id("setting-browser-source")).toHaveCount(0);
    await id("setting-browser-access").click();
    await requested.promise;
    await id("settings-scope-machine").click();
    await page.getByTestId(/^settings-scope-machine-[0-9a-f]{8}-/).click();
    await expect(id("setting-browser-source")).toBeVisible();
    const remote = observer.event((frame) => frame.event?.type === "settings_changed").then(() => "remote");
    release.resolve();
    expect(await Promise.race([remote, localWrite.promise])).toBe("local");
    expect((await observer.call("settings.get")).browser.agent_access).toBe(false);
  } finally {
    release.resolve();
    observer.close();
    await peer.stop();
  }
});

test("a local-only search result returns to this machine and focuses the exact control", async ({ page, machine }) => {
  const { id, envId } = machine;
  const input = id("settings-search").getByRole("textbox");
  for (const [query, key] of [
    ["保持唤醒", "settings.env.keepAwake"],
    ["Restart", "settings.page.machines-local"],
  ]) {
    await id("env-map-node-" + envId).click();
    await expect(id("env-map-node-" + envId)).toHaveAttribute("aria-selected", "true");
    await input.fill(query);
    await id("settings-result-" + key).click();
    await expect(id("env-map-node-local")).toHaveAttribute("aria-selected", "true");
    const row = id("settings-row-" + key);
    await expect(row).toBeFocused();
    await expect(row).toBeInViewport();
    await expect(id("env-remote-menu-local")).toBeVisible();
  }
});

test("selecting one machine in the map stops aggregating usage", async ({ machine }) => {
  const { id } = machine;
  await id("settings-nav-usage").click();
  await id("usage-machine").click();
  await id("usage-machine-all").click();
  await expect(id("usage-machine")).toHaveText("All machines");
  await id("settings-nav-machines").click();
  await id("env-map-node-local").click();
  await expect(id("env-map-node-local")).toHaveAttribute("aria-selected", "true");
  await id("settings-nav-usage").click();
  await expect(id("usage-machine")).not.toHaveText("All machines");
  await expect(id("usage-machine")).not.toContainText("Test machine");
});

test("search only offers machine actions supported by this client and the selected host", async ({ page, machine }) => {
  const { id } = machine;
  const input = id("settings-search").getByRole("textbox");
  await input.fill("SSH address for your editor");
  await expect(id("settings-results")).toBeVisible();
  await expect(page.getByTestId(/^settings-result-(machines|settings.page.machines)/)).toHaveCount(0);
  await input.fill("配对链接");
  await id("settings-result-machines.add").click();
  await expect(id("add-machine")).toBeVisible();
  await closeAddMachine(page);
  await input.fill("Test machine");
  await page.getByTestId(/^settings-result-settings.page.machines-/).click();
  await expect(id("env-map-details")).toContainText("Test machine");
  await expect(id("sharing-devices")).toHaveAttribute("aria-expanded", "false");
  await input.fill("Invite a device");
  await id("settings-result-sharing.invite").click();
  await expect(id("sharing-devices")).toHaveAttribute("aria-expanded", "true");
  await expect(id("sharing-create")).toBeVisible();
  await expect(id("env-map-details")).toContainText("Test machine");
});

test("a connected browser has no invisible profile search target", async ({ machine }) => {
  const { id, go, edit } = machine;
  await go("browser");
  await id("setting-browser-source").click();
  await id("setting-browser-source-connected").click();
  await id("browser-source-input").getByRole("textbox").fill("http://127.0.0.1:9222");
  await edit("browser-source-save");
  await expect(id("setting-browser-profile")).toHaveCount(0);
  const search = id("settings-search").getByRole("textbox");
  await search.fill("Incognito");
  await expect(id("settings-results")).toBeVisible();
  await expect(id("settings-result-settings.browser.profile")).toHaveCount(0);
  await search.press("Escape");
  await id("setting-browser-source").click();
  await edit("setting-browser-source-automatic");
  await expect(id("setting-browser-profile")).toBeVisible();
  await search.fill("Incognito");
  await id("settings-result-settings.browser.profile").click();
  await expect(id("setting-browser-profile")).toBeFocused();
});

for (const entry of ["context menu", "command palette"]) {
  test("project settings opened from the " + entry + " keep the project's own machine on Back", async ({ page, machine }) => {
    const { id } = machine;
    await id("settings-back").click();
    const repo = id("sidebar").getByRole("button", { name: "repo", exact: true });
    await expect(repo).toBeVisible();
    if (entry === "context menu") {
      await repo.click({ button: "right" });
      await id("workspace-menu-settings").click();
    } else {
      await id("nav-search").click();
      await id("search-command").getByRole("textbox").fill("Project settings");
      await page.getByRole("option", { name: "Project settings", exact: true }).click();
    }
    await expect(id("settings-page-project")).toContainText("repo");
    await id("settings-subpage-back").click();
    await expect(id("settings-scope-machine")).toHaveText("Host computer");
    await expect(id("settings-page-projects")).toContainText("repo");
  });
}
