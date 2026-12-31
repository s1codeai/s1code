import { expect, test } from "@playwright/test";
import { deleteThread, markDone, pickScenario, startScenario } from "./scenarios";

test("a draft replaces Stop, survives queueing and can steer past the queue", async ({ page, context }) => {
  const prompt = "Wait here";
  await startScenario(page, "steer", prompt);
  const stop = page.getByTestId("stop");
  const send = page.getByTestId("send");
  const draft = page.locator("textarea");
  const queue = page.getByTestId("queued-message").filter({ visible: true });
  const chat = page.getByTestId("conversation");
  await expect(chat).toContainText("Send a follow-up prompt");
  await expect(stop).toBeVisible();
  await draft.fill("Later please");
  await expect(send).toHaveAccessibleName("Queue message");
  await expect(stop).toBeHidden();
  await send.click();
  await expect(queue).toHaveCount(1);
  await expect(queue).toContainText("Later please");
  await expect(stop).toBeVisible();
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await queue.getByText("Later please").click({ button: "right" });
  await page.getByTestId("queue-menu-copy").click();
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("Later please");
  await page.reload();
  await expect(queue).toHaveCount(1);
  await expect(queue).toContainText("Later please");
  await draft.fill("Now please");
  await chat.hover();
  await page.keyboard.down("ControlOrMeta");
  await expect(send).toHaveAccessibleName("Steer message");
  await page.keyboard.up("ControlOrMeta");
  await expect(send).toHaveAccessibleName("Queue message");
  await send.click({ modifiers: ["ControlOrMeta"] });
  await expect(chat).toContainText("Following the updated request: Now please");
  await expect(chat).toContainText("Later please");
  await expect(queue).toHaveCount(0);
  await expect(stop).toBeVisible();
  await stop.click();
  await expect(stop).toBeHidden();
  await expect(send).toHaveAccessibleName("Send");
  await markDone(page, prompt);
});

test("steering by default still allows individual queued messages with a modified send key", async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem("nsh:dev.s1code.app:prefs", JSON.stringify({ sendKey: "mod-enter" }));
  });
  const prompt = "Wait for the updated plan";
  await startScenario(page, "steer", prompt);
  const id = (name: string) => page.getByTestId(name);
  const draft = page.locator("textarea");
  const send = id("send");
  const queue = id("queued-message").filter({ visible: true });
  const chat = id("conversation");
  await expect(chat).toContainText("Send a follow-up prompt");
  await id("nav-settings").click();
  await id("settings-nav-chat").click();
  const row = id("setting-follow-up").filter({ visible: true }).last();
  await row.click();
  await id("setting-follow-up-steer").click();
  await expect(row).toContainText("Steer");
  await id("settings-back").click();
  await expect(id("stop")).toBeVisible();
  await draft.fill("Check this later");
  await expect(send).toHaveAccessibleName("Steer message");
  await page.keyboard.press("ControlOrMeta+Shift+Enter");
  await expect(queue).toContainText("Check this later");
  await expect(id("stop")).toBeVisible();
  await draft.fill("Check this last");
  await expect(send).toHaveAccessibleName("Steer message");
  await send.click({ modifiers: ["ControlOrMeta"] });
  await expect(queue).toHaveCount(2);
  const earlier = queue.filter({ hasText: "Check this later" });
  const later = queue.filter({ hasText: "Check this last" });
  await expect(earlier).toBeInViewport();
  await expect(later).toBeInViewport();
  await expect.poll(async () => (await earlier.boundingBox())?.y).toBeLessThan((await later.boundingBox())!.y);
  await draft.fill("Handle this first");
  await expect(send).toHaveAccessibleName("Steer message");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(chat).toContainText("Following the updated request: Handle this first");
  await expect(queue).toHaveCount(1);
  await expect(queue).toContainText("Check this last");
  await expect(chat).toContainText("Check this later");
  await id("stop").click();
  await expect(queue).toHaveCount(0);
  await expect(chat).toContainText("Stopped");
  await expect(chat).toContainText("Check this last");
  await expect(id("stop")).toBeVisible();
  await id("stop").click();
  await expect(id("stop")).toBeHidden();
  await markDone(page, prompt);
  await id("nav-settings").click();
  await id("settings-nav-chat").click();
  await row.click();
  await id("setting-follow-up-queue").click();
  await expect(row).toContainText("Queue");
});

