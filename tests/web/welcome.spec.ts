import { expect, test, type Page } from "@playwright/test";
import { observePeer, startPeer } from "./daemon";
import { addWithLink, closeAddMachine, openLinkWay, openMachines } from "./pairing";

const alpha = "/work/alpha";
const beta = "/work/beta";
const linkedMachine = /^env-map-node-[0-9a-f]{8}-/;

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
  return { added, created, imported, deferred, announce: (path: string) => announce(path), waiting: waiting.promise, release: () => release.resolve() };
}

async function openImportPage(page: Page) {
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-projects").click();
  await page.getByTestId("workspace-import").click();
  await expect(page.getByTestId("import-page")).toBeVisible();
}

async function skipFirstRun(page: Page) {
  await page.getByTestId("welcome-skip").click();
  await expect(page.getByTestId("welcome-layer")).toHaveCount(0);
}

test("the first page keeps the machine form one click away and leaves without bringing anything", async ({ page }) => {
  const fixture = await history(page, true);
  await page.goto("/");
  await page.getByTestId("welcome-pair").click();
  await expect(page.getByTestId("add-machine-link").locator("input")).toBeFocused();
  await closeAddMachine(page);
  await expect(page.getByTestId("welcome-skip")).toBeVisible();
  await skipFirstRun(page);
  await page.reload();
  await expect(page.getByTestId("workspaces-empty")).toBeVisible();
  await expect(page.getByTestId("welcome-layer")).toHaveCount(0);
  await openMachines(page);
  await page.getByTestId("machines-add").click();
  await expect(await openLinkWay(page)).toBeFocused();
  await closeAddMachine(page);
  expect(fixture.created).toEqual([]);
});

test("without workspaces the sidebar shows one line, level with the text of its heading", async ({ page }) => {
  await history(page, true);
  await page.goto("/");
  await skipFirstRun(page);
  const left = async (row: string, text: string) => (await page.getByTestId(row).getByText(text, { exact: true }).boundingBox())!.x;
  await expect(page.getByTestId("nav-add-project")).toBeVisible();
  await expect.poll(async () => await left("workspaces-empty", "No workspaces yet") - await left("workspaces-toggle", "Workspaces")).toBe(0);
});

test("adding a project on the computer that just joined ends the first run", async ({ page }) => {
  const peer = await startPeer();
  try {
    const fixture = await history(page, true);
    await peer.run("environment", "name", "Studio desktop");
    await page.goto("/");
    const id = (name: string) => page.getByTestId(name);
    await id("welcome-pair").click();
    await addWithLink(page, peer.invitation().href);
    await id("add-machine-next").click();
    await expect(id("add-machine")).toHaveCount(0);
    await expect(id("welcome-layer")).toHaveCount(0);
    await expect(id("add-project-machine")).toContainText("Studio desktop");
    expect(fixture.created).toEqual([]);
  } finally {
    await peer.stop();
  }
});

