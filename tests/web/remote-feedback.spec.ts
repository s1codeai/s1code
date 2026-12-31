import { expect, test, type Locator, type Page } from "@playwright/test";
import { activeThread, openSeededThread, seededThread } from "./checkout";
import { call } from "./daemon";
import { holdRequests } from "./held";
import { markDone, chooseScenario, deleteThread, pendingChats, pickScenario, startScenario } from "./scenarios";

const preferPlace = async (baseURL: string | undefined, mode: "worktree" | null) =>
  expect((await call(baseURL ?? "", "settings.update", { worktree_launch: { mode } })).ok).toBe(true);

async function writeNewChat(page: Page, text: string) {
  await page.goto("/");
  await page.getByTestId("nav-new").click();
  await chooseScenario(page, "attach");
  await page.getByTestId("new-input").locator("textarea").fill(text);
}

test("launch paints the local message before dispatch and a late receipt cannot steal navigation", async ({ page }) => {
  const gate = Promise.withResolvers<void>();
  const ready = Promise.withResolvers<void>();
  const created = Promise.withResolvers<void>();
  const sent: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    let id: string | undefined;
    route.onMessage(async (data) => {
      const frame = JSON.parse(String(data));
      if (frame.op === "thread.launch") {
        id = frame.id;
        sent.push(frame.params.initial_message);
        ready.resolve();
        await gate.promise;
      }
      if (frame.op === "message.dispatch" || frame.op === "message.send") sent.push(frame.params.text);
      server.send(data);
    });
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      route.send(data);
      if (id && id === frame.id && frame.ok) created.resolve();
    });
  });
  const original = await openSeededThread(page);
  await page.getByTestId("nav-new").click();
  await chooseScenario(page, "tools");
  const text = "Start another chat on the slow host";
  await page.getByTestId("new-input").locator("textarea").fill(text);
  await page.getByTestId("new-send").click();
  await ready.promise;
  await expect(page.getByTestId("launch-bubble")).toHaveText(text);
  await expect(pendingChats(page)).toHaveAccessibleName(text);
  await original.click();
  await expect(page.getByTestId("thread-title")).toHaveAccessibleName(seededThread);
  gate.resolve();
  await created.promise;
  await expect(pendingChats(page)).toHaveCount(0);
  await expect(page.getByTestId("thread-title")).toHaveAccessibleName(seededThread);
  expect(sent).toEqual([text]);
  await markDone(page, text);
});

test("a new chat opens in the place its launch was shown and leaves the caret in the composer", async ({ page }) => {
  const gates: PromiseWithResolvers<void>[] = [];
  let hold = true;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage(async (data) => {
      if (hold && JSON.parse(String(data)).op === "thread.launch") {
        const gate = Promise.withResolvers<void>();
        gates.push(gate);
        await gate.promise;
      }
      server.send(data);
    });
  });
  await openSeededThread(page);
  const begin = async (text: string) => {
    await page.getByTestId("nav-new").click();
    await page.getByTestId("new-input").locator("textarea").fill(text);
    await page.getByTestId("new-send").click();
  };
  const said = (text: string) => page.getByTestId("conversation").getByTestId(/^bubble-text-/).filter({ hasText: text, visible: true });
  const places = async (...parts: Locator[]) => Promise.all(parts.map((part) => part.boundingBox()));
  const held = "A chat that waits for its host";
  await begin(held);
  const launch = [page.getByTestId("launch-title"), page.getByTestId("launch-bubble-text"), page.getByTestId("launch-composer-bar"), page.getByTestId("launch-agent-menu")];
  for (const part of launch) await expect(part).toBeVisible();
  await expect(launch[0]).toHaveAccessibleName(held);
  const before = await places(...launch);
  await expect.poll(() => gates.length).toBe(1);
  gates[0].resolve();
  await expect(said(held)).toHaveCount(1);
  const chat = [page.getByTestId("thread-title"), said(held), page.getByTestId("composer-bar"), page.getByTestId("agent-menu")];
  await expect.poll(() => places(...chat)).toEqual(before);
  hold = false;
  const quick = "A chat whose host answers at once";
  await begin(quick);
  await expect(said(quick)).toHaveCount(1);
  await expect(page.getByTestId("composer-input").locator("textarea")).toBeFocused();
  await page.keyboard.insertText("And one more thing");
  await expect(page.getByTestId("composer-input")).toContainText("And one more thing");
  await page.getByTestId("composer-input").locator("textarea").fill("");
  await deleteThread(page, quick);
  await deleteThread(page, held);
});

