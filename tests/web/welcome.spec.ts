import { expect, test, type Page } from "@playwright/test";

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
  expect(fixture.scans()).toBe(0);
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
