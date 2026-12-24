import { expect, test, type Page } from "@playwright/test";
import { observePeer, startPeer } from "./daemon";

const alpha = "/work/alpha";
const beta = "/work/beta";

function project(path: string) {
  return { project_id: path === alpha ? "proj_alpha" : "proj_beta", name: path.split("/").at(-1), workspace_root: path, created_at: 1, updated_at: 1 };
}

async function history(page: Page, fresh = false) {
  let announce: (path: string) => void;
  const deferred = new Set<string>();
  const added = new Set<string>();
  const created: string[] = [];
  const imported: string[] = [];
  const waiting = Promise.withResolvers<void>();
  const release = Promise.withResolvers<void>();
  let scans = 0;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    let seq = 0;
    announce = (path) => {
      added.add(path);
      route.send(JSON.stringify({ stream: "env", seq: ++seq, event: { type: "project_upserted", project: project(path) } }));
    };
    server.onMessage((wire) => {
      const frame = JSON.parse(String(wire));
      if (frame.stream === "env") {
        seq = Math.max(seq + 1, frame.seq);
        frame.seq = seq;
      }
      if (frame.result?.projects && frame.result?.threads) {
        frame.result.projects = [...(fresh ? [] : frame.result.projects), ...[...added].map(project)];
        if (fresh) frame.result.threads = [];
        seq = frame.result.env_seq;
      }
      route.send(JSON.stringify(frame));
    });
    route.onMessage(async (wire) => {
      const { id, op, params } = JSON.parse(String(wire));
      const reply = (result: unknown) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "agent.workspaceCatalog" && params.catalog === "agent_sessions") {
        scans++;
        reply({ scanned_at: Date.now(), truncated: false, candidates: [alpha, beta].map((path) => ({
          path, title: project(path).name, sources: ["codex"], thread_count: 3, git: { repository: "demo", remote_key: null }, last_active_at: Date.now() - 2000,
          project_id: added.has(path) ? project(path).project_id : null,
        })) });
      } else if (op === "project.create") {
        const path = params.workspace_root;
        created.push(path);
        if (!deferred.has(path)) announce(path);
        else added.add(path);
        reply(project(path));
      } else if (op === "agent.sessionImport") {
        const path = params.expected_workspace_root;
        imported.push(path);
        if (path === beta && imported.filter((name) => name === beta).length === 1) {
          waiting.resolve();
          await release.promise;
          reply({ imported_count: 2, skipped_count: 1 });
        } else reply({ imported_count: 1, skipped_count: 0 });
      } else server.send(wire);
    });
  });
  return { added, created, imported, deferred, announce: (path: string) => announce(path), scans: () => scans, waiting: waiting.promise, release: () => release.resolve() };
}

async function fromAbout(page: Page) {
  await page.goto("/");
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-about").click();
  await page.getByTestId("about-open-welcome").click();
  await expect(page.getByTestId("welcome")).toBeVisible();
}

test("reopened setup has a way back and keeps the action on screen in a small window", async ({ page }) => {
  const fixture = await history(page);
  await fromAbout(page);
  await page.setViewportSize({ width: 360, height: 480 });
  await expect(page.getByTestId("welcome-start")).toBeInViewport({ ratio: 1 });
  await expect(page.getByTestId("open-drawer")).toHaveCount(0);
  await expect(page.getByTestId("welcome-back")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("settings-page-about")).toBeVisible();
  await page.getByTestId("about-open-welcome").click();
  await page.getByTestId("welcome-back").click();
  await expect(page.getByTestId("settings-page-about")).toBeVisible();
  expect(fixture.scans()).toBe(0);
});

test("first launch offers a machine without opening hidden navigation or reading project history", async ({ page }) => {
  const fixture = await history(page, true);
  await page.goto("/");
  await expect(page.getByTestId("welcome")).toBeVisible();
  await page.getByTestId("welcome-join-computer").click();
  await expect(page.getByTestId("pair-link").locator("input")).toBeFocused();
  await page.getByTestId("pair-cancel").click();
  await expect(page.getByTestId("welcome")).toBeVisible();
  await page.getByTestId("welcome-add-machine").click();
  await expect(page.getByTestId("add-machine-link")).toBeVisible();
  await page.getByTestId("add-machine-link").click();
  await page.getByTestId("pair-cancel").click();
  await page.getByTestId("settings-back").click();
  await expect(page.getByTestId("welcome")).toBeVisible();
  await page.getByTestId("welcome-start").click();
  await expect(page.getByTestId("nav-settings")).toBeVisible();
  await page.reload();
  await expect(page.getByTestId("nav-settings")).toBeVisible();
  await expect(page.getByTestId("welcome")).toHaveCount(0);
  await expect(page.getByTestId("empty-add-project")).toBeVisible();
  await page.getByTestId("empty-join-computer").click();
  await expect(page.getByTestId("pair-link").locator("input")).toBeFocused();
  await page.getByTestId("pair-cancel").click();
  await expect(page.getByTestId("pair-dialog")).toHaveCount(0);
  expect(fixture.scans()).toBe(0);
});

