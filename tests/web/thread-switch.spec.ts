import { expect, test, type Locator, type Page } from "@playwright/test";
import { afterFirstRun, openSeededThread } from "./checkout";
import { pickScenario } from "./scenarios";

const worked = (page: Page) => page.getByTestId("conversation").getByTestId("worked").filter({ visible: true });

async function start(page: Page, prompt: string) {
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("new-agent-fake").click();
  await pickScenario(page, "tools");
  await page.locator("textarea").fill(prompt);
  await page.getByTestId("new-send").click();
  await expect(page.getByTestId("conversation")).toContainText(prompt);
  await expect(worked(page).last()).toBeVisible({ timeout: 20000 });
}

test("the sidebar opens when the first conversation arrives during a press", async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 820 });
  await afterFirstRun(page);
  const pressed = Promise.withResolvers<void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage(async (data) => {
      if (JSON.parse(String(data)).result?.env_seq != null) await pressed.promise;
      route.send(data);
    });
  });
  await page.goto("/");
  await expect(page.getByTestId("new-thread")).toBeVisible();
  await page.getByTestId("open-drawer").hover();
  await page.mouse.down();
  pressed.resolve();
  await expect(page.getByTestId("thread-title")).toBeVisible();
  await page.mouse.up();
  const drawer = page.getByTestId("drawer");
  await expect(drawer).toBeVisible();
  await drawer.getByTestId("nav-settings").click();
  await expect(page.getByTestId("settings-search")).toBeVisible();
});

test("sidebar counts slide and fade as a unit without moving the label", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await openSeededThread(page);
  const sidebar = page.getByTestId("sidebar");
  const workspace = sidebar.getByRole("button", { name: "repo", exact: true });
  const section = sidebar.getByTestId("workspaces-toggle");
  const toggle = async (button: Locator, label: string, count: string) => {
    const name = button.getByText(label, { exact: true });
    const note = button.getByTestId(count);
    await button.hover();
    const before = await name.boundingBox();
    await button.evaluate((node, id) => {
      node.addEventListener("transitionrun", (event) => {
        if (!(event instanceof TransitionEvent) || !(event.target instanceof Element)) return;
        if (!event.target.querySelector(`[data-testid="${id}"]`)) return;
        node.setAttribute(`data-animated-${event.propertyName}`, "true");
      });
    }, count);
    await button.click();
    await expect(button).toHaveAttribute("data-animated-transform", "true");
    await expect(button).toHaveAttribute("data-animated-opacity", "true");
    await expect(note).toBeVisible();
    await expect.poll(() => name.boundingBox()).toEqual(before);
    await button.evaluate((node) => {
      node.removeAttribute("data-animated-transform");
      node.removeAttribute("data-animated-opacity");
    });
    await button.click();
    await expect(button).toHaveAttribute("data-animated-transform", "true");
    await expect(button).toHaveAttribute("data-animated-opacity", "true");
    await expect(note).toHaveCount(0);
    await expect.poll(() => name.boundingBox()).toEqual(before);
  };
  await toggle(workspace, "repo", "row-note");
  await toggle(section, "Workspaces", "workspaces-toggle-count");
});

test("a section chevron fades in on hover and travels with the count both ways", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await openSeededThread(page);
  const section = page.getByTestId("sidebar").getByTestId("workspaces-toggle");
  const chevron = section.getByTestId("workspaces-toggle-chevron");
  const count = section.getByTestId("workspaces-toggle-count");
  await page.getByTestId("conversation").hover();
  await expect(chevron).toHaveCSS("opacity", "0");
  await section.hover();
  await expect(chevron).toHaveCSS("opacity", "1");
  const open = (await chevron.boundingBox())!;
  await section.evaluate((node) => {
    node.addEventListener("transitionrun", (event) => {
      if (!(event instanceof TransitionEvent) || event.propertyName !== "opacity") return;
      if (!(event.target instanceof Element) || !event.target.querySelector('[data-testid="workspaces-toggle-count"]')) return;
      const moves = node.querySelector('[data-testid="workspaces-toggle-chevron"]')!.getAnimations()
        .flatMap(({ effect }) => effect instanceof KeyframeEffect ? [effect.getKeyframes().map(({ left }) => parseFloat(String(left)))] : [])
        .filter(([from, to]) => from !== to);
      node.setAttribute("data-slide", moves.map(([from, to]) => String(Math.round(to! - from!))).join());
    });
  });
  await section.click();
  await expect(section).toHaveAttribute("data-slide", /^\d+$/);
  const slide = Number(await section.getAttribute("data-slide"));
  await expect.poll(async () => Math.round((await chevron.boundingBox())!.x - open.x)).toBe(slide);
  await expect(count).toBeVisible();
  await section.click();
  await expect(section).toHaveAttribute("data-slide", String(-slide));
  await expect(count).toHaveCount(0);
  await expect.poll(() => chevron.boundingBox()).toEqual(open);
});