test("a turn that was steered and compacted on the way folds into one line", async ({ page }) => {
  const prompt = "Check the whole workspace";
  const steer = "Also check the formatting";
  await startScenario(page, "steer-compact", prompt);
  const chat = page.getByTestId("conversation");
  const shown = (name: string | RegExp) => chat.getByTestId(name).filter({ visible: true });
  const compacted = chat.getByText("Compacted conversation", { exact: true }).filter({ visible: true });
  const command = (text: string) => shown(/^step-itm_/).filter({ hasText: text });
  await expect(chat).toContainText("Send a follow-up prompt");
  await expect(compacted).toHaveCount(1);
  await page.locator("textarea").fill(steer);
  await page.getByTestId("send").click({ modifiers: ["ControlOrMeta"] });
  await expect(chat).toContainText(`Following the updated request: ${steer}`);
  const worked = shown("worked");
  await expect(worked).toHaveCount(1);
  const folded = async () => {
    await expect(worked).toHaveAttribute("aria-expanded", "false");
    await expect(compacted).toHaveCount(0);
    for (const text of ["cargo test", "cargo clippy", "cargo fmt"]) await expect(command(text)).toHaveCount(0);
    await expect(shown(/^bubble-text-/)).toHaveText([prompt, steer]);
  };
  await folded();
  await worked.click();
  await expect(worked).toHaveCount(1);
  await expect(compacted).toHaveCount(1);
  for (const text of ["cargo test", "cargo clippy", "cargo fmt"]) await expect(command(text)).toHaveCount(1);
  await worked.click();
  await folded();
  await markDone(page, prompt);
});

test("a message written while a compact command runs can only be queued", async ({ page }) => {
  const held: (string | Buffer)[] = [];
  let stage: "open" | "armed" | "holding" = "open";
  const compacting = Promise.withResolvers<() => void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      if (stage === "holding") return void held.push(data);
      route.send(data);
      if (stage !== "armed" || !String(data).includes("context_compaction")) return;
      stage = "holding";
      compacting.resolve(() => {
        stage = "open";
        for (const frame of held) route.send(frame);
      });
    });
  });
  const prompt = "Fix the parser before compacting";
  await startScenario(page, "markdown", prompt);
  const chat = page.getByTestId("conversation");
  const draft = page.getByTestId("composer-input").locator("textarea");
  const send = page.getByTestId("send");
  await expect(chat.getByTestId("copy-answer").filter({ visible: true })).toHaveCount(1, { timeout: 20000 });
  stage = "armed";
  await draft.fill("/compact");
  await send.click();
  const resume = await compacting.promise;
  await expect(chat.getByTestId("compacting")).toBeVisible();
  await draft.fill("Now fix the tests");
  await expect(send).toHaveAccessibleName("Queue message");
  await page.keyboard.down("ControlOrMeta");
  await expect(send).toHaveAccessibleName("Queue message");
  await page.keyboard.up("ControlOrMeta");
  resume();
  await expect(send).toHaveAccessibleName("Send");
  await expect(chat.getByText("Compacted conversation", { exact: true }).filter({ visible: true })).toHaveCount(1);
  await draft.fill("");
  await markDone(page, prompt);
});

test("a removed queued bubble leaves at once and comes back only when the host refuses", async ({ page }) => {
  const removals: { id: string; forward: () => void; refuse: () => void }[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op !== "message.queue.update" || params.action !== "remove") return server.send(data);
      removals.push({
        id,
        forward: () => server.send(data),
        refuse: () => route.send(JSON.stringify({ id, ok: false, error: { code: "server_busy" } })),
      });
    });
  });
  const prompt = "Remove without waiting";
  await startScenario(page, "steer", prompt);
  const queue = page.getByTestId("queued-message").filter({ visible: true });
  await expect(page.getByTestId("conversation")).toContainText("Send a follow-up prompt");
  for (const text of ["Going away", "Staying here"]) {
    await page.getByTestId("composer-input").locator("textarea").fill(text);
    await expect(page.getByTestId("send")).toHaveAccessibleName("Queue message");
    await page.getByTestId("send").click();
    await expect(queue.filter({ hasText: text })).toHaveCount(1);
  }
  const remove = () => queue.filter({ hasText: "Going away" }).getByTestId("queue-remove").click();
  await remove();
  await expect(queue).toHaveText([/Staying here/]);
  expect(removals).toHaveLength(1);
  removals[0]!.refuse();
  await expect(queue).toHaveCount(2);
  const top = async (text: string) => (await queue.filter({ hasText: text }).boundingBox())!.y;
  await expect.poll(async () => await top("Going away") < await top("Staying here")).toBe(true);
  await remove();
  await expect(queue).toHaveText([/Staying here/]);
  await expect.poll(() => removals.length).toBe(2);
  removals[1]!.forward();
  await expect(page.getByTestId("notice-action")).toBeVisible();
  await page.reload();
  await expect(queue).toHaveText([/Staying here/]);
  await queue.getByTestId("queue-remove").click();
  await expect.poll(() => removals.length).toBe(3);
  removals[2]!.forward();
  await expect(page.getByTestId("notice-action")).toBeVisible();
  await page.getByTestId("stop").click();
  await expect(page.getByTestId("stop")).toBeHidden();
  await markDone(page, prompt);
});