test("losing the inviter after pairing does not ask a one-way browser to fix return access", async ({ page }) => {
  const peer = await startPeer();
  const owner = await observePeer(peer);
  try {
    await history(page, true);
    const grant = await owner.call("remote.computer.invite");
    const link = new URL("/pair", grant.origin);
    link.hash = new URLSearchParams({ computer: grant.code }).toString();
    await page.routeWebSocket((url) => url.host === link.host && url.pathname === "/ws", (route) => {
      owner.close();
      route.connectToServer();
    });
    await page.goto("/");
    const id = (name: string) => page.getByTestId(name);
    await id("welcome-join-computer").click();
    await id("pair-link").locator("input").fill(link.href);
    await id("pair-continue").click();
    await expect(id("pair-connect")).toHaveText("One way only");
    await id("pair-connect").click();
    await expect(id("pair-error")).toContainText("confirmation of your one-way connection");
    await expect(id("pair-new-invitation")).toHaveCount(0);
    await expect(id("pair-open-sharing")).toHaveCount(0);
    await id("pair-cancel").click();
    await expect(id("pair-dialog")).toHaveCount(0);
    await expect(id("nav-settings")).toBeVisible();
  } finally {
    owner.close();
    await peer.stop();
  }
});

test("a fresh browser can accept an invitation without offering its host for return access", async ({ page }) => {
  const peer = await startPeer();
  const owner = await observePeer(peer);
  try {
    const fixture = await history(page, true);
    await peer.run("environment", "name", "Desktop in studio");
    const grant = await owner.call("remote.computer.invite");
    const link = new URL("/pair", grant.origin);
    link.hash = new URLSearchParams({ computer: grant.code }).toString();
    const landing = await page.context().newPage();
    await landing.addInitScript(() => {
      let copied = "";
      Object.defineProperty(navigator, "clipboard", { value: {
        writeText: async (text: string) => { copied = text; },
        readText: async () => copied,
      } });
    });
    await landing.goto(link.href);
    await expect(landing.getByText("Continue in browser")).toBeHidden();
    const launch = await landing.getByRole("link", { name: "Open s1code" }).getAttribute("href");
    expect(new URL(launch ?? "").searchParams.get("pairingUrl")).toBe(link.href);
    expect(new URL(landing.url()).hash).toBe("");
    const download = landing.getByRole("link", { name: "Download s1code" });
    await expect(download).toHaveAttribute("href", "https://s1code.dev/#download");
    await expect(download).toHaveAttribute("rel", /noreferrer/);
    await landing.getByRole("button", { name: "Copy invitation" }).click();
    await expect(landing.getByRole("status")).toHaveText("Invitation copied");
    expect(await landing.evaluate(async href => (await navigator.clipboard.readText()) === href, link.href)).toBe(true);
    expect((await landing.locator("body").innerText()).includes(grant.code)).toBe(false);
    await landing.goto(link.origin + "/pair#token=wrong&computer=ambiguous");
    await expect(landing.getByText("This invitation is incomplete. Ask for a new link.")).toBeVisible();
    await expect(landing.getByRole("link", { name: "Open s1code" })).toHaveCount(0);
    expect(new URL(landing.url()).hash).toBe("");
    await landing.close();
    await page.goto("/");
    const id = (name: string) => page.getByTestId(name);
    await id("welcome-join-computer").click();
    await id("pair-link").locator("input").fill(link.href);
    await expect(id("pair-link").locator("input")).toHaveAttribute("type", "password");
    await id("pair-continue").click();
    await expect(id("pair-preview")).toContainText("Desktop in studio");
    await expect(id("pair-just-here")).toHaveCount(0);
    await expect(id("pair-connect")).toHaveText("One way only");
    const answer = owner.call("remote.computer.wait", { id: grant.id });
    await id("pair-connect").click();
    await expect(id("pair-dialog")).toHaveCount(0);
    await expect(id("welcome")).toHaveCount(0);
    expect((await answer).address).toBeNull();
    expect(fixture.scans()).toBe(0);
    const machine = page.getByTestId(/^empty-machine-/);
    await expect(machine).toContainText("Desktop in studio");
    await expect(machine).toContainText("Online");
    const add = page.getByTestId(/^empty-remote-project-/);
    await add.click();
    await expect(id("add-project-machine")).toContainText("Desktop in studio");
    await id("add-project").getByTestId("dialog-close").click();
    await expect(id("add-project")).toHaveCount(0);
    await expect(id("settings")).toHaveCount(0);
    await page.reload();
    await expect(id("nav-settings")).toBeVisible();
    await expect(id("welcome")).toHaveCount(0);
    await expect(machine).toContainText("Online");
    await machine.click();
    await expect(id("env-map-details")).toContainText("Desktop in studio");
    await id("machine-add-project").click();
    await expect(id("add-project-machine")).toContainText("Desktop in studio");
  } finally {
    owner.close();
    await peer.stop();
  }
});