test("sidebar rows in chats and settings keep their color until the selection changes", async ({ page }) => {
  const chat = await openSeededThread(page);
  const workspace = page.getByTestId("sidebar").getByRole("button", { name: "repo", exact: true });
  const background = (row: Locator) => row.evaluate((node) => getComputedStyle(node).backgroundColor);
  const press = async (row: Locator, color: string) => {
    await row.hover();
    await expect(row).toHaveCSS("background-color", color);
    await page.mouse.down();
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
    await expect.poll(() => background(row)).toBe(color);
    await page.mouse.up();
  };
  await workspace.hover();
  await expect(workspace.getByTestId(/^workspace-new-/)).toBeVisible();
  const hover = await background(workspace);
  const selected = await background(chat);
  expect(hover).not.toBe(selected);
  await press(workspace, hover);
  await expect(chat).toBeHidden();
  await expect(workspace).toHaveCSS("background-color", hover);
  await workspace.click();
  await expect(chat).toBeVisible();
  await press(chat, selected);
  await expect(chat).toHaveCSS("background-color", selected);
  await page.getByTestId("nav-new").click();
  await expect(chat).not.toHaveAttribute("aria-selected", "true");
  await press(chat, hover);
  await expect(chat).toHaveAttribute("aria-selected", "true");
  await expect(chat).toHaveCSS("background-color", selected);

  await page.getByTestId("nav-settings").click();
  const general = page.getByTestId("settings-nav-general");
  const shortcuts = page.getByTestId("settings-nav-shortcuts");
  await general.click();
  await expect(general).toHaveAttribute("aria-selected", "true");
  await press(general, selected);
  await expect(general).toHaveCSS("background-color", selected);
  await press(shortcuts, hover);
  await expect(shortcuts).toHaveAttribute("aria-selected", "true");
  await expect(shortcuts).toHaveCSS("background-color", selected);
});

test("sidebar rows keep the arrow, ignore a press dragged away and keep nested actions available", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  const parent = await openSeededThread(page);
  await expect(parent).not.toHaveCSS("cursor", "pointer");
  const fold = parent.getByTestId(/^thread-fold-/);
  await expect(fold).not.toHaveCSS("cursor", "pointer");
  await fold.click();
  const child = page.getByTestId("sidebar").getByRole("button", { name: "Verify sidebar interactions", exact: true });
  await child.hover();
  await expect(child).not.toHaveCSS("cursor", "pointer");
  const bounds = await child.boundingBox();
  if (!bounds) throw new Error("Expected a visible child thread");
  const x = bounds.x + bounds.width / 2;
  const y = bounds.y + bounds.height / 2;
  await page.mouse.down();
  await page.mouse.move(x, y + bounds.height * 2);
  await page.mouse.up();
  await expect(page.getByTestId("side-chat")).toHaveCount(0);
  await page.mouse.click(x, y);
  await expect(page.getByTestId("side-chat-title")).toContainText("Verify sidebar interactions");
  await expect(child).not.toHaveCSS("cursor", "pointer");
  const archive = child.getByTestId(/^thread-archive-/);
  await expect(archive).not.toHaveCSS("cursor", "pointer");
  await page.getByTestId("close-workbench").click();
  await expect(page.getByTestId("side-chat")).toHaveCount(0);
  await child.focus();
  await expect(archive).toBeVisible();
  await page.keyboard.press("Tab");
  await expect(archive).toBeFocused();
  await child.press("Enter");
  await expect(page.getByTestId("side-chat")).toBeVisible();
  await page.getByTestId("close-workbench").click();
  await expect(page.getByTestId("side-chat")).toHaveCount(0);
});

