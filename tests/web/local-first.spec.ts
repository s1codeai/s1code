import { expect, type Page } from "@playwright/test";
import { activeThread, openSeededThread, seededThread } from "./checkout";
import { call, startPeer } from "./daemon";
import { holdRequests, savedInBrowser } from "./held";
import { newChatOn, openMachines } from "./pairing";
import { createProject, removeProjects } from "./projects";
import { deleteThread, markDone, scenarioTest as test, startScenario } from "./scenarios";

const id = (page: Page, key: string) => page.getByTestId(key);
const rowOf = (page: Page, title: string) => id(page, "sidebar").getByRole("button", { name: title, exact: true });

async function openSettings(page: Page, section: string) {
  await id(page, "nav-settings").click();
  await id(page, `settings-nav-${section}`).click();
}

test("stopping shows before the daemon answers and a refusal brings the run back", async ({ page, startChat }) => {
  const daemon = await holdRequests(page);
  await startChat("steer", "Stop at once");
  const chat = id(page, "conversation");
  const stop = id(page, "stop");
  await expect(chat).toContainText("Send a follow-up prompt");
  daemon.hold("turn.cancel");
  await stop.click();
  const refused = await daemon.next("turn.cancel");
  await expect(stop).toBeHidden();
  await expect(chat).toContainText("Stopped");
  refused.refuse("internal");
  await expect(stop).toBeVisible();
  await expect(chat).not.toContainText("Stopped");
  await stop.click();
  (await daemon.next("turn.cancel")).accept();
  await expect(stop).toBeHidden();
  await expect(chat).toContainText("Stopped");
});

test("settings change at once, keep every press and return with the reason when refused", async ({ page }) => {
  const daemon = await holdRequests(page);
  await page.goto("/");
  await openSettings(page, "git");
  const credits = id(page, "setting-remove-agent-credits");
  const templates = id(page, "setting-follow-pr-templates");
  await expect(credits).toBeVisible();
  const [first, second] = [await credits.isChecked(), await templates.isChecked()];
  daemon.hold("settings.update");
  await credits.click();
  await templates.click();
  await expect(credits).toBeChecked({ checked: !first });
  await expect(templates).toBeChecked({ checked: !second });
  (await daemon.next("settings.update")).accept();
  (await daemon.next("settings.update")).refuse("internal");
  await expect(templates).toBeChecked({ checked: second });
  await expect(credits).toBeChecked({ checked: !first });
  await expect(id(page, "setting-follow-pr-templates-failed")).toBeVisible();
  await expect(id(page, "setting-remove-agent-credits-failed")).toHaveCount(0);
  daemon.release("settings.update");
  await credits.click();
  await expect(credits).toBeChecked({ checked: first });
});

test("a queued message moves at once and stays in the queue when refused", async ({ page, startChat }) => {
  const daemon = await holdRequests(page);
  await startChat("steer", "Queue at once");
  const chat = id(page, "conversation");
  await expect(chat).toContainText("Send a follow-up prompt");
  await page.locator("textarea").fill("Then this");
  await id(page, "send").click();
  const queue = id(page, "queued-message").filter({ visible: true });
  await expect(queue).toHaveCount(1);
  daemon.hold("message.queue.update");
  const steer = async () => {
    await queue.hover();
    await id(page, "queue-send").click();
  };
  await steer();
  const refused = await daemon.next("message.queue.update");
  await expect(queue).toHaveCount(0);
  refused.refuse("internal");
  await expect(queue).toHaveCount(1);
  await steer();
  (await daemon.next("message.queue.update")).accept();
  await expect(chat).toContainText("Following the updated request: Then this");
  await expect(queue).toHaveCount(0);
  daemon.release("message.queue.update");
  await id(page, "stop").click();
  await expect(id(page, "stop")).toBeHidden();
});