test("a new chat takes its place in the list at once and confirming it moves nothing", async ({ page }) => {
  const answered = Promise.withResolvers<() => void>();
  const listed = Promise.withResolvers<void>();
  const text = "Keep my place in the list";
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    let launch: string | undefined;
    route.onMessage((data) => {
      const { id, op } = JSON.parse(String(data));
      if (op === "thread.launch") launch = id;
      server.send(data);
    });
    server.onMessage((data) => {
      if (launch !== undefined && JSON.parse(String(data)).id === launch) return answered.resolve(() => route.send(data));
      route.send(data);
      if (String(data).includes(text)) listed.resolve();
    });
  });
  const neighbour = await openSeededThread(page);
  await page.getByTestId("nav-new").click();
  await chooseScenario(page, "attach");
  await page.getByTestId("new-input").locator("textarea").fill(text);
  await page.evaluate(([chat, beside]) => {
    const seen = { rows: 0, places: [] as string[] };
    const look = () => {
      const rows = [...document.querySelectorAll('[data-testid="pending-chat"], [data-testid^="thread-thr_"]')];
      const tops = (name: string) => rows.filter((row) => row.getAttribute("aria-label") === name).map((row) => row.getBoundingClientRect().top);
      const places = `${tops(chat)} ${tops(beside)}`;
      seen.rows = Math.max(seen.rows, tops(chat).length);
      if (seen.places.at(-1) !== places) seen.places.push(places);
      requestAnimationFrame(look);
    };
    look();
    Object.assign(window, { seen });
  }, [text, seededThread]);
  const before = await neighbour.boundingBox();
  await page.getByTestId("new-send").click();
  const confirm = await answered.promise;
  await listed.promise;
  const row = pendingChats(page);
  await expect(row).toHaveAttribute("aria-selected", "true");
  const place = await row.boundingBox();
  expect(place?.y).toBe(before?.y);
  confirm();
  await expect(row).toHaveCount(0);
  const chat = page.getByTestId("sidebar").getByRole("button", { name: text, exact: true });
  await expect(chat).toHaveAttribute("aria-selected", "true");
  await expect.poll(() => chat.boundingBox()).toEqual(place);
  const seen = await page.evaluate(() => (window as never as { seen: { rows: number; places: string[] } }).seen);
  expect(seen.rows).toBe(1);
  expect(seen.places).toHaveLength(2);
  await markDone(page, text);
});

test("a chat that opens behind a dialog leaves the caret in the dialog", async ({ page }) => {
  const started = Promise.withResolvers<() => void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const forward = () => server.send(data);
      if (JSON.parse(String(data)).op === "thread.launch") started.resolve(forward);
      else forward();
    });
  });
  await openSeededThread(page);
  await page.getByTestId("nav-new").click();
  const text = "A chat that opens behind a dialog";
  await page.getByTestId("new-input").locator("textarea").fill(text);
  await page.getByTestId("new-send").click();
  const open = await started.promise;
  await page.getByTestId("nav-add-project").click();
  const name = page.getByTestId("add-project-name").getByRole("textbox");
  await expect(name).toBeFocused();
  await page.keyboard.insertText("Parser ");
  open();
  await expect(page.getByTestId("thread-title")).toHaveAccessibleName(text);
  await expect(page.getByTestId("composer-input")).toBeVisible();
  await page.keyboard.insertText("tools");
  await expect(name).toHaveValue("Parser tools");
  await page.keyboard.press("Escape");
  await expect(name).toHaveCount(0);
  await expect(page.getByTestId("composer-input")).not.toContainText("tools");
  await deleteThread(page, text);
});

test("a blocked send shows exactly once and a second draft stays editable", async ({ page }) => {
  const gate = Promise.withResolvers<void>();
  const started = Promise.withResolvers<void>();
  const sent: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage(async (data) => {
      const frame = JSON.parse(String(data));
      if (frame.op === "message.dispatch") {
        sent.push(frame.params.text);
        started.resolve();
        await gate.promise;
      }
      server.send(data);
    });
  });
  await startScenario(page, "steer", "Hold the first turn");
  const chat = page.getByTestId("conversation");
  await expect(chat).toContainText("Send a follow-up prompt");
  const input = page.getByTestId("composer-input").locator("textarea");
  await input.fill("First waiting message");
  await page.getByTestId("send").click();
  await started.promise;
  await expect(chat.getByText("First waiting message", { exact: true }).filter({ visible: true })).toHaveCount(1);
  await expect(page.getByTestId("composer-input")).not.toContainText("First waiting message");
  await expect(page.getByTestId("stop")).toBeVisible();
  await input.focus();
  await page.keyboard.insertText("Second waiting message");
  await page.getByTestId("send").click();
  await expect(chat.getByText("Second waiting message", { exact: true }).filter({ visible: true })).toHaveCount(1);
  await expect(page.getByTestId("stop")).toBeVisible();
  await input.focus();
  await page.keyboard.insertText("Still editing");
  expect(sent).toEqual(["First waiting message"]);
  gate.resolve();
  const queue = page.getByTestId("queued-message").filter({ visible: true });
  await expect(queue).toContainText(["First waiting message", "Second waiting message"]);
  await expect(chat.getByTestId(/^bubble-local/).filter({ visible: true })).toHaveCount(0);
  await expect(page.getByTestId("composer-input")).toContainText("Still editing");
  expect(sent).toEqual(["First waiting message", "Second waiting message"]);
  await input.press("ControlOrMeta+a");
  await input.press("Backspace");
  const stop = page.getByTestId("stop");
  for (const [index, message] of sent.entries()) {
    await stop.click();
    await expect(queue).toHaveCount(sent.length - index - 1);
    await expect(stop).toBeVisible();
    await expect(chat.getByText(message, { exact: true }).filter({ visible: true })).toHaveCount(1);
  }
  await stop.click();
  await expect(stop).toBeHidden();
  await markDone(page, "Hold the first turn");
});