test("search opens a thread that has not been loaded since the reload, and keeps it live", async ({ page }) => {
  await page.goto("/");
  const prompt = "Check why a short conversation opens with a blank transcript after reloading";
  await start(page, prompt);
  await expect(page.getByTestId("thread-title")).toHaveText("Generated Title");
  await start(page, "Blank probe long");
  for (let turn = 2; turn <= 8; turn += 1) {
    await page.locator("textarea").fill(`Long turn ${turn}`);
    await page.keyboard.press("Enter");
    await expect(worked(page)).toHaveCount(turn, { timeout: 20000 });
  }
  await page.reload();
  await expect(page.getByTestId("thread-title")).toContainText("Blank probe long");
  await expect(page.getByTestId("conversation")).toContainText("Long turn 8");
  await page.keyboard.press("ControlOrMeta+k");
  await page.getByTestId("search-command").locator("input").fill("Generated Title");
  await page.getByTestId("search-dialog").getByText("Generated Title").first().click();
  await expect(page.getByTestId("thread-title")).toContainText("Generated Title");
  await expect(page.getByTestId("conversation")).toContainText(prompt, { timeout: 5000 });
  await page.locator("textarea").fill("Short follow up");
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("conversation")).toContainText("Short follow up");
  await expect(worked(page)).toHaveCount(2, { timeout: 20000 });
});

test("a sidebar preview fits the title and metadata in two lines and yields to row actions", async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 760, height: 560 });
  await page.goto("/");
  await start(page, "Preview the parser output");
  await page.getByTestId("thread-title").click({ button: "right" });
  await page.getByTestId("thread-menu-rename").click();
  const title = `Review the parser output for ${"unbroken".repeat(12)} and check the final result`;
  const input = page.getByTestId("thread-title-input").locator("input");
  await input.fill(title);
  await input.press("Enter");
  const row = page.getByTestId("sidebar").getByRole("button", { name: title, exact: true });
  await row.hover();
  const preview = page.getByTestId("thread-hint-detail");
  await expect(preview).toBeVisible();
  await expect(page.getByTestId("thread-hint-status")).toBeVisible();
  await expect(row.getByTestId("scrolling-label")).toHaveCount(0);
  await expect(page.getByText(/final result$/).filter({ visible: true })).toHaveCount(0);
  const text = page.getByTestId("hint-text");
  await expect(text).toContainText("Review the parser output");
  await expect(text).toContainText("…");
  await expect.poll(async () => (await text.boundingBox())?.height).toBeLessThanOrEqual(38);
  await page.screenshot({ path: testInfo.outputPath("sidebar.png") });
  await row.getByTestId(/^thread-archive-/).hover();
  await expect(page.getByText("Mark as done", { exact: true })).toBeVisible();
  await expect(preview).toBeHidden();
  await page.screenshot({ path: testInfo.outputPath("archive.png") });
  await row.hover();
  await expect(preview).toBeVisible();
  await row.click({ button: "right" });
  await expect(page.getByTestId("thread-menu-rename")).toBeVisible();
  await expect(preview).toBeHidden();
});

type FixtureThread = {
  thread_id: string;
  title: string;
  archived?: boolean;
  parent_thread_id?: string;
  created_at: number;
  updated_at: number;
  latest_user_message_at?: number;
};

function includeHistoryChats(threads: FixtureThread[] | undefined, chats: { id: string; title: string }[]) {
  const seed = threads?.find((chat) => !chat.archived && !chat.parent_thread_id);
  if (!threads || !seed) return;
  const latest = threads.reduce((at, chat) => Math.max(at, chat.created_at, chat.updated_at, chat.latest_user_message_at ?? 0), 0);
  for (const [i, { id, title }] of chats.entries()) {
    const at = latest + i + 1;
    threads.push({ ...seed, thread_id: id, title, created_at: at, updated_at: at, latest_user_message_at: at });
  }
}

