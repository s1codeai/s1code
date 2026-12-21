import { expect, test, type Locator, type Page } from "@playwright/test";
import { openSeededThread, seededThread } from "./checkout";
import { markDone, chooseScenario, deleteThread, pendingChats, pickScenario, startScenario } from "./scenarios";

type Frame = { id: string; op: string; params: Record<string, unknown> };
type Sent = { key: unknown; text: unknown; files: string[] };
type Wire = { forward: () => void; refuse: (code: string, params?: object) => void; drop: () => Promise<void> };

const pixel = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";

async function intercept(page: Page, handle: (frame: Frame, wire: Wire) => void) {
  const sent: Sent[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const frame: Frame = JSON.parse(String(data));
      if (frame.op === "message.dispatch" || frame.op === "message.send") {
        const { client_msg_id: key, text, attachments } = frame.params as { client_msg_id: string; text: string; attachments?: { name: string }[] };
        sent.push({ key, text, files: (attachments ?? []).map((file) => file.name) });
      }
      handle(frame, {
        forward: () => server.send(data),
        refuse: (code, params = {}) => route.send(JSON.stringify({ id: frame.id, ok: false, error: { code, params } })),
        drop: () => route.close(),
      });
    });
  });
  return sent;
}

function held() {
  const waiting: Wire[] = [];
  const arrivals: ((wire: Wire) => void)[] = [];
  return {
    add: (wire: Wire) => {
      const next = arrivals.shift();
      if (next) next(wire);
      else waiting.push(wire);
    },
    next: () => new Promise<Wire>((resolve) => {
      const wire = waiting.shift();
      if (wire) resolve(wire);
      else arrivals.push(resolve);
    }),
  };
}

async function paste(editor: Locator, name: string) {
  await editor.locator("textarea").evaluate((input, [file, encoded]) => {
    const data = new DataTransfer();
    const bytes = Uint8Array.from(atob(encoded), (char) => char.charCodeAt(0));
    data.items.add(new File([bytes], file, { type: "image/png" }));
    input.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, clipboardData: data }));
  }, [name, pixel]);
}

async function clear(page: Page, editor: Locator) {
  await editor.click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
}

const shown = (page: Page, name: string) => page.getByTestId("conversation").getByRole("img", { name }).filter({ visible: true });
const said = (page: Page, text: string) => page.getByTestId("conversation").getByTestId(/^bubble-text-/).filter({ hasText: text, visible: true });

test("a message sent during an upload leaves with its own image and the next one stays clean", async ({ page }) => {
  const uploads = held();
  const sent = await intercept(page, (frame, wire) => frame.op === "attachment.upload" ? uploads.add(wire) : wire.forward());
  const chat = "Two messages and one slow upload";
  await startScenario(page, "attach", chat);
  const editor = page.getByTestId("composer-input");
  const strip = page.getByTestId("composer-bar-attachments");
  await editor.click();
  await paste(editor, "first.png");
  await expect(strip.getByRole("img", { name: "first.png" })).toBeVisible();
  const first = await uploads.next();
  await page.keyboard.insertText("Read this screenshot");
  await page.getByTestId("send").click();
  await expect(shown(page, "first.png")).toHaveCount(1);
  await expect(said(page, "Read this screenshot")).toHaveCount(1);
  await expect(strip).toHaveCount(0);
  await editor.click();
  await page.keyboard.insertText("Then this one");
  await page.getByTestId("send").click();
  await expect(said(page, "Then this one")).toHaveCount(1);
  await editor.click();
  await page.keyboard.insertText("Still writing");
  await paste(editor, "third.png");
  await expect(strip.getByRole("img", { name: "third.png" })).toBeVisible();
  expect(sent).toEqual([]);
  first.forward();
  await expect.poll(() => sent.length).toBe(2);
  expect(sent[0]).toMatchObject({ text: expect.stringContaining("Read this screenshot"), files: ["first.png"] });
  expect(sent[1]).toMatchObject({ text: "Then this one", files: [] });
  await expect(editor).toContainText("Still writing");
  await expect(strip.getByRole("button", { name: /^Preview / })).toHaveCount(1);
  (await uploads.next()).forward();
  await expect(strip.getByRole("img", { name: "third.png" })).toBeVisible();
  await strip.getByRole("button", { name: "Remove third.png" }).click();
  await clear(page, editor);
  await markDone(page, chat);
});