for (const width of [1200, 420]) {
  test(`a sent message stands where it stays once the host confirms it at ${width}px`, async ({ page }) => {
    const sent = Promise.withResolvers<() => void>();
    await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
      const server = route.connectToServer();
      route.onMessage((data) => {
        const forward = () => server.send(data);
        if (JSON.parse(String(data)).op === "message.dispatch") sent.resolve(forward);
        else forward();
      });
    });
    const title = `A steady place at ${width}px`;
    await startScenario(page, "attach", title);
    const chat = page.getByTestId("conversation");
    const answerText = "No attachments or file mentions.";
    const answers = chat.getByText(answerText).filter({ visible: true });
    const footer = chat.getByTestId("copy-answer").filter({ visible: true });
    await expect(answers).toHaveCount(1);
    await expect(footer).toHaveCount(1);
    const firstId = await chat.getByTestId(/^answer-itm_/).filter({ visible: true }).first().getAttribute("data-testid");
    const first = page.getByTestId(firstId!);
    const anchor = first.getByText(answerText).filter({ visible: true });
    await page.setViewportSize({ width, height: 800 });
    await expect(page.getByTestId(width < 600 ? "open-drawer" : "sidebar")).toBeVisible();
    const text = "Does this move?";
    const editor = page.getByTestId("composer-input");
    await editor.locator("textarea").fill(text);
    await expect(editor).toContainText(text);
    const send = page.getByTestId("send");
    await expect(send).toBeEnabled();
    await send.click();
    await page.mouse.move(4, 4);
    const bubble = chat.getByTestId(/^bubble-text-/).filter({ hasText: text, visible: true });
    await expect(bubble).toHaveCount(1);
    const confirm = await sent.promise;
    const distance = async () => {
      await expect(anchor).toBeInViewport();
      await expect(bubble).toBeInViewport();
      const [message, previous] = await Promise.all([bubble.boundingBox(), anchor.boundingBox()]);
      return Math.round(message!.y - previous!.y);
    };
    const before = await distance();
    if (width > 600) await expect.poll(() => footer.evaluate((node) => node.checkVisibility({ opacityProperty: true }))).toBe(false);
    confirm();
    const reply = chat.getByTestId("answer-row").filter({ hasNot: first, visible: true }).getByTestId("copy-answer");
    await expect(reply).toHaveCount(1);
    await expect(reply).toBeInViewport();
    await expect(answers).toHaveCount(2);
    await expect.poll(() => distance()).toBe(before);
    await page.setViewportSize({ width: 1200, height: 800 });
    await expect(page.getByTestId("sidebar")).toBeVisible();
    await markDone(page, title);
  });
}

test("pin is visible before receipt and a rejection restores the previous position", async ({ page }) => {
  const reject = Promise.withResolvers<() => void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op === "thread.update" && params.pinned === true) {
        reject.resolve(() => route.send(JSON.stringify({ id, ok: false, error: { code: "server_busy" } })));
      } else server.send(data);
    });
  });
  const row = await openSeededThread(page);
  const pin = page.getByTestId("pinned-toggle");
  await expect(pin).toHaveCount(0);
  await row.click({ button: "right" });
  await page.getByTestId("thread-menu-pin").click();
  const deny = await reject.promise;
  await expect(pin).toBeVisible();
  deny();
  await expect(pin).toHaveCount(0);
  await expect(row).toBeVisible();
});

test("an unknown result retries with the original message identity and a refusal can be edited", async ({ page }) => {
  const commands: string[] = [];
  const answers = ["disconnected", "server_busy", "thread_busy"];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op !== "message.dispatch") return server.send(data);
      route.send(JSON.stringify({ id, ok: false, error: { code: answers[commands.length] } }));
      commands.push(params.client_msg_id);
    });
  });
  await openSeededThread(page);
  const editor = page.getByTestId("composer-input");
  const text = "Keep this prompt until I decide";
  await editor.locator("textarea").fill(text);
  await page.getByTestId("send").click();
  const retry = page.getByRole("button", { name: "Retry delivery" });
  const restore = page.getByRole("button", { name: "Return to draft" });
  for (const attempts of [1, 2]) {
    await expect(page.getByTestId(/^delivery-/)).toContainText("May not have been delivered");
    await expect(restore).toHaveCount(0);
    expect(commands).toHaveLength(attempts);
    await retry.click();
    await expect.poll(() => commands.length).toBe(attempts + 1);
  }
  await restore.click();
  await expect(editor).toContainText(text);
  expect(commands[0]).toBeTruthy();
  expect(new Set(commands).size).toBe(1);
});