test("undoing done returns a pinned chat to its own place before the daemon answers", async ({ page, startChat }) => {
  const daemon = await holdRequests(page);
  for (const title of ["Pinned first", "Pinned second"]) {
    await startChat("attach", title);
    await expect(id(page, "conversation")).toContainText("No attachments or file mentions.");
    await expect(id(page, "stop")).toHaveCount(0);
    await rowOf(page, title).click({ button: "right" });
    await id(page, "thread-menu-pin").click();
  }
  const place = async (title: string) => (await rowOf(page, title).boundingBox())?.y ?? 0;
  const newestFirst = async () => await place("Pinned second") < await place("Pinned first");
  await expect.poll(newestFirst).toBe(true);
  await markDone(page, "Pinned first");
  daemon.hold("thread.update");
  await page.getByRole("status", { name: "Pinned first" }).getByTestId("notice-action").click();
  const back = await daemon.next("thread.update");
  await expect(rowOf(page, "Pinned first")).toBeVisible();
  await expect.poll(newestFirst).toBe(true);
  await back.accept();
  daemon.release("thread.update");
  await page.reload();
  await expect(rowOf(page, "Pinned first")).toBeVisible();
  await expect.poll(newestFirst).toBe(true);
});

test("a chat read for the first time shows its outline until the daemon answers", async ({ page }) => {
  const daemon = await holdRequests(page);
  await page.goto("/");
  daemon.hold("thread.subscribe");
  await rowOf(page, seededThread).click();
  const read = await daemon.next("thread.subscribe");
  await expect(id(page, "thread-title")).toHaveAccessibleName(seededThread);
  const outline = id(page, "thread-loading");
  await expect(outline).toBeVisible();
  const reserved = (await outline.boundingBox())!;
  read.accept();
  const answer = id(page, "conversation").getByTestId(/^answer-itm/).filter({ visible: true }).first();
  await expect(answer).toBeVisible();
  await expect(outline).toHaveCount(0);
  const { x, width } = (await answer.boundingBox())!;
  expect([Math.round(x), Math.round(width)]).toEqual([Math.round(reserved.x), Math.round(reserved.width)]);
});

test("the first read of the files shows their shape and never says there are none", async ({ page }) => {
  const daemon = await holdRequests(page);
  await openSeededThread(page);
  daemon.hold("workspace.entries");
  await page.keyboard.press("ControlOrMeta+Shift+F");
  const files = id(page, "files-panel");
  const read = await daemon.next("workspace.entries");
  await expect(files.getByTestId("files-loading")).toBeVisible();
  read.accept();
  daemon.release("workspace.entries");
  await expect(files.getByTestId(/^file-(tree|dir)-/).first()).toBeVisible();
  await expect(files.getByTestId("files-loading")).toHaveCount(0);
  await expect(files.getByTestId("files-empty")).toHaveCount(0);
});

test("a new name for this machine shows at once and a refusal brings back what was typed", async ({ page }) => {
  const daemon = await holdRequests(page);
  await page.goto("/");
  await openMachines(page);
  const machine = id(page, "env-map-details");
  const input = id(page, "env-rename-input").locator("input");
  daemon.hold("settings.update");
  await id(page, "env-remote-menu-local").click();
  await id(page, "env-remote-rename-local").click();
  await input.fill("Quick notebook");
  await id(page, "env-rename-save").click();
  await expect(id(page, "env-rename-dialog")).toHaveCount(0);
  await expect(machine).toContainText("Quick notebook");
  (await daemon.next("settings.update")).refuse("internal");
  await expect(input).toHaveValue("Quick notebook");
  await expect(machine).not.toContainText("Quick notebook");
  await id(page, "dialog-close").click();
});