test("a new chat keeps its image through a slow upload and never touches the next draft", async ({ page }) => {
  const uploads = held();
  const launches = held();
  const sent = await intercept(page, (frame, wire) => {
    if (frame.op === "attachment.upload") uploads.add(wire);
    else if (frame.op === "thread.launch") launches.add(wire);
    else wire.forward();
  });
  const original = await openSeededThread(page);
  await page.getByTestId("nav-new").click();
  await chooseScenario(page, "tools");
  const editor = page.getByTestId("new-input");
  await editor.click();
  await page.keyboard.insertText("Open the slow chat");
  await paste(editor, "slow.png");
  const slow = await uploads.next();
  await page.getByTestId("new-send").click();
  const early = page.getByTestId("launch-bubble");
  const chip = early.getByTestId("sent-attachment");
  await expect(chip).toHaveAccessibleName("Open slow.png");
  const line = await early.getByTestId("launch-bubble-text").boundingBox();
  const bounds = await chip.boundingBox();
  expect(Math.abs(bounds!.y + bounds!.height / 2 - line!.y - line!.height / 2)).toBeLessThanOrEqual(1);
  const promised = await early.innerText();
  (await launches.next()).forward();
  await expect(shown(page, "slow.png")).toHaveCount(1);
  await expect(said(page, "Open the slow chat").getByTestId("sent-attachment")).toHaveAccessibleName("Open slow.png");
  expect(await said(page, "Open the slow chat").innerText()).toBe(promised);
  expect(sent).toEqual([]);
  await page.getByTestId("nav-new").click();
  const strip = page.getByTestId("new-composer-bar-attachments");
  await expect(strip).toHaveCount(0);
  await expect(editor).not.toContainText("Open the slow chat");
  await editor.click();
  await page.keyboard.insertText("A different idea");
  await paste(editor, "idea.png");
  slow.forward();
  await expect.poll(() => sent.length).toBe(1);
  expect(sent[0]).toMatchObject({ text: expect.stringContaining("Open the slow chat"), files: ["slow.png"] });
  await expect(editor).toContainText("A different idea");
  await expect(strip.getByRole("button", { name: /^Preview / })).toHaveCount(1);
  await expect(strip.getByRole("img", { name: "idea.png" })).toBeVisible();
  (await uploads.next()).forward();
  await strip.getByRole("button", { name: "Remove idea.png" }).click();
  await clear(page, editor);
  await original.click();
  await expect(page.getByTestId("thread-title")).toHaveAccessibleName(seededThread);
  await markDone(page, "Generated Title");
});

test("the queued chip still opens its own image after a reload", async ({ page }) => {
  const title = "Inspect the queued screenshot";
  await startScenario(page, "steer", title);
  await expect(page.getByTestId("conversation")).toContainText("Send a follow-up prompt");
  const input = page.getByTestId("composer-input");
  await input.click();
  await page.keyboard.insertText("Check this ");
  await paste(input, "waiting.png");
  await expect(input).toContainText("waiting.png");
  await page.getByTestId("send").click();
  const queue = page.getByTestId("queued-message").filter({ visible: true });
  const chip = queue.getByTestId("sent-attachment");
  await expect(chip).toHaveAccessibleName("Open waiting.png");
  await page.reload();
  await expect(chip).toHaveAccessibleName("Open waiting.png");
  await queue.hover();
  await queue.getByTestId("queue-edit").click();
  const editor = queue.getByTestId("queue-input");
  const editing = editor.getByTestId("sent-attachment");
  await expect(editing).toBeVisible();
  await expect(editing).toHaveText("waiting.png");
  await expect(editing).toHaveAttribute("aria-label", "Open waiting.png");
  await page.keyboard.insertText("Please ");
  await expect(editor).toContainText("Please");
  await queue.getByTestId("queue-save").click();
  await expect(editor).toHaveCount(0);
  await expect(queue).toContainText("Please");
  await chip.click();
  await expect(page.getByTestId("result-subject").getByRole("img", { name: "waiting.png" })).toBeVisible();
  await page.getByTestId("dialog-close").click();
  await expect(page.getByTestId("result-subject")).toBeHidden();
  await queue.hover();
  await queue.getByTestId("queue-remove").click();
  await expect(queue).toHaveCount(0);
  await page.getByTestId("stop").click();
  await expect(page.getByTestId("stop")).toBeHidden();
  await markDone(page, title);
});