test("a message taken back after a clear still asks for a fresh session", async ({ page }) => {
  const fresh: unknown[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op !== "message.dispatch") return server.send(data);
      fresh.push(params.fresh_context);
      route.send(JSON.stringify({ id, ok: false, error: { code: "server_busy" } }));
    });
  });
  const chat = "A chat that starts over";
  await startScenario(page, "attach", chat);
  await expect(page.getByTestId("conversation")).toContainText("No attachments or file mentions.");
  const editor = page.getByTestId("composer-input");
  const send = async (text: string) => {
    await editor.locator("textarea").fill(text);
    await page.getByTestId("send").click();
  };
  const notice = page.getByTestId("fresh-session");
  const restore = page.getByRole("button", { name: "Return to draft" });
  await send("/clear");
  await expect(notice).toBeVisible();
  await send("Start over with this");
  await expect(notice).toHaveCount(0);
  await restore.click();
  await expect(editor).toContainText("Start over with this");
  await expect(notice).toBeVisible();
  await page.getByTestId("fresh-session").click();
  await page.getByTestId("send").click();
  await restore.click();
  await expect(editor).toContainText("Start over with this");
  await expect(notice).toHaveCount(0);
  expect(fresh).toEqual([true, undefined]);
  await editor.locator("textarea").fill("");
  await markDone(page, chat);
});

test("a chat whose creation went unanswered keeps its page and retries under the same identity", async ({ page }) => {
  const launched: { command: unknown; text: unknown }[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op !== "thread.launch") return server.send(data);
      launched.push({ command: params.command_id, text: params.initial_message });
      const code = ["disconnected", undefined, "server_busy"][launched.length - 1];
      if (!code) return server.send(data);
      route.send(JSON.stringify({ id, ok: false, error: { code } }));
    });
  });
  await openSeededThread(page);
  const input = page.getByTestId("new-input");
  const begin = async (text: string) => {
    await page.getByTestId("nav-new").click();
    await expect(input).toContainText("Describe a task");
    await input.locator("textarea").fill(text);
    await page.getByTestId("new-send").click();
  };
  const said = (text: string) => page.getByTestId("conversation").getByTestId(/^bubble-text-/).filter({ hasText: text, visible: true });
  const [lost, other] = ["A chat nobody confirmed", "A chat right after it"];
  await begin(lost);
  const problem = page.getByTestId("new-launch-error");
  await expect(problem).toContainText("May not have been delivered");
  await expect(page.getByTestId("launch-bubble")).toHaveText(lost);
  await expect(page.getByRole("button", { name: "Return to draft" })).toHaveCount(0);
  await begin(other);
  await expect(said(other)).toHaveCount(1);
  const waiting = pendingChats(page);
  const workspace = page.getByTestId("sidebar").getByRole("button", { name: "repo", exact: true });
  const header = await workspace.boundingBox();
  const listed = await waiting.boundingBox();
  expect(listed!.y).toBeGreaterThan(header!.y);
  await workspace.click();
  await expect.poll(async () => (await waiting.boundingBox())!.y).toBeLessThan(header!.y);
  await workspace.click();
  await expect.poll(() => waiting.boundingBox()).toEqual(listed);
  await waiting.click();
  await expect(page.getByTestId("launch-bubble")).toHaveText(lost);
  await problem.getByRole("button", { name: "Retry" }).click();
  await expect.poll(() => launched.length).toBe(3);
  await expect(problem).toContainText("May not have been delivered");
  await expect(page.getByTestId("launch-bubble")).toHaveText(lost);
  await problem.getByRole("button", { name: "Retry" }).click();
  await expect(said(lost)).toHaveCount(1);
  await expect(pendingChats(page)).toHaveCount(0);
  expect(launched.map(({ text }) => text)).toEqual([lost, other, lost, lost]);
  const [first, second, ...again] = launched.map(({ command }) => command);
  expect(again).toEqual([first, first]);
  expect(second).not.toEqual(first);
  await deleteThread(page, lost);
  await deleteThread(page, other);
});

test("a refused chat without a workspace returns with the model it was written for", async ({ page }) => {
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op } = JSON.parse(String(data));
      if (op !== "thread.launch") return server.send(data);
      route.send(JSON.stringify({ id, ok: false, error: { code: "server_busy" } }));
    });
  });
  await page.goto("/");
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-project-menu").hover();
  await page.getByTestId("new-project-clear").click();
  await chooseScenario(page, "attach");
  const text = "Keep the model I picked";
  await page.getByTestId("new-input").locator("textarea").fill(text);
  await page.getByTestId("new-send").click();
  await expect(page.getByTestId("new-launch-error")).toContainText("This machine is busy");
  await expect(page.getByTestId("new-input")).toContainText(text);
  await expect(page.getByTestId("new-agent-menu")).toContainText("attach");
});