test("losing the inviter after pairing still finishes in a browser that only connects one way", async ({ page }) => {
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
    await id("welcome-pair").click();
    await (await openLinkWay(page)).fill(link.href);
    await id("add-machine-submit").click();
    await expect(id("add-machine-review")).toBeVisible();
    await expect(id("add-machine-both")).toHaveCount(0);
    await id("add-machine-submit").click();
    await expect(id("add-machine-ready")).toBeVisible();
    await expect(id("add-machine-error")).toHaveCount(0);
    await closeAddMachine(page);
    await skipFirstRun(page);
    await openMachines(page);
    await expect(page.getByTestId(linkedMachine)).toBeVisible();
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
    await expect.poll(async () => await landing.evaluate(async href => (await navigator.clipboard.readText()) === href, link.href)).toBe(true);
    await expect.poll(async () => (await landing.locator("body").innerText()).includes(grant.code)).toBe(false);
    await landing.goto(link.origin + "/pair#token=wrong&computer=ambiguous");
    await expect(landing.getByText("This invitation is incomplete. Ask for a new link.")).toBeVisible();
    await expect(landing.getByRole("link", { name: "Open s1code" })).toHaveCount(0);
    expect(new URL(landing.url()).hash).toBe("");
    await landing.close();
    await page.goto("/");
    const id = (name: string) => page.getByTestId(name);
    await id("welcome-pair").click();
    const input = await openLinkWay(page);
    await input.fill(link.href);
    await expect(input).toHaveAttribute("type", "password");
    await id("add-machine-submit").click();
    await expect(id("add-machine-review")).toContainText("Desktop in studio");
    await expect(id("add-machine-both")).toHaveCount(0);
    const answer = owner.call("remote.computer.wait", { id: grant.id });
    await id("add-machine-submit").click();
    await expect(id("add-machine-ready")).toContainText("Desktop in studio is ready");
    await closeAddMachine(page);
    await expect(id("welcome-foot-state")).toContainText("Desktop in studio");
    await skipFirstRun(page);
    expect((await answer).address).toBeNull();
    expect(fixture.created).toEqual([]);
    await expect(id("settings")).toHaveCount(0);
    await page.reload();
    await expect(id("nav-settings")).toBeVisible();
    await expect(id("welcome-layer")).toHaveCount(0);
    await openMachines(page);
    await page.getByTestId(linkedMachine).click();
    await expect(id("env-map-details")).toContainText("Desktop in studio");
    await expect(id("env-map-details")).toContainText("Connected");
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
    await id("welcome-pair").click();
    await addWithLink(page, peer.invitation("orchestration:read").href);
    await expect(id("add-machine-next")).toHaveCount(0);
    await closeAddMachine(page);
    await skipFirstRun(page);
    await id("nav-add-project").click();
    await id("add-project-machine").click();
    const readOnly = page.getByTestId(/^add-project-machine-(?!local$|list$)/).filter({ hasText: "Read-only laptop" });
    await expect(readOnly).toContainText("Read only");
    await page.keyboard.press("Escape");
    await expect(id("add-project-machines")).toHaveCount(0);
    await id("add-project").getByTestId("dialog-close").click();
    await expect(id("add-project")).toHaveCount(0);
    await openMachines(page);
    await page.getByTestId(linkedMachine).click();
    await expect(id("env-map-details")).toContainText("Read-only laptop");
    await expect(id("env-map-details")).toContainText("Connected");
    await expect(id("machine-add-project")).toHaveCount(0);
  } finally {
    await peer.stop();
  }
});

test("an import stays open across project events and retries only unfinished history", async ({ page }) => {
  const fixture = await history(page);
  await page.goto("/");
  await openImportPage(page);
  const action = page.getByTestId("import-start");
  await expect(action).toContainText("Import 2");
  await action.click();
  await fixture.waiting;
  try {
    await expect(action).toBeDisabled();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("import-page")).toBeVisible();
  } finally {
    fixture.release();
  }
  await expect(page.getByTestId("import-error")).toContainText("1 chat");
  await expect(action).toContainText("Retry");
  await action.click();
  await expect(page.getByTestId("import-page")).toHaveCount(0);
  await expect(page.getByTestId("new-project-menu")).toContainText("alpha");
  expect(fixture.created).toEqual([alpha, beta]);
  expect(fixture.imported).toEqual([alpha, beta, beta]);
});

test("project selection survives leaving the page and an existing project is only imported by choice", async ({ page }) => {
  const fixture = await history(page);
  fixture.added.add(beta);
  await page.goto("/");
  await openImportPage(page);
  const second = page.getByTestId("import-project-" + beta);
  await expect(second.getByRole("checkbox")).not.toBeChecked();
  await second.getByText("beta", { exact: true }).click();
  await expect(second.getByRole("checkbox")).toBeChecked();
  await page.getByTestId("import-back").click();
  await page.getByTestId("workspace-import").click();
  await expect(second.getByRole("checkbox")).toBeChecked();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("settings-page-projects")).toBeVisible();
  expect(fixture.imported).toEqual([]);
});

test("unfinished picks are still there after a reload", async ({ page }) => {
  const fixture = await history(page);
  await page.goto("/");
  await openImportPage(page);
  await page.getByTestId("import-start").click();
  await fixture.waiting;
  fixture.release();
  await expect(page.getByTestId("import-error")).toBeVisible();
  await page.reload();
  await openImportPage(page);
  await expect(page.getByTestId("import-project-" + alpha).getByRole("checkbox")).not.toBeChecked();
  await expect(page.getByTestId("import-project-" + beta).getByRole("checkbox")).toBeChecked();
  await page.getByTestId("import-start").click();
  await expect(page.getByTestId("import-page")).toHaveCount(0);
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
    await expect(page.getByTestId("welcome-layer")).toBeVisible();
    const covered = await page.evaluate(() => [[100, 100], [600, 400], [100, 780]].every(([x, y]) =>
      !!document.elementFromPoint(x, y)?.closest('[data-testid="welcome-layer"]')));
    expect(covered).toBe(true);
  } finally {
    release.resolve();
  }
  await expect(page.getByTestId("welcome-skip")).toBeVisible();
});