test("a link taken back waits for its own answer, and one refused after its dialog closed says why", async ({ page }) => {
  const daemon = await holdRequests(page);
  const row = await openSeededThread(page);
  await row.click({ button: "right" });
  await id(page, "thread-menu-linked").click();
  await id(page, "linked-add-pr").click();
  const linked = id(page, "thread-pr-row");
  const add = async (number: number) => {
    await id(page, "thread-pr-url").locator("input").fill(`https://github.com/s1-test/demo/pull/${number}`);
    await id(page, "thread-pr-link").click();
    return daemon.next("thread.pull_request.link");
  };
  daemon.hold("thread.pull_request.link", "thread.pull_request.unlink");
  const checked = await add(77);
  await expect(linked).toHaveCount(1);
  await id(page, "thread-pr-unlink").click();
  await expect(linked).toHaveCount(0);
  expect(daemon.asked("thread.pull_request.unlink")).toBe(0);
  checked.answer({});
  await (await daemon.next("thread.pull_request.unlink")).accept();
  await expect(linked).toHaveCount(0);

  const refused = await add(78);
  await id(page, "dialog-close").click();
  await expect(id(page, "thread-pr-dialog")).toHaveCount(0);
  refused.refuse("invalid_params");
  await expect(id(page, "notice").filter({ hasText: "Enter a valid GitHub pull request URL." })).toBeVisible();
});

test("instructions that were refused stay as typed and leave again from the field", async ({ page, baseURL }) => {
  const daemon = await holdRequests(page);
  try {
    await createProject(page, baseURL!, "Refused");
    await id(page, "workstream-pill").click({ button: "right" });
    await id(page, "workstream-menu-settings").click();
    await id(page, "project-settings-brief").click();
    const brief = id(page, "project-brief").locator("textarea");
    const text = "Keep every change small.";
    daemon.hold("workstream.brief.write");
    await brief.fill(text);
    await brief.blur();
    (await daemon.next("workstream.brief.write")).refuse("internal");
    await expect(brief).toHaveAccessibleDescription(/\S/);
    await expect(brief).toHaveValue(text);
    await brief.focus();
    await brief.blur();
    const again = await daemon.next("workstream.brief.write");
    expect(JSON.stringify(again.params)).toContain(text);
    await again.accept();
    await expect(brief).toHaveAccessibleDescription("");
    await expect(brief).toHaveValue(text);
  } finally {
    await removeProjects(baseURL!);
  }
});

test("a chat read before opens from the browser while its machine is away and leaves with the machine", async ({ page }) => {
  const peer = await startPeer();
  let running = true;
  try {
    await newChatOn(page, peer, "markdown");
    const title = "Kept for a silent machine";
    await id(page, "new-input").locator("textarea").fill(title);
    await id(page, "new-send").click();
    const chat = id(page, "conversation");
    await expect(chat.getByTestId("copy-answer").filter({ visible: true })).toBeVisible();
    await expect.poll(() => savedInBrowser(page, title)).toBe(true);
    await expect.poll(() => savedInBrowser(page, title, "lists"), { timeout: 20000 }).toBe(true);
    await peer.stop();
    running = false;
    await page.reload();
    await rowOf(page, title).click();
    await expect(chat.getByTestId(/^bubble-text-/)).toHaveText(title);
    await expect(chat.getByTestId("copy-answer").filter({ visible: true })).toBeVisible();
    await openMachines(page);
    await page.getByTestId(/^env-map-node-[0-9a-f]{8}-/).click();
    await page.getByTestId(/^env-remote-menu-(?!local$)/).click();
    await page.getByTestId(/^env-remote-forget-/).click();
    await id(page, "confirm-accept").click();
    await expect.poll(() => savedInBrowser(page, title)).toBe(false);
    await expect.poll(() => savedInBrowser(page, title, "lists")).toBe(false);
  } finally {
    if (running) await peer.stop();
  }
});

test("a chat opens from the browser before its machine answers", async ({ page }) => {
  const daemon = await holdRequests(page);
  const title = "Read before the answer";
  await startScenario(page, "markdown", title);
  const chat = id(page, "conversation");
  await expect(chat.getByTestId("copy-answer").filter({ visible: true })).toBeVisible();
  await rowOf(page, seededThread).click();
  await expect(id(page, "thread-title")).toHaveAccessibleName(seededThread);
  await expect.poll(() => savedInBrowser(page, title)).toBe(true);
  daemon.hold("thread.subscribe");
  await page.reload();
  await rowOf(page, title).click();
  await expect(chat.getByTestId(/^bubble-text-/)).toHaveText(title);
  await expect(chat.getByTestId("copy-answer").filter({ visible: true })).toBeVisible();
  daemon.release("thread.subscribe");
  await deleteThread(page, title);
  await expect.poll(() => savedInBrowser(page, title)).toBe(false);
});