test("a model pick stays in the composer and a refused dispatch keeps the original message", async ({ page }) => {
  const held = Promise.withResolvers<() => void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op !== "message.dispatch" || params.transition?.selection.model_id !== "markdown") return server.send(data);
      held.resolve(() => route.send(JSON.stringify({ id, ok: false, error: { code: "server_busy" } })));
    });
  });
  const title = "Choose without waiting";
  await startScenario(page, "attach", title);
  await expect(page.getByTestId("conversation")).toContainText("No attachments or file mentions.");
  const picker = page.getByTestId("agent-menu");
  await picker.click();
  await pickScenario(page, "markdown", "agent-menu");
  await expect(picker).toContainText("markdown");
  await page.getByTestId("composer-input").locator("textarea").fill("Use the chosen model");
  await page.getByTestId("send").click();
  const refuse = await held.promise;
  await page.getByTestId("composer-input").locator("textarea").fill("Still typing");
  await expect(picker).toContainText("markdown");
  refuse();
  await expect(page.getByTestId("conversation").getByTestId(/^delivery-/)).toContainText("Not sent");
  await expect(picker).toContainText("markdown");
  await expect(page.getByTestId("composer-input")).toContainText("Still typing");
  await page.getByRole("button", { name: "Return to draft" }).click();
  await markDone(page, title);
});

test("a model favorite can be added and removed before either settings receipt", async ({ page }) => {
  const changes: { favorite: boolean; refuse: () => void }[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      const patch = params?.agent_model_patch?.model_favorite;
      if (op !== "settings.update" || !patch) return server.send(data);
      changes.push({ favorite: patch.favorite, refuse: () => route.send(JSON.stringify({ id, ok: false, error: { code: "server_busy" } })) });
    });
  });
  await openSeededThread(page);
  await page.getByTestId("nav-new").click();
  await chooseScenario(page, "markdown");
  await page.getByTestId("new-agent-menu").click();
  const star = page.getByTestId("picker-favorite");
  await expect(star).toHaveAccessibleName("Favorite model");
  await star.click();
  await expect(star).toHaveAccessibleName("Remove from favorites");
  await star.click();
  await expect(star).toHaveAccessibleName("Favorite model");
  expect(changes.map((entry) => entry.favorite)).toEqual([true, false]);
  changes[1]!.refuse();
  await expect(star).toHaveAccessibleName("Remove from favorites");
  changes[0]!.refuse();
  await expect(star).toHaveAccessibleName("Favorite model");
});

test("a message sent right after a settings change shows at once and never runs with the previous settings", async ({ page }) => {
  type Change = { refuse: () => void; pass: () => void };
  const changes: ((change: Change) => void)[] = [];
  const nextChange = () => new Promise<Change>((resolve) => changes.push(resolve));
  const sent: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op === "message.dispatch" || op === "message.send") sent.push(params.text);
      const held = op === "thread.update" && params.permission_mode ? changes.shift() : undefined;
      if (!held) return server.send(data);
      sent.push("change");
      held({
        refuse: () => route.send(JSON.stringify({ id, ok: false, error: { code: "server_busy" } })),
        pass: () => server.send(data),
      });
    });
  });
  const title = "Switch the permission and go on";
  await startScenario(page, "markdown", title);
  await expect(page.getByTestId("stop")).toHaveCount(0);
  const chat = page.getByTestId("conversation");
  const editor = page.getByTestId("composer-input");
  const permission = page.getByTestId("permission-menu");
  const bubble = (text: string) => chat.getByText(text, { exact: true }).filter({ visible: true });
  const withPicker = async <T,>(use: () => Promise<T>) => {
    await page.getByTestId("agent-menu").click();
    await expect(page.getByTestId("picker-card")).toBeVisible();
    const result = await use();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("picker-card")).toBeHidden();
    return result;
  };
  const choose = async (mode: string) => {
    const change = nextChange();
    await withPicker(async () => {
      await permission.click();
      await page.getByTestId(`permission-${mode}`).click();
      await expect(page.getByTestId(`permission-${mode}`)).toBeHidden();
    });
    return change;
  };
  const showsPermission = (name: string | RegExp) => withPicker(() => expect(permission).toHaveAccessibleName(name));
  const say = async (text: string) => {
    await editor.locator("textarea").fill(text);
    await editor.locator("textarea").press("Enter");
    await expect(bubble(text)).toHaveCount(1);
    await expect(editor).not.toContainText(text);
  };
  const before = await withPicker(() => permission.getAttribute("aria-label"));

  const refused = await choose("autoAcceptEdits");
  await showsPermission(/Auto-edit/);
  await say("Use the new permission");
  await expect(page.getByTestId(/^delivery-/).filter({ visible: true })).toContainText("Sending…");
  refused.refuse();
  await showsPermission(before ?? "");
  await expect(page.getByTestId(/^delivery-/)).toContainText("Not sent: The new chat settings weren’t applied");
  await page.getByRole("button", { name: "Return to draft" }).click();
  await expect(editor).toContainText("Use the new permission");
  expect(sent).toEqual(["change"]);
  await editor.locator("textarea").press("ControlOrMeta+a");
  await editor.locator("textarea").press("Backspace");

  const accepted = await choose("autoAcceptEdits");
  await say("Use it this time");
  expect(sent).toEqual(["change", "change"]);
  accepted.pass();
  await expect(page.getByTestId(/^bubble-local/)).toHaveCount(0);
  await expect(page.getByTestId(/^delivery-/)).toHaveCount(0);
  expect(sent).toEqual(["change", "change", "Use it this time"]);
  await showsPermission(/Auto-edit/);

  await markDone(page, title);
});