test("a model change waits in the queue with its message and never stops the running turn", async ({ page }) => {
  const sent: { text: string; transition?: { selection: { model_id: string } } }[] = [];
  const changes: unknown[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { op, params } = JSON.parse(String(data));
      if (op === "message.dispatch") sent.push(params);
      if (op === "thread.update" && params.model_id) changes.push(params);
      server.send(data);
    });
  });
  const prompt = "Keep working after the switch";
  await startScenario(page, "steer", prompt);
  const chat = page.getByTestId("conversation");
  const picker = page.getByTestId("agent-menu");
  const send = page.getByTestId("send");
  const draft = page.getByTestId("composer-input").locator("textarea");
  const states = page.getByTestId("queue-state").filter({ visible: true });
  const handoffs = chat.getByTestId("model-handoff").filter({ visible: true });
  await expect(chat).toContainText("Send a follow-up prompt");
  const original = (await picker.innerText()).trim();
  await picker.click();
  await pickScenario(page, "attach", "agent-menu");
  const chosen = (await picker.innerText()).trim();
  expect(chosen).not.toBe(original);
  await draft.fill("Use this model");
  await expect(send).toHaveAccessibleName("Queue message");
  expect(changes).toEqual([]);
  expect(sent).toEqual([]);
  await page.keyboard.press("Enter");
  await expect(states).toHaveCount(1);
  await page.reload();
  await expect(states).toHaveCount(1);
  await expect(picker).toHaveText(chosen);
  await picker.click();
  await pickScenario(page, "steer", "agent-menu");
  await expect(picker).toHaveText(original);
  await draft.fill("Go back afterwards");
  await page.keyboard.press("Enter");
  await expect(states).toHaveCount(2);
  await expect(page.getByTestId("stop")).toBeVisible();
  await expect(handoffs).toHaveCount(0);
  await expect(chat).not.toContainText("Stopped");
  expect(sent.map((message) => message.transition?.selection.model_id)).toEqual(["attach", "steer"]);
  await page.getByTestId("stop").click();
  await expect(chat).toContainText("No attachments or file mentions.");
  await expect(states).toHaveCount(0);
  await expect(handoffs).toHaveCount(2);
  await expect(picker).toHaveText(original);
  expect(changes).toEqual([]);
  await handoffs.first().click();
  const details = chat.getByTestId("handoff-details").filter({ visible: true });
  await expect(details).toContainText(prompt);
  await expect(details).not.toContainText("Use this model");
  await handoffs.first().click();
  await expect(details).toHaveCount(0);
  await page.getByTestId("stop").click();
  await expect(page.getByTestId("stop")).toBeHidden();
  await markDone(page, prompt);
});

test("a steered model change joins the running turn", async ({ page }) => {
  const prompt = "Take the new model along";
  await startScenario(page, "steer", prompt);
  const chat = page.getByTestId("conversation");
  const send = page.getByTestId("send");
  await expect(chat).toContainText("Send a follow-up prompt");
  await page.getByTestId("agent-menu").click();
  await pickScenario(page, "attach", "agent-menu");
  const chosen = (await page.getByTestId("agent-menu").innerText()).trim();
  await page.getByTestId("composer-input").locator("textarea").fill("Continue with this");
  await send.click({ modifiers: ["ControlOrMeta"] });
  await expect(chat).toContainText("Following the updated request: Continue with this");
  await expect(chat.getByTestId("model-handoff").filter({ visible: true })).toHaveCount(1);
  await expect(page.getByTestId("queued-message").filter({ visible: true })).toHaveCount(0);
  await expect(page.getByTestId("agent-menu")).toHaveText(chosen);
  await expect(page.getByTestId("stop")).toBeVisible();
  await expect(chat).not.toContainText("Stopped");
  await page.getByTestId("stop").click();
  await expect(page.getByTestId("stop")).toBeHidden();
  await markDone(page, prompt);
});

test("a sidechat slash command opens the workbench without steering the running chat", async ({ page }) => {
  const prompt = "Keep the main conversation running";
  await startScenario(page, "steer", prompt);
  const editor = page.getByTestId("composer-input").locator("textarea");
  const chat = page.getByTestId("conversation");
  await expect(chat).toContainText("Send a follow-up prompt");
  await editor.fill("/sidechat");
  await page.keyboard.press("Enter");
  const side = page.getByTestId("workbench").getByTestId("side-chat");
  await expect(side).toBeVisible();
  await expect(side.getByTestId("side-chat-context")).toHaveText("Context from the main chat");
  await expect(chat).not.toContainText("/sidechat");
  await expect(page.getByTestId("stop")).toBeVisible();
  await page.getByTestId("close-workbench").click();
  await editor.fill("/btw Is this a side question?");
  await page.keyboard.press("Enter");
  await expect(side.getByTestId(/bubble-text-/).filter({ visible: true })).toHaveText("Is this a side question?");
  await expect(chat).not.toContainText("Is this a side question?");
  await expect(page.getByTestId("stop")).toBeVisible();
  await side.getByTestId("side-stop").click();
  await page.getByTestId("close-workbench").click();
  await page.getByTestId("stop").click();
  await expect(page.getByTestId("stop")).toBeHidden();
  await markDone(page, prompt);
});