test("a failed upload keeps the message whole and a retry sends it once with the image", async ({ page }) => {
  const uploads = held();
  const sent = await intercept(page, (frame, wire) => frame.op === "attachment.upload" ? uploads.add(wire) : wire.forward());
  const title = "An upload that fails twice";
  await startScenario(page, "attach", title);
  try {
    const editor = page.getByTestId("composer-input");
    const strip = page.getByTestId("composer-bar-attachments");
    await editor.click();
    await paste(editor, "fragile.png");
    (await uploads.next()).refuse("attachment_rejected", { reason: "persist_failed" });
    await expect(strip.getByRole("button", { name: "Upload fragile.png again" })).toBeVisible();
    await page.keyboard.insertText("Do not lose the picture");
    await page.getByTestId("send").click();
    (await uploads.next()).refuse("attachment_rejected", { reason: "persist_failed" });
    const chat = page.getByTestId("conversation");
    await expect(chat.getByText("fragile.png could not be saved.", { exact: true }).filter({ visible: true })).toHaveCount(1);
    expect(sent).toEqual([]);
    await chat.getByRole("button", { name: "Return to draft" }).click();
    await expect(said(page, "Do not lose the picture")).toHaveCount(0);
    await expect(editor).toContainText("Do not lose the picture");
    await expect(strip.getByRole("img", { name: "fragile.png" })).toBeVisible();
    await page.getByTestId("send").click();
    (await uploads.next()).refuse("attachment_rejected", { reason: "persist_failed" });
    await chat.getByRole("button", { name: "Retry delivery" }).click();
    (await uploads.next()).forward();
    await expect.poll(() => sent.map(({ files }) => files)).toEqual([["fragile.png"]]);
    await expect(chat.getByRole("button", { name: "Retry delivery" })).toHaveCount(0);
    await expect(shown(page, "fragile.png")).toHaveCount(1);
  } finally {
    await markDone(page, title);
  }
});

test("the model is fixed at Send even if the picker changes during upload", async ({ page }) => {
  const uploads = held();
  const sent = await intercept(page, (frame, wire) => frame.op === "attachment.upload" ? uploads.add(wire) : wire.forward());
  const chat = "A model change during an upload";
  await startScenario(page, "attach", chat);
  const transcript = page.getByTestId("conversation");
  await expect(page.getByTestId("stop")).toHaveCount(0);
  const editor = page.getByTestId("composer-input");
  await editor.click();
  await paste(editor, "late.png");
  await page.keyboard.insertText("Read it with the other model");
  const late = await uploads.next();
  await page.getByTestId("send").click();
  await expect(said(page, "Read it with the other model")).toHaveCount(1);
  await page.getByTestId("agent-menu").click();
  await pickScenario(page, "markdown", "agent-menu");
  expect(sent).toEqual([]);
  late.forward();
  await expect(transcript).toContainText("late.png (image/png");
  await expect(transcript.getByTestId(/^delivery-/)).toHaveCount(0);
  expect(sent.map(({ files }) => files)).toEqual([["late.png"]]);
  await markDone(page, chat);
});

test("a dropped connection resumes the upload and delivers the waiting message by itself", async ({ page }) => {
  const uploads = held();
  const sent = await intercept(page, (frame, wire) => frame.op === "attachment.upload" ? uploads.add(wire) : wire.forward());
  const chat = "An upload across a reconnect";
  await startScenario(page, "attach", chat);
  const editor = page.getByTestId("composer-input");
  await editor.click();
  await paste(editor, "resume.png");
  await page.keyboard.insertText("Survive the reconnect");
  const cut = await uploads.next();
  await page.getByTestId("send").click();
  await expect(said(page, "Survive the reconnect")).toHaveCount(1);
  await cut.drop();
  (await uploads.next()).forward();
  await expect.poll(() => sent.map(({ files }) => files)).toEqual([["resume.png"]]);
  await expect(said(page, "Survive the reconnect")).toHaveCount(1);
  await markDone(page, chat);
});