test("a read-only computer stays visible without offering to create projects there", async ({ page }) => {
  const peer = await startPeer();
  try {
    await history(page, true);
    await peer.run("environment", "name", "Read-only laptop");
    await page.goto("/");
    const id = (name: string) => page.getByTestId(name);
    await id("welcome-join-computer").click();
    await id("pair-link").locator("input").fill(peer.invitation("orchestration:read").href);
    await id("pair-continue").click();
    await id("pair-connect").click();
    const machine = page.getByTestId(/^empty-machine-/);
    await expect(machine).toContainText("Read-only laptop");
    await expect(machine).toContainText("Online");
    await expect(page.getByTestId(/^empty-remote-project-/)).toHaveCount(0);
    await id("empty-add-project").click();
    await id("add-project-machine").click();
    const readOnly = page.getByTestId(/^add-project-machine-(?!local$|list$)/).filter({ hasText: "Read-only laptop" });
    await expect(readOnly).toContainText("Read only");
    await page.keyboard.press("Escape");
    await expect(id("add-project-machines")).toHaveCount(0);
    await id("add-project").getByTestId("dialog-close").click();
    await expect(id("add-project")).toHaveCount(0);
    await machine.click();
    await expect(id("env-map-details")).toContainText("Read-only laptop");
    await expect(id("machine-add-project")).toHaveCount(0);
  } finally {
    await peer.stop();
  }
});

test("a first import stays visible across project events and retries only unfinished history", async ({ page }) => {
  const fixture = await history(page, true);
  await page.goto("/");
  await page.getByTestId("welcome-projects-find").click();
  await expect(page.getByTestId("welcome-start")).toContainText("Import 2");
  await page.getByTestId("welcome-start").click();
  await fixture.waiting;
  try {
    await expect(page.getByTestId("welcome-start")).toBeDisabled();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("welcome")).toBeVisible();
  } finally {
    fixture.release();
  }
  await expect(page.getByTestId("welcome-import-error")).toContainText("1 chat");
  await expect(page.getByTestId("welcome-start")).toContainText("Retry");
  await page.getByTestId("welcome-start").click();
  await expect(page.getByTestId("welcome")).toHaveCount(0);
  expect(fixture.created).toEqual([alpha, beta]);
  expect(fixture.imported).toEqual([alpha, beta, beta]);
});

test("project selection survives closing setup and an existing project is only imported by choice", async ({ page }) => {
  const fixture = await history(page);
  fixture.added.add(beta);
  await fromAbout(page);
  await page.getByTestId("welcome-projects-find").click();
  const second = page.getByTestId("welcome-project-" + beta);
  await expect(second.getByRole("checkbox")).not.toBeChecked();
  await second.getByText("beta", { exact: true }).click();
  await expect(second.getByRole("checkbox")).toBeChecked();
  await page.getByTestId("welcome-back").click();
  await page.getByTestId("about-open-welcome").click();
  await expect(second.getByRole("checkbox")).toBeChecked();
  expect(fixture.imported).toEqual([]);
  await page.getByTestId("welcome-back").click();
});

test("Projects imports on demand and preserves incomplete picks across reloads", async ({ page }) => {
  const fixture = await history(page);
  const open = async () => {
    await page.getByTestId("nav-settings").click();
    await page.getByTestId("settings-nav-projects").click();
    await page.getByTestId("workspace-import").click();
    await expect(page.getByTestId("welcome-project-" + beta)).toBeVisible();
  };
  await page.goto("/");
  await open();
  await page.getByTestId("welcome-start").click();
  await fixture.waiting;
  fixture.release();
  await expect(page.getByTestId("welcome-import-error")).toBeVisible();
  await page.reload();
  await open();
  await expect(page.getByTestId("welcome-project-" + alpha).getByRole("checkbox")).not.toBeChecked();
  await expect(page.getByTestId("welcome-project-" + beta).getByRole("checkbox")).toBeChecked();
  await page.getByTestId("welcome-start").click();
  await expect(page.getByTestId("welcome")).toHaveCount(0);
  expect(fixture.imported).toEqual([alpha, beta, beta]);
  expect(fixture.created).toEqual([alpha, beta]);
});