test("sidebar titles scroll only within the hovered row and reset on leave", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  const title = "Review the final parser changes";
  const short = "Short note";
  const branch = "feature/long-branch-name-for-the-sidebar/keep-this-tail";
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      const threads = frame.result?.threads;
      if (threads) {
        includeHistoryChats(threads, [{ id: "thr_preview_long", title }, { id: "thr_preview_short", title: short }]);
        for (const row of threads) {
          if (!row.thread_id.startsWith("thr_preview_")) continue;
          const dirty = row.title === title;
          row.branch = branch;
          row.git_status = { branch, dirty_files: dirty ? 2 : 0, working_tree: { insertions: dirty ? 284 : 0, deletions: dirty ? 37 : 0 } };
        }
      }
      route.send(JSON.stringify(frame));
    });
  });
  await page.goto("/");
  const sidebar = page.getByTestId("sidebar");
  const row = sidebar.getByRole("button", { name: title, exact: true });
  const compact = sidebar.getByRole("button", { name: short, exact: true });
  await row.hover();
  const archive = row.getByTestId(/^thread-archive-/);
  const before = await archive.boundingBox();
  const detail = page.getByTestId("thread-hint-detail");
  await expect(detail).toContainText(/feature.*….*tail/);
  await expect(detail).toContainText("+284");
  await expect(detail).toContainText("−37");
  const bar = detail.getByTestId("diff-bar");
  await expect(bar).toHaveCSS("width", "22px");
  const [age, status, changes, meter] = await Promise.all([
    row.getByTestId("row-label"), page.getByTestId("thread-hint-status"), detail, bar,
  ].map((locator) => locator.boundingBox()));
  expect(status!.y + status!.height / 2).toBe(age!.y + age!.height / 2);
  expect(status!.x + status!.width).toBe(meter!.x + meter!.width);
  expect(meter!.y + meter!.height / 2).toBe(changes!.y + changes!.height / 2);
  const label = row.getByTestId("scrolling-label");
  await expect(label).toHaveText(title);
  await page.waitForFunction((track) => {
    const box = track.getBoundingClientRect();
    const clip = track.parentElement!.getBoundingClientRect();
    return box.left < clip.left && Math.abs(box.right - clip.right) < 0.5;
  }, await label.elementHandle());
  await expect.poll(() => archive.boundingBox()).toEqual(before);
  await compact.hover();
  await expect(label).toHaveCount(0);
  await expect(detail).toContainText("Clean");
  await expect(detail.getByTestId("diff-bar")).toHaveCount(0);
  const still = compact.getByTestId("scrolling-label");
  await expect(still).toBeVisible();
  await expect.poll(() => still.evaluate((track) => track.getBoundingClientRect().left - track.parentElement!.getBoundingClientRect().left)).toBe(0);
  await expect(row).toContainText("Review the final");
});

test("reopening a thread lands at the latest reply when the previous reading anchor was removed", async ({ page }) => {
  const thread = "thr_replaced_snapshot";
  const title = "Conversation with a replaced snapshot";
  const refreshed = Promise.withResolvers<() => void>();
  let opened = 0;
  await page.routeWebSocket("**/s1-dev/socket?*", route => {
    const server = route.connectToServer();
    server.onMessage(data => {
      const frame = JSON.parse(String(data));
      includeHistoryChats(frame.result?.threads, [{ id: thread, title }]);
      route.send(JSON.stringify(frame));
    });
    route.onMessage(data => {
      const { id, op, params } = JSON.parse(String(data));
      if (op !== "thread.subscribe" || params.thread_id !== thread) return server.send(data);
      const generation = ++opened;
      const items = Array.from({ length: 40 }, (_, index) => ({
        item_id: `message_${generation}_${index}`, turn_id: `turn_${generation}_${index}`, status: "completed",
        kind: "user_msg", text: `Snapshot ${generation} message ${index}`, created_at: index, updated_at: index,
      }));
      const reply = () => route.send(JSON.stringify({ id, ok: true, result: {
        mode: "snapshot", snapshot_seq: generation, items, turns: [], has_more: false,
      } }));
      if (generation === 1) reply();
      else refreshed.resolve(reply);
    });
  });
  await page.goto("/");
  const row = page.getByTestId("sidebar").getByRole("button", { name: title, exact: true });
  const chat = page.getByTestId("conversation");
  const reply = (generation: number, index: number) => chat.getByTestId(`bubble-text-message_${generation}_${index}`).filter({visible:true});
  await row.click();
  await expect(reply(1, 39)).toBeInViewport();
  await chat.hover();
  await page.mouse.wheel(0, -100000);
  await expect(reply(1, 0)).toBeInViewport();
  await expect(page.getByTestId("scroll-bottom")).toBeVisible();
  await page.getByTestId("nav-new").click();
  await expect(page.getByTestId("new-thread")).toBeVisible();
  await row.click();
  const update = await refreshed.promise;
  update();
  await expect(reply(2, 39)).toBeInViewport();
  await expect(page.getByTestId("scroll-bottom")).toHaveCount(0);
});