test("a new chat in the current checkout does not wait for the branch list", async ({ page }) => {
  const daemon = await holdRequests(page);
  daemon.hold("project.worktree.refs", "thread.launch");
  const text = "Start before the branches are known";
  await writeNewChat(page, text);
  await expect(page.getByTestId("new-git-loading")).toBeVisible();
  await page.getByTestId("new-send").click();
  const launch = await daemon.next("thread.launch");
  expect(launch.params).toMatchObject({ workspace_strategy: { type: "root" } });
  launch.accept();
  await expect(page.getByTestId("conversation").getByTestId(/^bubble-text-/)).toHaveText(text);
  await markDone(page, text);
});

test("a new chat meant for its own worktree is sent before the branches are known and starts from the base they name", async ({ page, baseURL }) => {
  const daemon = await holdRequests(page);
  daemon.hold("project.worktree.refs", "thread.launch");
  const text = "Work beside my checkout";
  await preferPlace(baseURL, "worktree");
  try {
    await writeNewChat(page, text);
    await expect(page.getByTestId("new-git-loading")).toBeVisible();
    await page.getByTestId("new-send").click();
    await expect(page.getByTestId("launch-bubble")).toHaveText(text);
    expect(daemon.asked("thread.launch")).toBe(0);
    daemon.release("project.worktree.refs");
    const launch = await daemon.next("thread.launch");
    expect(launch.params).toMatchObject({ workspace_strategy: { type: "worktree", baseRef: { refName: expect.stringMatching(/^refs\/(heads|remotes\/origin)\/main$/) } } });
    launch.refuse("server_busy");
    await expect(page.getByTestId("new-launch-error")).toContainText("This machine is busy");
    await expect(page.getByTestId("new-branch-menu")).toHaveText(/main/);
  } finally {
    await preferPlace(baseURL, null);
  }
});

test("a new chat meant for its own worktree comes back for a base when the branches name none", async ({ page, baseURL }) => {
  const daemon = await holdRequests(page);
  daemon.hold("project.worktree.refs", "thread.launch");
  const text = "Ask me for the base";
  const send = page.getByTestId("new-send");
  await preferPlace(baseURL, "worktree");
  try {
    await writeNewChat(page, text);
    await send.click();
    await expect(page.getByTestId("launch-bubble")).toHaveText(text);
    daemon.answer("project.worktree.refs", { repository: true, current_branch: null, worktree_paths: [], refs: { branches: [{ name: "main", remote: false }] } });
    await expect(page.getByTestId("new-launch-error")).toContainText("Choose a base branch for the worktree first.");
    await expect(page.getByTestId("new-input")).toContainText(text);
    await expect(send).toBeDisabled();
    expect(daemon.asked("thread.launch")).toBe(0);
  } finally {
    await preferPlace(baseURL, null);
  }
});

test("a new chat meant for its own worktree asks before it uses the current checkout", async ({ page, baseURL }) => {
  const launched: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op } = JSON.parse(String(data));
      if (op === "project.worktree.refs") return route.send(JSON.stringify({ id, ok: false, error: { code: "server_busy" } }));
      if (op === "thread.launch") launched.push(String(data));
      server.send(data);
    });
  });
  const text = "Keep my checkout as it is";
  await preferPlace(baseURL, "worktree");
  try {
    await writeNewChat(page, text);
    await expect(page.getByText("Couldn’t load worktree options.")).toBeVisible();
    await expect(page.getByTestId("new-send")).toBeDisabled();
    await page.getByRole("button", { name: "Use your folder" }).click();
    await expect(page.getByTestId("new-send")).toBeEnabled();
    await page.getByTestId("new-send").click();
    await expect(page.getByTestId("conversation").getByTestId(/^bubble-text-/)).toHaveText(text);
  } finally {
    await preferPlace(baseURL, null);
  }
  expect(launched).toHaveLength(1);
  expect(launched[0]).not.toContain("worktree");
  await markDone(page, text);
});