test("a queued message keeps what is written in it when the one before it leaves", async ({ page }) => {
  const prompt = "Write in the second of two";
  await startScenario(page, "steer", prompt);
  const id = (name: string) => page.getByTestId(name);
  const queue = id("queued-message").filter({ visible: true });
  await expect(id("conversation")).toContainText("Send a follow-up prompt");
  for (const text of ["Goes first", "Comes second"]) {
    await id("composer-input").locator("textarea").fill(text);
    await expect(id("send")).toHaveAccessibleName("Queue message");
    await id("send").click();
    await expect(queue.filter({ hasText: text })).toHaveCount(1);
  }
  const second = queue.filter({ hasText: "Comes second" });
  await second.hover();
  await second.getByTestId("queue-edit").click();
  const written = queue.getByTestId("queue-input");
  await expect(written.locator("textarea")).toBeFocused();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText("Half written");
  const first = queue.filter({ hasText: "Goes first" });
  await first.hover();
  await first.getByTestId("queue-remove").click();
  await expect(first).toHaveCount(0);
  await expect(written).toHaveText("Half written");
  await queue.getByTestId("queue-save").click();
  await expect(queue).toContainText("Half written");
  await deleteThread(page, prompt);
});

test("editing, removing and inserting queued bubbles leaves the next draft alone", async ({ page }) => {
  const prompt = "Revise two queued prompts";
  await startScenario(page, "steer", prompt);
  const id = (name: string) => page.getByTestId(name);
  const chat = id("conversation");
  const editor = id("composer-input").locator("textarea");
  const queue = id("queued-message").filter({ visible: true });
  await expect(chat).toContainText("Send a follow-up prompt");
  for (const text of ["Keep this", "Remove this"]) {
    await editor.fill(text);
    const send = id("send");
    await expect(send).toHaveAccessibleName(/^(Queue|Steer) message$/);
    if (await send.getAttribute("aria-label") === "Steer message") await send.click({ modifiers: ["ControlOrMeta"] });
    else await send.click();
    await expect(queue.filter({ hasText: text })).toHaveCount(1);
  }
  await editor.fill("Unrelated draft");
  const bubble = (text: string) => queue.filter({ hasText: text });
  const top = async (text: string) => (await bubble(text).boundingBox())!.y;
  await bubble("Keep this").hover();
  await bubble("Keep this").getByTestId("queue-remove").click();
  await expect(bubble("Keep this")).toHaveCount(0);
  await id("notice-action").click();
  await expect(bubble("Keep this")).toHaveCount(1);
  await expect.poll(async () => await top("Keep this") < await top("Remove this")).toBe(true);
  await page.mouse.move(4, 4);
  const row = bubble("Keep this").getByTestId(/^queue-actions-/);
  await expect(row).toHaveCSS("opacity", "1");
  const spots = await Promise.all([
    row.getByText("queued", { exact: true }), row.getByTestId("queue-send"), row.getByTestId("queue-edit"), row.getByTestId("queue-remove"),
  ].map(async (part) => (await part.boundingBox())!.x));
  expect(spots).toEqual([...spots].sort((a, b) => a - b));
  await bubble("Remove this").hover();
  await bubble("Remove this").getByTestId("queue-remove").click();
  await expect(queue).toHaveCount(1);
  await queue.hover();
  await queue.getByTestId("queue-edit").click();
  const revising = queue.getByTestId("queue-input");
  await expect(revising).toContainText("Keep this");
  await expect(revising.locator("textarea")).toBeFocused();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText("Updated request");
  await expect(revising).toHaveText("Updated request");
  await queue.getByTestId("queue-save").click();
  await expect(queue).toContainText("Updated request");
  await queue.hover();
  await queue.getByTestId("queue-send").click();
  await expect(chat).toContainText("Following the updated request: Updated request");
  await expect(queue).toHaveCount(0);
  await expect(editor).toHaveValue("Unrelated draft");
  await expect(chat.getByText("Remove this").filter({ visible: true })).toHaveCount(0);
  await editor.fill("");
  await markDone(page, prompt);
});