test("a recycled conversation shows the new snapshot even when both chats use the same item ids", async ({ page }) => {
  const names = ["Long response list", "Short response list"];
  let generation = 0;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      includeHistoryChats(frame.result?.threads, names.map((title, i) => ({ id: `thr_recycled_${i}`, title })));
      route.send(JSON.stringify(frame));
    });
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op !== "thread.subscribe" || !params.thread_id.startsWith("thr_recycled_")) return server.send(data);
      const count = params.thread_id === "thr_recycled_0" ? 24 : 1;
      const turns = Array.from({ length: count }, (_, i) => ({
        turn_id: `turn_${i}`, trigger: "user", started_at: i * 2, ended_at: i * 2 + 1, stop_reason: "end_turn",
      }));
      const items = turns.flatMap(({ turn_id, started_at }, i) => ["user_msg", "agent_msg"].map((kind, j) => ({
        item_id: `${kind}_${i}`, turn_id, kind, status: "completed", created_at: started_at + j, updated_at: started_at + j,
        text: `Generation ${generation} ${kind} ${i}`,
      })));
      route.send(JSON.stringify({ id, ok: true, result: { mode: "snapshot", snapshot_seq: generation + 1, items, turns, has_more: false } }));
    });
  });
  await openSeededThread(page);
  const chat = page.getByTestId("conversation");
  for (const [i, selected] of [0, 1, 0].entries()) {
    generation = i + 1;
    await page.getByTestId(`thread-thr_recycled_${selected}`).click();
    const last = selected === 0 ? 23 : 0;
    for (const kind of ["agent_msg", "user_msg"]) {
      await expect(chat.getByText(`Generation ${i + 1} ${kind} ${last}`, { exact: true }).filter({ visible: true })).toBeInViewport();
    }
    for (let earlier = 1; earlier <= i; earlier++) {
      await expect(chat.getByText(new RegExp(`^Generation ${earlier} `)).filter({ visible: true })).toHaveCount(0);
    }
  }
});

test("an earlier chat waiting on its history never locks the next chat's history", async ({ page }) => {
  const history: string[] = [];
  const previous = Promise.withResolvers<void>();
  const other = "Next chat with older messages";
  const first = "First chat with older messages";
  const names = [first, other];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      includeHistoryChats(frame.result?.threads, names.map((title, index) => ({ id: `thr_history_${index}`, title })));
      route.send(JSON.stringify(frame));
    });
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      const thread = params?.thread_id;
      if (!thread?.startsWith("thr_history_")) return server.send(data);
      const send = (result: object) => route.send(JSON.stringify({ id, ok: true, result }));
      const item = (n: number) => ({
        item_id: `itm_${thread}_${n}`, turn_id: "trn_history", status: "completed", kind: "user_msg",
        text: `${thread} message ${n}`, created_at: n, updated_at: n,
      });
      if (op === "thread.subscribe") return send({
        mode: "snapshot", snapshot_seq: 1, items: Array.from({ length: 50 }, (_, i) => item(i + 1)), turns: [], has_more: true,
      });
      if (op === "thread.history") {
        history.push(thread);
        if (thread === "thr_history_0") return previous.resolve();
        return send({ items: [item(0)], turns: [], has_more: false });
      }
      server.send(data);
    });
  });
  await page.goto("/");
  const chat = page.getByTestId("conversation");
  for (const [index, name] of names.entries()) {
    await page.getByTestId("sidebar").getByRole("button", { name, exact: true }).click();
    const bubble = (n: number) => chat.getByTestId(`bubble-text-itm_thr_history_${index}_${n}`).filter({ visible: true });
    await expect(bubble(50)).toHaveText(`thr_history_${index} message 50`);
    await expect(bubble(50)).toBeInViewport();
    await chat.hover();
    await page.mouse.wheel(0, -15000);
    await expect(bubble(1)).toBeInViewport();
    if (!index) {
      await expect(page.getByTestId("thread-history-load")).toBeDisabled();
      await previous.promise;
    }
  }
  await expect(chat.getByText("thr_history_1 message 0", { exact: true })).toBeAttached();
  expect(history).toEqual(["thr_history_0", "thr_history_1"]);
});