test("fresh launch does not offer a workspace that disappears when the first snapshot arrives", async ({ page }) => {
  const snapshot = Promise.withResolvers<void>();
  const release = Promise.withResolvers<void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage(async (wire) => {
      const frame = JSON.parse(String(wire));
      if (frame.result?.projects && frame.result?.threads) {
        snapshot.resolve();
        await release.promise;
        frame.result.projects = [];
        frame.result.threads = [];
      }
      route.send(JSON.stringify(frame));
    });
  });
  await page.goto("/");
  await snapshot.promise;
  try {
    await expect(page.getByTestId("nav-settings")).toHaveCount(0);
    await expect(page.getByTestId("welcome-pending")).toBeVisible();
  } finally {
    release.resolve();
  }
  await expect(page.getByTestId("welcome-headline")).toBeVisible();
  await expect(page.getByTestId("welcome-pending")).toHaveCount(0);
});

test("finding projects on a phone brings the first selection into view above the import action", async ({ page }) => {
  await history(page, true);
  await page.setViewportSize({ width: 360, height: 480 });
  await page.goto("/");
  await page.getByTestId("welcome-projects-find").click();
  const first = page.getByTestId("welcome-project-" + alpha);
  await expect(page.getByTestId("welcome-start")).toContainText("Import 2");
  await expect(first.getByRole("checkbox")).toBeInViewport({ ratio: 1 });
  await expect(page.getByTestId("welcome-all")).toBeInViewport({ ratio: 1 });
  await expect(page.getByTestId("welcome-start")).toBeInViewport({ ratio: 1 });
  const selection = await first.boundingBox();
  const action = await page.getByTestId("welcome-start").boundingBox();
  expect(selection!.y + selection!.height).toBeLessThan(action!.y);
  await first.getByText("alpha", { exact: true }).click();
  await expect(first.getByRole("checkbox")).not.toBeChecked();
  await expect(page.getByTestId("welcome-start")).toContainText("Import 1");
});

test("a project added from another window leaves the recommendations but can still be picked explicitly", async ({ page }) => {
  const fixture = await history(page, true);
  await page.goto("/");
  await page.getByTestId("welcome-projects-find").click();
  const row = page.getByTestId("welcome-project-" + alpha);
  const action = page.getByTestId("welcome-start");
  await expect(action).toContainText("Import 2");
  fixture.announce(alpha);
  await expect(action).toContainText("Import 1");
  await expect(row).toContainText("Already added");
  await expect(row.getByRole("checkbox")).not.toBeChecked();
  await row.getByRole("checkbox").click();
  await expect(action).toContainText("Import 2");
  await page.getByTestId("welcome-rescan").click();
  await expect(row.getByRole("checkbox")).toBeChecked();
  await page.getByTestId("welcome-project-" + beta).getByRole("checkbox").click();
  await action.click();
  await expect(page.getByTestId("welcome")).toHaveCount(0);
  expect(fixture.created).toEqual([]);
  expect(fixture.imported).toEqual([alpha]);
});

test("editing one choice does not turn other recommendations into explicit choices", async ({ page }) => {
  const fixture = await history(page, true);
  await page.goto("/");
  await page.getByTestId("welcome-projects-find").click();
  const first = page.getByTestId("welcome-project-" + alpha);
  const second = page.getByTestId("welcome-project-" + beta);
  await expect(first.getByRole("checkbox")).toBeChecked();
  await second.getByRole("checkbox").click();
  await expect(second.getByRole("checkbox")).not.toBeChecked();
  fixture.announce(alpha);
  await expect(first).toContainText("Already added");
  await expect(first.getByRole("checkbox")).not.toBeChecked();
  await page.getByTestId("welcome-start").click();
  await expect(page.getByTestId("welcome")).toHaveCount(0);
  expect(fixture.imported).toEqual([]);
});

for (const arrives of [true, false]) {
  test("a delayed project event " + (arrives ? "opens the imported project" : "cannot hold setup open forever"), async ({ page }) => {
    if (!arrives) await page.clock.install();
    const fixture = await history(page, true);
    fixture.deferred.add(alpha);
    await page.goto("/");
    await page.getByTestId("welcome-projects-find").click();
    await page.getByTestId("welcome-project-" + beta).getByRole("checkbox").click();
    const action = page.getByTestId("welcome-start");
    await expect(action).toContainText("Import 1");
    await action.click();
    await expect(action).toContainText("Opening project");
    await expect(action).toBeDisabled();
    if (arrives) fixture.announce(alpha);
    else await page.clock.fastForward(10_001);
    await expect(page.getByTestId("nav-settings")).toBeVisible();
    if (arrives) await expect(page.getByTestId("new-project-menu")).toContainText("alpha");
    expect(fixture.created).toEqual([alpha]);
    expect(fixture.imported).toEqual([alpha]);
  });
}