test("a stored file that expired on the host is sent again under the same message", async ({ page }) => {
  let refused = false;
  const sent = await intercept(page, (frame, wire) => {
    if (frame.op === "message.dispatch" && !refused) {
      refused = true;
      wire.refuse("attachment_rejected", { reason: "unavailable" });
    } else wire.forward();
  });
  const chat = "A stored file that expired";
  await startScenario(page, "attach", chat);
  const editor = page.getByTestId("composer-input");
  await editor.click();
  await paste(editor, "expired.png");
  await page.keyboard.insertText("Use the fresh copy");
  await page.getByTestId("send").click();
  await expect.poll(() => sent.map(({ files }) => files)).toEqual([["expired.png"], ["expired.png"]]);
  expect(sent[0].key).toBeTruthy();
  expect(sent[1].key).toEqual(sent[0].key);
  await expect(said(page, "Use the fresh copy")).toHaveCount(1);
  await markDone(page, chat);
});

test("two new chats start in parallel and a refused one returns to the composer", async ({ page }) => {
  const launches = held();
  await intercept(page, (frame, wire) => frame.op === "thread.launch" ? launches.add(wire) : wire.forward());
  await openSeededThread(page);
  const start = async (text: string) => {
    await page.getByTestId("nav-new").click();
    await page.getByTestId("new-input").locator("textarea").fill(text);
    await page.getByTestId("new-send").click();
    await expect(page.getByTestId("launch-bubble")).toHaveText(text);
    return launches.next();
  };
  const first = await start("Parallel chat one");
  const second = await start("Parallel chat two");
  const rows = pendingChats(page);
  await expect(rows).toHaveCount(2);
  second.refuse("server_busy");
  await expect(page.getByTestId("new-launch-error")).toContainText("The host is busy");
  await expect(page.getByTestId("new-input")).toContainText("Parallel chat two");
  await expect(rows).toHaveCount(1);
  await page.getByTestId("new-launch-error").getByRole("button", { name: "Retry" }).click();
  await expect(rows).toHaveCount(2);
  (await launches.next()).forward();
  await expect(page.getByTestId("conversation")).toContainText("Parallel chat two");
  first.refuse("server_busy");
  await expect(rows).toHaveCount(1);
  await rows.click();
  await expect(page.getByTestId("new-input")).toContainText("Parallel chat one");
  await expect(page.getByTestId("new-launch-error")).toContainText("The host is busy");
  await clear(page, page.getByTestId("new-input"));
  await deleteThread(page, "Parallel chat two");
});

test("the side chat opens before the fork and keeps its own draft when the host replies", async ({ page }) => {
  const starts = held();
  const sent = await intercept(page, (frame, wire) => frame.op === "thread.launchSide" ? starts.add(wire) : wire.forward());
  const parent = "Write while starting a side chat";
  await startScenario(page, "attach", parent);
  await expect(page.getByTestId("conversation")).toContainText("No attachments or file mentions.");
  await page.getByTestId("composer-input").locator("textarea").fill("Main draft");
  await page.getByTestId("details-side").click();
  const fork = await starts.next();
  const input = page.getByTestId("side-composer-input");
  await expect(page.getByTestId("side-chat-context")).toBeVisible();
  await input.locator("textarea").fill("Side draft");
  await expect(input).toContainText("Side draft");
  await expect(page.getByTestId("side-send")).toBeDisabled();
  fork.forward();
  await expect(page.getByTestId("side-send")).toBeEnabled();
  await expect(input.locator("textarea")).toBeFocused();
  await expect(input).toContainText("Side draft");
  await expect(page.getByTestId("composer-input")).toContainText("Main draft");
  expect(sent).toEqual([]);
  await page.getByTestId("side-send").click();
  await expect(page.getByTestId("side-chat")).toContainText("No attachments or file mentions.");
  await markDone(page, parent);
});