test("a chat started from an issue stays on its launch page until its first message is in line", async ({ page, baseURL }) => {
  const env = await call<{ projects: { project_id: string; name: string }[] }>(baseURL ?? "", "env.subscribe");
  const project = env.result?.projects.find(({ name }) => name === "repo");
  if (!project) throw new Error("missing workspace");
  const at = new Date().toISOString();
  const repository = { project_id: project.project_id, project_name: project.name, host: "github.com", name: "example/repo" };
  const url = "https://github.com/example/repo/issues/7";
  const summary = { display_key: "#7", title: "Parser drops the last line", state: { category: "open", name: "Open" }, author: "reporter", assignees: [], labels: [], updated_at: at, comment_count: 0 };
  const key = { tracker: "github", host: repository.host, scope: repository.name, key: "7" };
  const entries = [{ repository, item: { kind: "issue", value: { number: 7, key, url, summary, created_at: at } } }];
  const linked = Promise.withResolvers<() => void>();
  const sent: unknown[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      const answer = (result: object) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "sourceControl.list") answer({ project_count: 1, repositories: [repository], entries, failures: [], next_cursors: {} });
      else if (op === "sourceControl.issue.get") answer({ ...summary, states: [summary.state], can_set_state: false, created_at: at, body: "The last line is missing.", comments: [], comments_truncated: false, linked_pull_requests: [] });
      else if (op === "thread.issue.link") linked.resolve(() => answer({}));
      else {
        if (op === "message.dispatch") sent.push(params.text);
        server.send(data);
      }
    });
  });
  await page.goto("/");
  await page.getByTestId("nav-review").click();
  await page.getByTestId("review-issues").click();
  await page.getByRole("button", { name: summary.title, exact: true }).click();
  await page.getByTestId("forge-start-thread").click();
  await chooseScenario(page, "attach");
  const text = "Fix the missing line";
  await page.getByTestId("new-input").locator("textarea").fill(text);
  await page.getByTestId("new-send").click();
  const confirm = await linked.promise;
  const row = page.getByTestId("sidebar").getByRole("button", { name: text, exact: true });
  await expect(row).toHaveCount(1);
  for (const open of [() => row.click(), async () => {
    await page.getByTestId("nav-new").click();
    await page.getByTestId("nav-search").click();
    const palette = page.getByTestId("search-dialog");
    await palette.getByPlaceholder("Search chats, workspaces and actions…").fill(text);
    await palette.getByText(text, { exact: true }).click();
  }]) {
    await open();
    await expect(page.getByTestId("launch-bubble")).toHaveText(text);
    await expect(page.getByTestId("send")).toHaveCount(0);
  }
  expect(sent).toEqual([]);
  confirm();
  await expect(page.getByTestId("conversation").getByTestId(/^bubble-text-/)).toHaveText(text);
  expect(sent).toEqual([text]);
  await expect(page.getByTestId("conversation").getByTestId("copy-answer")).toBeVisible();
  const { threadId } = await activeThread(page, baseURL!);
  await markDone(page, text);
  expect((await call(baseURL!, "thread.delete", { thread_id: threadId })).ok).toBe(true);
});

test("a new chat accepts follow-ups before launch and keeps a further draft", async ({ page }) => {
  const release = Promise.withResolvers<void>();
  const started = Promise.withResolvers<void>();
  const sent: string[] = [];
  const follow = ["A second message", "One after that"];
  const delivered = Promise.withResolvers<boolean>();
  let finalId: string | undefined;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage(async (data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op === "thread.launch") {
        started.resolve();
        await release.promise;
        sent.push(params.initial_message);
      }
      if (op === "message.dispatch") {
        sent.push(params.text);
        if (params.text === follow[1]) finalId = id;
      }
      server.send(data);
    });
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      route.send(data);
      if (finalId && frame.id === finalId) delivered.resolve(frame.ok);
    });
  });
  await openSeededThread(page);
  await page.getByTestId("nav-new").click();
  await chooseScenario(page, "attach");
  const title = "Write while starting";
  await page.getByTestId("new-input").locator("textarea").fill(title);
  await page.getByTestId("new-send").click();
  await started.promise;
  const draft = page.getByTestId("launch-input").locator("textarea");
  await expect(draft).toBeEditable();
  for (const text of follow) {
    await draft.fill(text);
    await draft.press("Enter");
    await expect(page.getByTestId("launch-preview")).toContainText(text);
    await expect(page.getByTestId("launch-input")).not.toContainText(text);
  }
  const unsent = "Keep typing until it is ready";
  await draft.fill(unsent);
  await page.getByTestId("nav-new").click();
  await expect(page.getByTestId("new-input")).not.toContainText(unsent);
  await pendingChats(page).click();
  await expect(page.getByTestId("launch-input")).toContainText(unsent);
  expect(sent).toEqual([]);
  release.resolve();
  const chat = page.getByTestId("conversation");
  for (const text of [title, ...follow]) await expect(chat.getByText(text, { exact: true }).filter({ visible: true })).toHaveCount(1);
  expect(await delivered.promise).toBe(true);
  await expect(chat.getByTestId(/^bubble-local/)).toHaveCount(0);
  await expect(chat.getByTestId(/^delivery-/)).toHaveCount(0);
  await expect(page.getByTestId("composer-input")).toContainText(unsent);
  expect(sent).toEqual([title, ...follow]);
  await deleteThread(page, title);
});