test("scrolling back stops after four pages and a manual retry preserves the reading position", async ({ page }) => {
  const requests: number[] = [];
  const replies = Array.from({ length: 6 }, () => Promise.withResolvers<() => void>());
  const name = "Long segmented history";
  const thread = "thr_segmented";
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      includeHistoryChats(frame.result?.threads, [{ id: thread, title: name }]);
      route.send(JSON.stringify(frame));
    });
    const item = (n: number) => ({
      item_id: `itm_${n}`, turn_id: `trn_segmented_${n}`, status: "completed", kind: "user_msg",
      text: `Earlier message ${n}`, created_at: n, updated_at: n,
    });
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (params?.thread_id !== thread) return server.send(data);
      const send = (result: object) => route.send(JSON.stringify({ id, ok: true, result }));
      const pageOf = (start: number) => ({
        items: Array.from({ length: 30 }, (_, i) => item(start + i)), turns: [], has_more: start !== 0,
      });
      if (op === "thread.subscribe" && params.after_seq) return send({ mode: "catchup", from_seq: params.after_seq });
      if (op === "thread.subscribe") return send({ mode: "snapshot", snapshot_seq: 1, ...pageOf(150) });
      if (op === "thread.history") {
        const before = Number(params.before_item.slice(4));
        const index = requests.push(before) - 1;
        return replies[index]?.resolve(() => {
          if (index === 4) route.send(JSON.stringify({ id, ok: false, error: { code: "server_busy" } }));
          else send(pageOf(before - 30));
        });
      }
      server.send(data);
    });
  });
  await page.goto("/");
  await page.getByTestId("sidebar").getByRole("button", { name, exact: true }).click();
  const chat = page.getByTestId("conversation");
  const message = (n: number) => chat.getByTestId(`bubble-text-itm_${n}`).filter({ hasText: `Earlier message ${n}`, visible: true });
  const load = page.getByTestId("thread-history-load");
  const reachTop = async (n: number) => {
    await chat.hover();
    await page.mouse.wheel(0, -100000);
    await expect(message(n)).toBeInViewport();
  };
  await expect(message(179)).toBeInViewport();
  expect(requests).toEqual([]);
  for (let pageIndex = 0; pageIndex < 4; pageIndex++) {
    const index = 150 - 30 * pageIndex;
    await reachTop(index);
    await expect(load).toBeDisabled();
    const send = await replies[pageIndex]!.promise;
    const before = (await message(index).boundingBox())!.y;
    send();
    await expect(load).toBeEnabled();
    await expect(message(index)).toBeInViewport();
    await expect.poll(async () => Math.abs((await message(index).boundingBox())?.y - before)).toBeLessThan(4);
  }
  await reachTop(30);
  await expect(load).toBeInViewport();
  await expect(load).toHaveAccessibleName("Load earlier messages");
  expect(requests).toEqual([150, 120, 90, 60]);
  await load.click();
  await expect(load).toBeDisabled();
  const editor = page.getByTestId("composer-input");
  await editor.locator("textarea").fill("This is still editable");
  await expect(editor).toContainText("This is still editable");
  (await replies[4]!.promise)();
  await expect(load).toHaveAccessibleName("Retry loading earlier messages");
  await load.click();
  (await replies[5]!.promise)();
  await expect(load).toHaveCount(0);
  await expect(message(30)).toBeInViewport();
  await reachTop(0);
  expect(requests).toEqual([150, 120, 90, 60, 30, 30]);
  await page.getByTestId("scroll-bottom").click();
  await expect(message(179)).toBeInViewport();
  await expect(editor).toContainText("This is still editable");
  await page.getByTestId("nav-new").click();
  await expect(page.getByTestId("new-thread")).toBeVisible();
  await page.getByTestId("sidebar").getByRole("button", { name, exact: true }).click();
  await expect(message(179)).toBeInViewport();
  await expect(load).toHaveCount(1);
  await expect(page.getByTestId("nav-mark-itm_170")).toBeAttached();
  await expect(page.getByTestId("nav-mark-itm_169")).toHaveCount(0);
  await load.click();
  await reachTop(130);
  await expect(load).toBeEnabled();
  expect(requests).toEqual([150, 120, 90, 60, 30, 30]);
  await page.getByTestId("scroll-bottom").click();
  await expect(message(179)).toBeInViewport();
  await expect(editor).toContainText("This is still editable");
});