test("a late side chat stays behind the selected tab and keeps the draft from a refused fork", async ({ page }) => {
  const starts = held();
  await intercept(page, (frame, wire) => frame.op === "thread.launchSide" ? starts.add(wire) : wire.forward());
  const parent = "Retry a slow side chat";
  await startScenario(page, "attach", parent);
  await expect(page.getByTestId("conversation")).toContainText("No attachments or file mentions.");
  const input = page.getByTestId("side-composer-input");
  await page.getByTestId("details-side").click();
  const refused = await starts.next();
  await input.locator("textarea").fill("Keep this unsent question");
  await expect(input).toContainText("Keep this unsent question");
  refused.refuse("server_busy");
  await expect(page.getByTestId("side-chat")).toHaveCount(0);
  await page.getByTestId("details-side").click();
  const retry = await starts.next();
  await expect(input).toContainText("Keep this unsent question");
  await page.getByTestId("workbench-add-trigger").click();
  await page.getByTestId("add-files").click();
  const files = page.getByTestId("tab-files");
  await expect(files).toHaveAttribute("aria-selected", "true");
  retry.forward();
  const side = page.getByTestId(/^tab-chat-thr_[0-9A-Z]+$/);
  await expect(side).toBeVisible();
  await expect(files).toHaveAttribute("aria-selected", "true");
  await side.click();
  await expect(input).toContainText("Keep this unsent question");
  await markDone(page, parent);
});

test("a side question leaves the composer at once, comes back when refused and takes its image along", async ({ page }) => {
  const starts = held();
  const sent = await intercept(page, (frame, wire) => frame.op === "thread.launchSide" ? starts.add(wire) : wire.forward());
  const parent = "Main chat with a side question";
  await startScenario(page, "attach", parent);
  const editor = page.getByTestId("composer-input");
  const strip = page.getByTestId("composer-bar-attachments");
  const question = "What is in this picture?";
  const ask = async () => {
    await editor.click();
    await page.keyboard.insertText(`/side ${question}`);
    await paste(editor, "detail.png");
    await expect(strip.getByRole("img", { name: "detail.png" })).toBeVisible();
    await page.getByTestId("send").click();
    const start = await starts.next();
    await expect(strip).toHaveCount(0);
    await expect(editor).not.toContainText(question);
    return start;
  };
  const busy = await ask();
  await expect(page.getByTestId("side-composer-input")).toBeVisible();
  await editor.click();
  await page.keyboard.insertText("A newer thought");
  busy.refuse("server_busy");
  await expect(page.getByTestId("side-chat")).toHaveCount(0);
  await expect(editor).toContainText(`/side ${question}`);
  await expect(editor).toContainText("A newer thought");
  await expect(strip.getByRole("img", { name: "detail.png" })).toBeVisible();
  await clear(page, editor);
  await expect(strip).toHaveCount(0);
  const accepted = await ask();
  await page.keyboard.insertText("Meanwhile in the main chat");
  accepted.forward();
  const side = page.getByTestId("side-chat");
  await expect(side.getByTestId(/bubble-text-/)).toContainText(question);
  await expect(side.getByRole("img", { name: "detail.png" }).filter({ visible: true })).toHaveCount(1);
  await expect.poll(() => sent).toEqual([{ key: expect.any(String), text: expect.stringContaining(question), files: ["detail.png"] }]);
  expect(sent[0].text).not.toContain("/side");
  await expect(editor).toContainText("Meanwhile in the main chat");
  await clear(page, editor);
  await markDone(page, parent);
});

test("closing a new side chat does not wait for host cleanup", async ({ page }) => {
  const cleanup = held();
  await intercept(page, (frame, wire) => frame.op === "thread.discardUnusedSide" ? cleanup.add(wire) : wire.forward());
  await openSeededThread(page);
  await page.getByTestId("toggle-workbench").click();
  await page.getByTestId("launch-side").click();
  const tab = page.getByTestId(/^tab-chat-thr_[0-9A-Z]+$/);
  await tab.hover();
  await page.getByTestId(/^tab-chat-thr_.*-close$/).click();
  const request = await cleanup.next();
  await expect(page.getByTestId("side-chat")).toHaveCount(0);
  await expect(page.getByTestId("workbench")).toHaveCount(0);
  request.forward();
});