test("implementing a plan puts its prompt in the conversation before permission to leave plan mode arrives", async ({ page }) => {
  const held = Promise.withResolvers<() => void>();
  const sent: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { op, params } = JSON.parse(String(data));
      if (op === "thread.update" && params.interaction_mode === "default") return held.resolve(() => server.send(data));
      if (op === "message.dispatch" || op === "message.send") sent.push(params.text);
      server.send(data);
    });
  });
  await openSeededThread(page);
  await page.getByTestId("nav-new").click();
  await chooseScenario(page, "plan");
  const editor = page.getByTestId("new-input").locator("textarea");
  await editor.fill("/plan");
  await page.getByTestId("mention-command-plan").click();
  await expect(page.getByTestId("new-plan-mode")).toBeVisible();
  const title = "Implement it when ready";
  await editor.fill(title);
  await page.getByTestId("new-send").click();
  await page.getByTestId("implement-plan").filter({ visible: true }).first().click();
  const release = await held.promise;
  const prompt = "Implement the proposed plan";
  const chat = page.getByTestId("conversation");
  await expect(chat.getByText(prompt, { exact: true }).filter({ visible: true }).first()).toBeVisible();
  expect(sent).toEqual([]);
  release();
  await expect(chat.getByTestId(/^bubble-local/)).toHaveCount(0);
  expect(sent).toEqual([prompt]);
  await deleteThread(page, title);
});

test("a late done receipt leaves another selected chat alone", async ({ page }) => {
  const held = Promise.withResolvers<() => void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { op, params } = JSON.parse(String(data));
      if (op === "thread.update" && params.settled) return held.resolve(() => server.send(data));
      server.send(data);
    });
  });
  const title = "Leave the other chat in place";
  await startScenario(page, "attach", title);
  await expect(page.getByTestId("conversation")).toContainText("No attachments or file mentions.");
  const sidebar = page.getByTestId("sidebar");
  const previous = sidebar.getByRole("button", { name: title, exact: true });
  await expect(page.getByTestId("stop")).toHaveCount(0);
  await previous.click({ button: "right" });
  await page.getByTestId("thread-menu-archive").click();
  const finish = await held.promise;
  await sidebar.getByRole("button", { name: seededThread, exact: true }).click();
  await expect(page.getByTestId("thread-title")).toHaveAccessibleName(seededThread);
  finish();
  await expect(previous).toHaveCount(0);
  await expect(page.getByTestId("thread-title")).toHaveAccessibleName(seededThread);
});

test("a half-typed workspace name and an open chat menu outlast changes from elsewhere", async ({ page, baseURL }) => {
  const id = (key: string) => page.getByTestId(key);
  await openSeededThread(page);
  const { threadId: thread_id, project } = await activeThread(page, baseURL!);
  const project_id = project!.project_id;
  const update = async (op: "thread.update" | "project.update", params: object) => expect((await call(baseURL!, op, params)).ok).toBe(true);
  const rename = async (title: string) => {
    await update("thread.update", { thread_id, title });
    await expect(id(`thread-${thread_id}`)).toContainText(title);
  };
  try {
    await id("sidebar").getByTestId(`workspace-${project_id}`).click({ button: "right" });
    await id("workspace-menu-rename").click();
    const input = id(`workspace-rename-${project_id}`).getByRole("textbox");
    await input.fill("Half typed");
    await update("project.update", { project_id, worktree_sparse_patterns_path: "patterns.txt" });
    await rename("Renamed nearby");
    await expect(input).toHaveValue("Half typed");
    await expect(input).toBeFocused();
    await input.press("Escape");

    await page.setViewportSize({ width: 420, height: 800 });
    await id("open-drawer").click();
    await id(`thread-more-${thread_id}`).click();
    await expect(id("thread-menu-rename")).toBeVisible();
    await rename("Renamed below");
    await expect(id("thread-menu-rename")).toBeVisible();
  } finally {
    await update("project.update", { project_id, name: "repo", worktree_sparse_patterns_path: null });
    await update("thread.update", { thread_id, title: seededThread });
  }
});

test("a workspace rename is visible everywhere before its receipt and a refusal restores the old name", async ({ page, baseURL }) => {
  const { result } = await call<{ projects: { project_id: string; name: string }[] }>(baseURL!, "env.subscribe");
  const project = result!.projects.find(({ name }) => name === "repo")!;
  const reject = Promise.withResolvers<() => void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (frame.op === "project.update" && frame.params.project_id === project.project_id) {
        reject.resolve(() => route.send(JSON.stringify({ id: frame.id, ok: false, error: { code: "invalid_params" } })));
      } else server.send(data);
    });
  });
  await openSeededThread(page);
  const id = (key: string) => page.getByTestId(key);
  const row = id("sidebar").getByTestId(`workspace-${project.project_id}`);
  await row.click({ button: "right" });
  await id("workspace-menu-rename").click();
  const input = id(`workspace-rename-${project.project_id}`).getByRole("textbox");
  await input.fill("Working title");
  await input.press("Enter");
  const refuse = await reject.promise;
  await expect(input).toHaveCount(0);
  await expect(row).toContainText("Working title");
  await id("nav-settings").click();
  await id("settings-nav-projects").click();
  const settings = id("settings-page-projects");
  await expect(settings.getByText("Working title", { exact: true }).first()).toBeVisible();
  refuse();
  await expect(settings.getByText("Working title", { exact: true })).toHaveCount(0);
  await expect(settings.getByText(project.name, { exact: true }).first()).toBeVisible();
});