test("a prompt from an earlier page never pulls a reader to the end of an agent-only snapshot", async ({ page }) => {
  const history = Promise.withResolvers<() => void>();
  const name = "Long ongoing turn";
  const thread = "thr_long_turn";
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      includeHistoryChats(frame.result?.threads, [{ id: thread, title: name }]);
      route.send(JSON.stringify(frame));
    });
    const entry = (n: number) => ({
      item_id: `itm_progress_${n}`, turn_id: `trn_progress_${n}`, status: "completed",
      kind: n === 0 ? "user_msg" : "agent_msg", text: `Progress note ${n}`, created_at: n, updated_at: n,
    });
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (params?.thread_id !== thread) return server.send(data);
      const send = (result: object) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "thread.subscribe") return send({
        mode: "snapshot", snapshot_seq: 1, items: Array.from({ length: 32 }, (_, i) => entry(i + 1)), turns: [], has_more: true,
      });
      if (op === "thread.history") return history.resolve(() => send({ items: [entry(0)], turns: [], has_more: false }));
      server.send(data);
    });
  });
  await page.goto("/");
  await page.getByTestId("sidebar").getByRole("button", { name, exact: true }).click();
  const chat = page.getByTestId("conversation");
  const message = (n: number) => chat.getByText(`Progress note ${n}`, { exact: true }).filter({ visible: true });
  await expect(message(32)).toBeInViewport();
  await chat.hover();
  await page.mouse.wheel(0, -100000);
  await expect(message(1)).toBeInViewport();
  const before = (await message(1).boundingBox())!.y;
  (await history.promise)();
  await expect(page.getByTestId("thread-history-load")).toHaveCount(0);
  await expect(message(1)).toBeInViewport();
  await expect.poll(async () => Math.abs((await message(1).boundingBox())?.y - before)).toBeLessThan(4);
  await expect(page.getByTestId("scroll-bottom")).toBeVisible();
});

test("a late subscription failure and a small upward scroll do not disturb a newly opened chat", async ({ page }) => {
  const name = "Switch to this chat";
  const thread = "thr_switch_back";
  const pending = Promise.withResolvers<void>();
  const earlier = Promise.withResolvers<void>();
  const requests: string[] = [];
  await page.setViewportSize({ width: 1280, height: 810 });
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    let abandoned: string | null = null;
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      includeHistoryChats(frame.result?.threads, [{ id: thread, title: name }]);
      route.send(JSON.stringify(frame));
    });
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (params?.thread_id !== thread) return server.send(data);
      if (op === "thread.subscribe") {
        if (!abandoned) {
          abandoned = id;
          pending.resolve();
          return;
        }
        const items = Array.from({ length: 18 }, (_, i) => ({
          item_id: `msg_${i}`, turn_id: `turn_${i}`, status: "completed",
          kind: "user_msg", text: `Nearby message ${i}`, created_at: i, updated_at: i,
        }));
        route.send(JSON.stringify({ id, ok: true, result: { mode: "snapshot", snapshot_seq: 2, items, turns: [], has_more: true } }));
        return route.send(JSON.stringify({ id: abandoned, ok: false, error: { code: "not_found" } }));
      }
      if (op === "thread.history") {
        requests.push(params.before_item);
        return earlier.resolve();
      }
      server.send(data);
    });
  });
  await page.goto("/");
  const id = (key: string) => page.getByTestId(key);
  const row = id("sidebar").getByRole("button", { name, exact: true });
  await row.click();
  await pending.promise;
  await id("nav-new").click();
  await expect(id("new-thread")).toBeVisible();
  await row.click();
  const chat = id("conversation");
  await expect(chat.getByTestId("bubble-text-msg_17").filter({ visible: true })).toBeInViewport();
  await expect(id("thread-load-error")).toHaveCount(0);
  const room = await chat.evaluate((el) => el.scrollHeight - el.clientHeight);
  expect(room).toBeGreaterThan(120);
  await chat.hover();
  const start = await chat.evaluate((el) => el.scrollTop);
  await page.mouse.wheel(0, -Math.round(room * 0.2));
  await page.waitForFunction(([from, step]) => document.querySelector('[data-testid="conversation"]')!.scrollTop < from - step, [start, room * 0.1]);
  await id("composer-input").locator("textarea").fill("Review a recent response");
  await expect(id("composer-input")).toContainText("Review a recent response");
  expect(requests).toEqual([]);
  await chat.hover();
  await page.mouse.wheel(0, -room);
  await earlier.promise;
  expect(requests).toEqual(["msg_0"]);
  await expect(id("thread-history-load")).toBeDisabled();
});