test("closing a side chat before the host confirms its first message keeps the chat", async ({ page }) => {
  const messages = held();
  const removed: unknown[] = [];
  await intercept(page, (frame, wire) => {
    if (frame.op === "thread.delete" || frame.op === "thread.discardUnusedSide") removed.push(frame.params);
    if (frame.op === "message.dispatch") messages.add(wire);
    else wire.forward();
  });
  const parent = "Main chat with a short visit";
  await startScenario(page, "attach", parent);
  const question = "Remember this question";
  await page.getByTestId("composer-input").locator("textarea").fill(`/side ${question}`);
  await page.getByTestId("send").click();
  const first = await messages.next();
  const side = page.getByTestId("side-chat");
  await expect(side.getByTestId(/bubble-text-/)).toHaveText(question);
  const tab = page.getByTestId("workbench").getByTestId(/^tab-chat-/);
  await tab.first().hover();
  await page.getByTestId(/^tab-chat-.*-close$/).click();
  await expect(side).toHaveCount(0);
  first.forward();
  await page.getByTestId("details-side").click();
  await expect(side.getByTestId(/bubble-text-/)).toHaveText(question);
  expect(removed).toEqual([]);
  await markDone(page, parent);
});

test("a follow-up written during launch keeps its own upload and leaves the later draft intact", async ({ page }) => {
  const starts = held();
  const uploads = held();
  const sent = await intercept(page, ({ op }, wire) => {
    if (op === "thread.launch") starts.add(wire);
    else if (op === "attachment.upload") uploads.add(wire);
    else wire.forward();
  });
  await openSeededThread(page);
  await page.getByTestId("nav-new").click();
  await chooseScenario(page, "attach");
  const title = "Keep each attachment in its place";
  await page.getByTestId("new-input").locator("textarea").fill(title);
  await page.getByTestId("new-send").click();
  const start = await starts.next();
  const editor = page.getByTestId("launch-input");
  await editor.click();
  await paste(editor, "follow.png");
  const upload = await uploads.next();
  await expect(page.getByTestId("launch-composer-bar-attachments").getByRole("img", { name: "follow.png" })).toBeVisible();
  await page.keyboard.insertText("Then read this");
  await page.getByTestId("launch-send").click();
  await expect(page.getByTestId("launch-followup-attachments")).toBeVisible();
  await editor.locator("textarea").fill("Still writing");
  start.forward();
  await expect(shown(page, "follow.png")).toHaveCount(1);
  await expect(page.getByTestId("composer-input")).toContainText("Still writing");
  expect(sent).toEqual([]);
  upload.forward();
  await expect(page.getByTestId("conversation")).toContainText("follow.png");
  await expect(page.getByTestId(/^bubble-local/)).toHaveCount(0);
  expect(sent.map((entry) => entry.files)).toEqual([["follow.png"]]);
  await expect(page.getByTestId("composer-input")).toContainText("Still writing");
  await deleteThread(page, title);
});

test("files picked during launch follow the draft when the thread opens before the file dialog closes", async ({ page }) => {
  const starts = held();
  await intercept(page, ({ op }, wire) => op === "thread.launch" ? starts.add(wire) : wire.forward());
  await openSeededThread(page);
  await page.getByTestId("nav-new").click();
  await chooseScenario(page, "attach");
  const title = "Pick a file while waiting for this chat";
  await page.getByTestId("new-input").locator("textarea").fill(title);
  await page.getByTestId("new-send").click();
  const start = await starts.next();
  await page.getByTestId("launch-input").locator("textarea").fill("Describe this");
  await page.getByTestId("launch-plus-menu").click();
  const picking = page.waitForEvent("filechooser");
  await page.getByText("Add images", { exact: true }).click();
  const chooser = await picking;
  start.forward();
  await expect(page.getByTestId("composer-input")).toContainText("Describe this");
  await chooser.setFiles({ name: "from-dialog.png", mimeType: "image/png", buffer: Buffer.from(pixel, "base64") });
  const strip = page.getByTestId("composer-bar-attachments");
  await expect(strip.getByRole("img", { name: "from-dialog.png" })).toBeVisible();
  await page.getByTestId("send").click();
  await expect(shown(page, "from-dialog.png")).toHaveCount(1);
  await expect(page.getByTestId("conversation")).toContainText("from-dialog.png (image/png");
  await deleteThread(page, title);
});