test("on a phone the first selection is in view above the import action", async ({ page }) => {
  await history(page);
  await page.setViewportSize({ width: 360, height: 480 });
  await page.goto("/");
  await page.getByTestId("open-drawer").click();
  await openImportPage(page);
  const first = page.getByTestId("import-project-" + alpha);
  const action = page.getByTestId("import-start");
  await expect(action).toContainText("Import 2");
  await expect(first.getByRole("checkbox")).toBeInViewport({ ratio: 1 });
  await expect(page.getByTestId("import-all")).toBeInViewport({ ratio: 1 });
  await expect(action).toBeInViewport({ ratio: 1 });
  const selection = await first.boundingBox();
  const button = await action.boundingBox();
  expect(selection!.y + selection!.height).toBeLessThan(button!.y);
  await first.getByText("alpha", { exact: true }).click();
  await expect(first.getByRole("checkbox")).not.toBeChecked();
  await expect(action).toContainText("Import 1");
});

test("a project added from another window leaves the recommendations but can still be picked explicitly", async ({ page }) => {
  const fixture = await history(page);
  await page.goto("/");
  await openImportPage(page);
  const row = page.getByTestId("import-project-" + alpha);
  const action = page.getByTestId("import-start");
  await expect(action).toContainText("Import 2");
  fixture.announce(alpha);
  await expect(action).toContainText("Import 1");
  await expect(row).toContainText("Already added");
  await expect(row.getByRole("checkbox")).not.toBeChecked();
  await row.getByRole("checkbox").click();
  await expect(action).toContainText("Import 2");
  await page.getByTestId("import-rescan").click();
  await expect(row.getByRole("checkbox")).toBeChecked();
  await page.getByTestId("import-project-" + beta).getByRole("checkbox").click();
  await action.click();
  await expect(page.getByTestId("import-page")).toHaveCount(0);
  expect(fixture.created).toEqual([]);
  expect(fixture.imported).toEqual([alpha]);
});

test("editing one choice does not turn other recommendations into explicit choices", async ({ page }) => {
  const fixture = await history(page);
  await page.goto("/");
  await openImportPage(page);
  const first = page.getByTestId("import-project-" + alpha);
  const second = page.getByTestId("import-project-" + beta);
  await expect(first.getByRole("checkbox")).toBeChecked();
  await second.getByRole("checkbox").click();
  await expect(second.getByRole("checkbox")).not.toBeChecked();
  fixture.announce(alpha);
  await expect(first).toContainText("Already added");
  await expect(first.getByRole("checkbox")).not.toBeChecked();
  await page.getByTestId("import-start").click();
  await expect(page.getByTestId("import-page")).toHaveCount(0);
  expect(fixture.imported).toEqual([]);
});

for (const arrives of [true, false]) {
  test("a delayed project event " + (arrives ? "opens the imported project" : "cannot hold the import page open forever"), async ({ page }) => {
    if (!arrives) await page.clock.install();
    const fixture = await history(page);
    fixture.deferred.add(alpha);
    await page.goto("/");
    await openImportPage(page);
    await page.getByTestId("import-project-" + beta).getByRole("checkbox").click();
    const action = page.getByTestId("import-start");
    await expect(action).toContainText("Import 1");
    await action.click();
    await expect(action).toContainText("Opening workspace");
    await expect(action).toBeDisabled();
    if (arrives) fixture.announce(alpha);
    else await page.clock.fastForward(10_001);
    await expect(page.getByTestId("import-page")).toHaveCount(0);
    if (arrives) await expect(page.getByTestId("new-project-menu")).toContainText("alpha");
    else await expect(page.getByTestId("settings-page-projects")).toBeVisible();
    expect(fixture.created).toEqual([alpha]);
    expect(fixture.imported).toEqual([alpha]);
  });
}