test("a folded recent page fills the viewport without an initial scroll", async ({ page }) => {
  const name = "Short recent window";
  const thread = "thr_one_row";
  const requests: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      includeHistoryChats(frame.result?.threads, [{ id: thread, title: name }]);
      route.send(JSON.stringify(frame));
    });
    const item = (n: number) => ({
      item_id: "itm_" + n, turn_id: "trn_" + n, status: "completed", kind: "user_msg",
      text: "Short message " + n, created_at: n, updated_at: n,
    });
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (params?.thread_id !== thread) return server.send(data);
      const send = (result: object) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "thread.subscribe") return send({ mode: "snapshot", snapshot_seq: 1, items: [item(5)], turns: [], has_more: true });
      if (op === "thread.history") {
        requests.push(params.before_item);
        return send({ items: [item(5 - requests.length)], turns: [], has_more: true });
      }
      server.send(data);
    });
  });
  await page.goto("/");
  await page.getByTestId("sidebar").getByRole("button", { name, exact: true }).click();
  await expect(page.getByTestId("bubble-text-itm_1").filter({ visible: true })).toBeInViewport();
  await expect(page.getByTestId("thread-history-load")).toBeEnabled();
  expect(requests).toEqual(["itm_5", "itm_4", "itm_3", "itm_2"]);
});

test("the sidebar list fades only the edge with rows hidden past it", async ({ page }, testInfo) => {
  await openSeededThread(page);
  await page.setViewportSize({ width: 1200, height: 300 });
  const scroll = page.getByTestId("sidebar-scroll");
  const state = () => scroll.evaluate((node) => {
    const all = [node, ...node.querySelectorAll("*")];
    const box = all.find((entry) => entry.scrollHeight > entry.clientHeight + 1 && getComputedStyle(entry).overflowY !== "visible");
    const masked = all.find((entry) => getComputedStyle(entry).maskImage !== "none");
    const alphas = masked ? [...getComputedStyle(masked).maskImage.matchAll(/rgba?\(([^)]*)\)/g)].map(([, inner]) => Number(inner.split(",")[3] ?? 1)) : [];
    const strength = (alpha: number | undefined) => alpha === undefined ? 0 : Math.round((1 - alpha) * 100) / 100;
    return { hidden: box ? box.scrollHeight - box.clientHeight : 0, scrollMasked: getComputedStyle(node).maskImage !== "none", start: strength(alphas[0]), end: strength(alphas.at(-1)) };
  });
  await expect.poll(async () => (await state()).hidden).toBeGreaterThan(40);
  await expect.poll(state).toMatchObject({ scrollMasked: false, start: 0, end: 1 });
  await page.screenshot({ path: testInfo.outputPath("sidebar-fade-top.png") });
  await scroll.hover();
  await page.mouse.wheel(0, 2000);
  await expect.poll(state).toMatchObject({ scrollMasked: false, start: 1, end: 0 });
  await page.mouse.move(800, 150);
  await page.screenshot({ path: testInfo.outputPath("sidebar-fade-bottom.png") });
});

test("the pointer keeps the arrow between a workspace row and its chats", async ({ page }) => {
  await openSeededThread(page);
  const folder = page.locator('[data-testid^="workspace-"][role="button"]').first();
  const box = await folder.boundingBox();
  if (!box) throw new Error("Expected a visible workspace row");
  const x = box.x + box.width / 2;
  const cursorAt = (y: number) => page.evaluate(([px, py]) => {
    const element = document.elementFromPoint(px, py);
    return element ? getComputedStyle(element).cursor : "none";
  }, [x, y]);
  for (let y = box.y + 1; y < box.y + box.height + 30; y += 1) {
    await page.mouse.move(x, y);
    expect(["auto", "default"]).toContain(await cursorAt(y));
  }
});