test("the copy of a chat deleted while this browser was away goes with the next list", async ({ page, baseURL }) => {
  const [gone, kept] = ["Deleted elsewhere", "Still on the list"];
  const started: string[] = [];
  for (const title of [gone, kept]) {
    await startScenario(page, "markdown", title);
    await expect(id(page, "copy-answer").filter({ visible: true })).toBeVisible();
    started.push((await activeThread(page, baseURL!)).threadId);
    await expect.poll(() => savedInBrowser(page, title)).toBe(true);
  }
  await rowOf(page, seededThread).click();
  for (const title of [gone, kept]) await expect.poll(() => savedInBrowser(page, title)).toBe(true);
  await page.goto("about:blank");
  expect((await call(baseURL!, "thread.delete", { thread_id: started[0] })).ok).toBe(true);
  await page.goto("/");
  await expect.poll(() => Promise.all([gone, kept].map((title) => savedInBrowser(page, title)))).toEqual([false, true]);
  await deleteThread(page, kept);
});

test("the agent catalog is read once and searched without the daemon", async ({ page }) => {
  const daemon = await holdRequests(page);
  await page.goto("/");
  await openSettings(page, "agents");
  daemon.hold("acpRegistry.list");
  await id(page, "provider-add").click();
  const read = await daemon.next("acpRegistry.list");
  await expect(id(page, "provider-registry-loading")).toBeVisible();
  read.accept();
  await expect(id(page, "provider-registry-loading")).toHaveCount(0);
  const search = id(page, "provider-registry-search").locator("input");
  const agent = id(page, "provider-registry-agent-cline");
  for (const typed of ["c", "cl", "cline"]) await search.fill(typed);
  await expect(agent).toBeVisible();
  await search.fill("no such agent");
  await expect(agent).toHaveCount(0);
  await search.fill("cline");
  await expect(agent).toBeVisible();
  expect(daemon.asked("acpRegistry.list")).toBe(1);
});

test("removing worktrees closes the question at once and works through them in turn", async ({ page }) => {
  const left = new Set(["/worktrees/1", "/worktrees/2"]);
  const removals: { path: string; settle: (ok: boolean) => void }[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { op, id, params } = JSON.parse(String(data));
      const reply = (frame: object) => route.send(JSON.stringify({ id, ...frame }));
      if (op === "worktree.list") {
        const worktrees = [...left].map((path) => ({ path, branch: path.slice(1), project_id: "prj_two", project_name: "Two", threads: [], orphan: true }));
        return reply({ ok: true, result: { worktrees } });
      }
      if (op !== "worktree.remove") return server.send(data);
      removals.push({
        path: params.path,
        settle: (ok) => {
          if (ok) left.delete(params.path);
          reply(ok ? { ok, result: {} } : { ok, error: { code: "internal", params: {} } });
        },
      });
    });
  });
  await openSeededThread(page);
  await openSettings(page, "worktrees");
  await id(page, "worktree-list-open").click();
  const shown = (key: string) => id(page, key).filter({ visible: true });
  const row = (path: string) => shown(`managed-worktree-${path}`);
  const remove = async (path: string) => {
    await shown(`remove-worktree-${path}`).click();
    await id(page, "confirm-accept").click();
    await expect(id(page, "confirm-dialog")).toHaveCount(0);
  };
  await remove("/worktrees/1");
  await remove("/worktrees/2");
  await expect.poll(() => removals.map(({ path }) => path)).toEqual(["/worktrees/1"]);
  await expect(row("/worktrees/1")).toBeVisible();
  removals[0]!.settle(true);
  await expect(row("/worktrees/1")).toHaveCount(0);
  await expect.poll(() => removals.map(({ path }) => path)).toEqual(["/worktrees/1", "/worktrees/2"]);
  removals[1]!.settle(false);
  await expect(shown("remove-worktree-/worktrees/2")).toHaveAccessibleDescription(/\S/);
  await expect(row("/worktrees/2")).toBeVisible();
});
