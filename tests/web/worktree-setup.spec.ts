import { expect, test, type Page } from "@playwright/test";
import { activeThread } from "./checkout";
import { call } from "./daemon";
import { chooseScenario } from "./scenarios";

type Watched = Window & { places: string[]; frames: number };

const stages = '[data-testid="new-launch-stage"], [data-testid="worktree-setup-stage"]';

function gate() {
  let open = () => {};
  const opened = new Promise<void>((resolve) => { open = resolve; });
  return { open, opened };
}

async function holdSetup(page: Page) {
  const launch = gate();
  const history = gate();
  const turn = gate();
  const delivered = gate();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    let launching: string | undefined;
    let opening: string | undefined;
    let events = Promise.resolve();
    route.onMessage((data) => {
      const { id, op } = JSON.parse(String(data));
      if (op === "thread.launch") launching = id;
      if (op === "thread.subscribe" && launching) opening ??= id;
      server.send(data);
    });
    server.onMessage((data) => {
      const { id, stream } = JSON.parse(String(data));
      if (stream && launching) {
        const created = String(data).includes('"worktree_setup":"fetching_base"');
        events = events.then(() => (created ? launch : turn).opened).then(() => route.send(data));
      } else if (id && id === launching) void launch.opened.then(() => route.send(data));
      else if (id && id === opening) void history.opened.then(() => route.send(data)).then(delivered.open);
      else route.send(data);
    });
  });
  return { launch, history, turn, delivered };
}

async function launchWorktree(page: Page, text: string) {
  await page.goto("/");
  await page.getByTestId("nav-new").click();
  await chooseScenario(page, "attach");
  await page.getByTestId("new-worktree-toggle").click();
  await expect(page.getByTestId("new-worktree-toggle")).toHaveAttribute("aria-pressed", "true");
  await page.getByTestId("new-input").locator("textarea").fill(text);
  await page.evaluate((selector) => {
    const watched = window as unknown as Watched;
    watched.places = [];
    watched.frames = 0;
    const look = () => {
      watched.frames++;
      for (const node of document.querySelectorAll(selector)) {
        const { left, top, right, height } = node.getBoundingClientRect();
        const place = JSON.stringify({ text: node.textContent, left, top, right });
        if (height > 0 && watched.places.at(-1) !== place) watched.places.push(place);
      }
      requestAnimationFrame(look);
    };
    look();
  }, stages);
  await page.getByTestId("new-send").click();
}

const frames = (page: Page) => page.evaluate(() => (window as unknown as Watched).frames);

async function finish(page: Page, baseURL: string) {
  await expect(page.getByTestId("worktree-setup")).toHaveCount(0);
  await expect(page.getByTestId("conversation")).toContainText("No attachments or file mentions.");
  const { threadId } = await activeThread(page, baseURL);
  expect((await call(baseURL, "thread.delete", { thread_id: threadId })).ok).toBe(true);
}

test("the worktree line stays in one place from launch until the first turn", async ({ page, baseURL }) => {
  const { launch, history, turn, delivered } = await holdSetup(page);
  await launchWorktree(page, "Start in a checkout of its own");
  await expect(page.getByTestId("new-launch-stage")).toBeVisible();
  launch.open();
  await expect(page.getByTestId("worktree-setup-stage")).toBeVisible();
  history.open();
  await delivered.opened;
  const seen = await frames(page);
  await expect.poll(() => frames(page)).toBeGreaterThan(seen + 5);
  turn.open();
  await finish(page, baseURL!);
  await expect.poll(() => page.evaluate(() => (window as unknown as Watched).places)).toHaveLength(1);
});

test("a worktree stage names itself only when it takes long", async ({ page, baseURL }) => {
  const { launch, history, turn } = await holdSetup(page);
  launch.open();
  history.open();
  await launchWorktree(page, "Wait for a slow remote");
  const stage = page.getByTestId("worktree-setup-stage");
  await expect(stage).toHaveText("Creating worktree…");
  await expect(stage).toHaveText("Fetching base branch…");
  turn.open();
  await finish(page, baseURL!);
});
