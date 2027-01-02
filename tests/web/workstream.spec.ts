import { expect, test, type Locator } from "@playwright/test";
import { afterFirstRun } from "./checkout";
import { call } from "./daemon";
import { holdRequests, savedInBrowser } from "./held";
import { askCard, askLine, createProject, inFeed, messages, removeProjects, tab, threadsOf, toolsOf } from "./projects";
import { pickScenario } from "./scenarios";

test.beforeEach(({ page }) => afterFirstRun(page));

test.afterEach(({ baseURL }) => removeProjects(baseURL!));

test("news of a project counts until its feed is read, and a thumb given elsewhere shows in it", async ({ page, baseURL }) => {
  await page.setViewportSize({ width: 1200, height: 1500 });
  const project = await createProject(page, baseURL!, "Performance", "Open in under a second");
  await expect(inFeed(page, "Opening the app now takes 250 ms")).toBeVisible();
  await expect(inFeed(page, "should it go?")).toHaveCount(0);
  await tab(page, "chats");
  const question = askCard(page, /Which parser cases should we investigate\?|What else should the tests cover\?/);
  await question.getByTestId("ask-option").filter({ hasText: "Unicode" }).click();
  await question.getByTestId("question-submit").click();
  await question.getByTestId("ask-write").click();
  await page.getByTestId("composer-input").locator("textarea").fill("Empty files");
  await page.keyboard.press("Enter");
  await expect(askLine(page, "Which parser cases should we investigate?")).toContainText("Unicode · Empty files");

  const unread = async () => (await threadsOf(baseURL!)).find((thread) => thread.thread_id === project)?.workstream?.unread ?? 0;
  await expect.poll(unread, { timeout: 15000 }).toBeGreaterThan(0);
  await tab(page, "feed");
  await expect.poll(unread).toBe(0);
  const post_id = (await inFeed(page, "Opening the app now takes 250 ms").getAttribute("data-testid"))!.replace("feed-post-", "");
  expect((await call(baseURL!, "workstream.post.edit", { thread_id: project, post_id, limit: 20, edit: { action: "vote", vote: "up" } })).ok).toBe(true);
  await expect(page.getByTestId(/^feed-lesson-/)).toContainText("Noted: ");
  await expect(page.getByTestId("feed-seen")).toBeVisible();
});

test("a thumb on a post teaches the project one line that can be forgotten", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Taste", "Open in under a second");
  const post = inFeed(page, "Opening the app now takes 250 ms");
  await post.getByTestId(/^feed-vote-up-/).click();
  await expect(post.getByTestId(/^feed-vote-up-/)).toHaveAccessibleName("Marked useful. Press to undo");
  const lesson = post.getByTestId(/^feed-lesson-/);
  await expect(lesson).toContainText("Noted: ");
  const learned = ((await lesson.textContent()) ?? "").replace("Noted: ", "");
  await lesson.click();
  const line = page.getByTestId("memory-line").filter({ hasText: learned });
  await expect(line).toContainText("from 1 post");
  await line.getByTestId("memory-forget").click();
  await expect(line).toHaveCount(0);
  await page.getByTestId("project-viewer-close").click();
  await expect(post).toBeVisible();

  await post.getByTestId(/-more$/).click();
  await page.getByTestId("feed-menu-remove").click();
  await expect(page.getByTestId("confirm-dialog")).toContainText("deleted for good");
  await expect(post).toBeVisible();
  await page.getByTestId("confirm-accept").click();
  await expect(post).toHaveCount(0);
});

test("a project shows the pages it saved before the daemon answers", async ({ page, baseURL }) => {
  const daemon = await holdRequests(page);
  const text = "Opening the app now takes 250 ms";
  await createProject(page, baseURL!, "Kept pages", "Open in under a second");
  await expect(inFeed(page, text)).toBeVisible();
  for (const saved of [`"kind":"update","title":"${text}`, '"path":"Startup time.html","mime_type"']) {
    await expect.poll(() => savedInBrowser(page, saved), { timeout: 15000 }).toBe(true);
  }
  daemon.hold("workstream.feed", "workstream.contents");
  await page.reload();
  await page.getByTestId("sidebar").getByRole("button", { name: "Kept pages", exact: true }).click();
  await tab(page, "feed");
  await expect(inFeed(page, text)).toBeVisible();
  await tab(page, "files");
  await expect(page.getByTestId("project-page-open-Startup time.html")).toBeVisible();
  await expect(page.getByTestId("workstream-loading")).toHaveCount(0);
  daemon.release("workstream.feed", "workstream.contents");
  await expect(page.getByTestId("project-page-open-Startup time.html")).toBeVisible();
});

test("a page of a project opens over the window and closes on its own", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Release", "Smaller installer");
  await tab(page, "files");
  await page.getByTestId("project-page-open-Startup time.html").click();
  const viewer = page.getByTestId("project-viewer");
  await expect(viewer.frameLocator("iframe").getByText("Read the settings")).toBeVisible();
  await viewer.getByTestId("project-viewer-pin").click();
  await expect(viewer.getByTestId("project-viewer-pin")).toHaveAccessibleName("Unpin");
  await page.keyboard.press("Escape");
  await expect(viewer).toHaveCount(0);
  await expect(page.getByTestId("project-files")).toBeVisible();

  await page.getByTestId("project-files-add").click();
  await page.getByTestId("project-files-folder").click();
  await page.getByTestId("project-folder-name").locator("input").fill("Data");
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("project-file-Data")).toBeVisible();
  await page.getByTestId("project-files-find").click();
  await page.getByTestId("project-files-search").locator("textarea").fill("startup");
  await expect(page.getByTestId("project-file-Startup time.html")).toBeVisible();
  await expect(page.getByTestId("project-file-Data")).toHaveCount(0);
});

test("the chats of a project open, answer and go in its own tab", async ({ page, baseURL }) => {
  const project = await createProject(page, baseURL!, "Startup", "Open in under a second");
  await tab(page, "chats");
  const chats = page.getByTestId("project-tasks").getByTestId(/^project-chat-thr_/);
  await expect(chats).toHaveCount(5);
  await chats.filter({ hasText: "Check the long tables" }).click();
  await expect(page.getByTestId("project-viewer-title")).toHaveText("Check the long tables");
  await expect(page.getByTestId("workstream-pill")).toHaveAccessibleName("Startup");
  await expect(page.getByTestId("project-chat").locator("textarea")).toHaveCount(0);
  const answer = page.getByTestId("project-chat-answer");
  await answer.click();
  await askCard(page, "echo fake-inbox").getByTestId("approval-once").click();
  await expect(answer).toHaveCount(0);

  await expect(page.getByTestId("project-viewer")).toHaveCount(0);
  const tidy = page.getByTestId(/^project-chat-thr_/).filter({ hasText: "Tidy the build output" });
  await expect(tidy).toContainText("The build folder went from 1.9 GB to 640 MB");
  await tidy.hover();
  await tidy.getByTestId(/^project-chat-done-/).click();
  await expect(chats.last()).toContainText("Tidy the build output");
  await tidy.click({ button: "right" });
  await expect(page.getByTestId("thread-menu-archive")).toContainText("Put back");
  await page.getByTestId("thread-menu-delete").click();
  await expect(page.getByTestId("confirm-dialog")).toContainText("The chat and its posts are deleted.");
  await page.getByTestId("confirm-accept").click();
  await expect(tidy).toHaveCount(0);

  await page.getByTestId("workstream-pill").click({ button: "right" });
  await page.getByTestId("thread-menu-delete").click();
  await expect(page.getByTestId("confirm-dialog")).toContainText("Its history, 4 chats, posts, files and memory are deleted for good.");
  await page.getByTestId("confirm-accept").click();
  await expect.poll(async () => (await threadsOf(baseURL!)).filter((thread) => thread.thread_id === project || thread.parent_thread_id === project)).toEqual([]);
  await expect(page.getByTestId("workstream-pill")).toHaveCount(0);
});

test("an open menu and a half-typed name outlast changes to the project", async ({ page, baseURL }) => {
  const project = await createProject(page, baseURL!, "Steady", "Open in under a second");
  const id = (key: string) => page.getByTestId(key);
  const update = async (thread_id: string, change: object) => expect((await call(baseURL!, "thread.update", { thread_id, ...change })).ok).toBe(true);
  const rename = async (title: string) => {
    await update(project, { title });
    await expect(id("workstream-pill")).toHaveAccessibleName(title);
  };
  const keepsTyping = async (field: string, change: () => Promise<void>) => {
    const input = id(field).locator("input");
    await input.fill("Half typed");
    await change();
    await expect(input).toHaveValue("Half typed");
    await expect(input).toBeFocused();
    await input.press("Enter");
    await expect(input).toHaveCount(0);
  };
  await tab(page, "chats");
  const chat = id("project-tasks").getByTestId(/^project-chat-thr_/).filter({ hasText: "Check the long tables" });
  const thread_id = ((await chat.getAttribute("data-testid")) ?? "").replace("project-chat-", "");
  await chat.click({ button: "right" });
  await expect(id("thread-menu-delete")).toBeVisible();
  await rename("Steadier");
  await expect(id("thread-menu-delete")).toBeVisible();
  await id("thread-menu-rename").click();
  await keepsTyping("project-chat-name", async () => {
    await update(thread_id, { pinned: true });
    await rename("Steadiest");
  });
  await expect(id(`project-chat-${thread_id}`)).toContainText("Half typed");

  await tab(page, "files");
  await id("project-files-add").click();
  await id("project-files-folder").click();
  await id("project-folder-name").locator("input").press("Enter");
  await id("project-file-New folder").click({ button: "right" });
  await id("project-file-rename").click();
  await keepsTyping("project-file-name", () => rename("Steady again"));
  await expect(id("project-file-Half typed")).toBeVisible();
});

test("what the panel shows is talked about in the project chat", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Talk", "Open in under a second");
  const input = page.getByTestId("composer-input");
  const post = inFeed(page, "Opening the app now takes 250 ms");
  await post.getByTestId(/^feed-talk-/).click();
  await expect(input).toContainText("Opening the app now");
  await expect(page.getByTestId("project-pane").locator("textarea")).toHaveCount(0);
  await page.keyboard.type("Measure it on an older laptop too");
  await page.keyboard.press("Enter");
  const sent = page.getByTestId("conversation").getByRole("link", { name: /^Opening the app now/ });
  await expect(sent).toBeVisible();
  await expect(page.getByTestId("conversation")).toContainText("Done, the way you asked.");

  await tab(page, "files");
  await expect(post).toBeHidden();
  await sent.click();
  await expect(post).toBeInViewport();

  await tab(page, "chats");
  await page.getByTestId("project-tasks").getByTestId(/^project-chat-thr_/).filter({ hasText: "Tidy the build output" }).click();
  await page.getByTestId("project-chat-talk").click();
  await expect(input).toContainText("Tidy the build output");
});

test("the plus of a project opens the list its slash opens", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Menu", "Open in under a second");
  const input = page.getByTestId("composer-input");
  const list = page.getByTestId("mention-list");
  const plus = page.getByTestId("plus-menu");
  await plus.click();
  await expect(list.getByTestId("mention-part:post")).toBeVisible();
  await plus.click();
  await expect(list).toHaveCount(0);
  await expect(input).not.toContainText("/");

  await plus.click();
  await list.getByTestId("mention-part:memory").click();
  await expect(list.getByTestId("mention-memory:Ask before deleting anything")).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(input).toContainText("Remember:");
  await page.keyboard.type("we ship on Tuesdays ");
  await page.keyboard.type("/watch");
  await list.getByTestId("mention-part:watch").click();
  await list.getByTestId(/^mention-watch:/).filter({ hasText: "Daily summary" }).click();
  await expect(input).toContainText("Daily summary");
  await page.keyboard.type("@measure");
  await list.getByTestId(/^mention-routine:/).click();
  await expect(input).toContainText("Measure startup");
  await page.keyboard.type("@");
  await expect(list.getByTestId(/^mention-chat:/).first()).toBeVisible();
  await expect(list.getByTestId("mention-shelf:Startup time.html")).toBeVisible();
});

test("the feed scrolls under the tabs and goes back to its top with a press on its tab", async ({ page, baseURL }) => {
  await page.setViewportSize({ width: 1280, height: 420 });
  await createProject(page, baseURL!, "Scroll", "Open in under a second");
  await expect(inFeed(page, "Opening the app now takes 250 ms")).toBeVisible();
  const first = page.getByTestId(/^feed-ask-pst_/);
  const fade = page.getByTestId("project-feed").getByTestId("pane-fade");
  await expect(askCard(page, "echo fake-inbox")).toBeVisible();
  await expect(fade).toHaveCSS("opacity", "0");
  await page.getByTestId("project-feed").hover();
  await page.mouse.wheel(0, 320);
  await expect(first).not.toBeInViewport();
  await expect(fade).toHaveCSS("opacity", "1");
  await expect(async () => {
    await askCard(page, "echo fake-inbox").getByTestId("approval-once").click({ timeout: 1000 }).catch(() => undefined);
    await expect(askLine(page, "echo fake-inbox")).toBeVisible({ timeout: 2000 });
  }).toPass();
  await expect(first).not.toBeInViewport();
  await expect(fade).toHaveCSS("opacity", "1");
  await expect(page.getByTestId("project-tab-feed")).toBeInViewport();
  await tab(page, "feed");
  await expect(first).toBeInViewport();
  await expect(fade).toHaveCSS("opacity", "0");
});

test("the project chat keeps to messages and hangs its chats under them", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Speed", "Open in under a second");
  const sent = page.getByTestId("sent-chats").first();
  const chat = (title: string) => sent.getByTestId(/^sent-thr_/).filter({ hasText: title });
  await expect(sent.getByTestId(/^sent-thr_/)).toHaveCount(5);
  await expect(chat("Write the release note")).toBeVisible();
  const said = messages(page);
  const opening = said.filter({ hasText: "Four chats are working on it." });
  await expect(opening).toBeVisible();
  await expect(page.getByTestId("worked")).toHaveCount(0);

  const result = said.filter({ hasText: "The build folder went from 1.9 GB to 640 MB" });
  const source = result.getByRole("link", { name: "Tidy the build output" });
  await expect(source).toBeVisible({ timeout: 20000 });

  const tools = await toolsOf(opening);
  await expect(tools).toHaveCSS("opacity", "0");
  await opening.hover();
  await expect(tools).toHaveCSS("opacity", "1");
  const toggle = tools.getByTestId("said-steps");
  const top = async () => (await toggle.boundingBox())!.y;
  const closed = await top();
  await toggle.click();
  const steps = page.getByRole("button", { name: /^Posted a project update/ });
  await expect(steps.first()).toBeVisible();
  await expect.poll(top).toBeCloseTo(closed, 0);
  await toggle.click();
  await expect(toggle).toHaveAccessibleName("Show steps");
  await expect(steps).toHaveCount(0);

  await source.click();
  await expect(page.getByTestId("project-viewer-title")).toHaveText("Tidy the build output");
  await page.getByTestId("project-viewer-close").click();

  await chat("Write the release note").click();
  await expect(page.getByTestId("side-queue-state")).toHaveText("After Compare startup time");
  await page.getByTestId("side-queue-start").click();
  await expect(said.filter({ hasText: "The release note is ready" })).toBeVisible();
});

test("what a project says between its steps stays among the steps, while it works and after it", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Startup", "Find the slow start", "notes");
  const note = page.getByTestId("conversation").getByText("The cold one reads the index twice.").filter({ visible: true });
  const said = messages(page);
  await expect(askCard(page, "cargo bench startup")).toBeVisible();
  await expect(said).toHaveCount(2);
  const first = said.filter({ hasText: "I will compare the two ways the app starts." });
  await expect(first).toBeVisible();
  await expect(said.filter({ hasText: "That came in with the last change." })).toBeVisible();
  await expect(page.getByTestId("status").filter({ visible: true })).toHaveCount(0);
  const opening = await first.elementHandle();

  await page.getByTestId("approval-once").click();
  await expect(said).toHaveCount(3);
  const answer = said.filter({ hasText: "The cold start takes 1,120 ms" });
  await expect(answer).toBeVisible();
  await expect(note).toHaveCount(0);
  await expect.poll(() => opening?.evaluate((element) => element.isConnected)).toBe(true);

  const tools = await toolsOf(answer);
  await answer.hover();
  await tools.getByTestId("said-steps").click();
  await expect(note).toBeVisible();
  await expect(said).toHaveCount(3);
  await tools.getByTestId("said-steps").click();
  await expect(note).toHaveCount(0);

  await page.getByTestId("project-side-close").click();
  await page.setViewportSize({ width: 390, height: 800 });
  await answer.hover();
  await tools.getByTestId("said-steps").click();
  await expect(note).toBeVisible();
});

test("the buttons of a message stay beside its box at every width and in view while it is long", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Boxes", "Find the slow start", "notes");
  await page.getByTestId("approval-once").click();
  const answer = messages(page).filter({ hasText: "The cold start takes 1,120 ms" });
  await expect(answer).toBeVisible();
  await page.getByTestId("project-side-close").click();
  const box = async (target: Locator) => (await target.boundingBox())!;
  const tools = await toolsOf(answer);
  const own = page.getByTestId(/^bubble-itm_/).filter({ visible: true }).first();
  const ownTools = page.getByTestId(/^bubble-actions-/).filter({ visible: true }).first();
  for (const width of [1200, 700, 360]) {
    await page.setViewportSize({ width, height: 800 });
    for (const [message, buttons, side] of [[answer.getByTestId(/^box-/), tools, 1], [own, ownTools, -1]] as const) {
      await message.hover();
      await expect(buttons).toHaveCSS("opacity", "1");
      const [frame, controls] = [await box(message), await box(buttons.getByRole("button").first())];
      const last = await box(buttons.getByRole("button").last());
      expect(frame.width).toBeLessThanOrEqual(560);
      expect(side > 0 ? controls.x - frame.x - frame.width : frame.x - last.x - last.width).toBeCloseTo(6, 0);
      expect(controls.y + controls.height).toBeCloseTo(frame.y + frame.height - 8, 0);
      expect(Math.min(controls.x, frame.x)).toBeGreaterThanOrEqual(0);
      expect(Math.max(last.x + last.width, frame.x + frame.width)).toBeLessThanOrEqual(width);
    }
  }
});

test("a message that waits goes back into the message box with its words", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Recall", "Wait for me", "steer");
  await expect(page.getByTestId("status").filter({ visible: true })).toBeVisible();
  const input = page.getByTestId("composer-input");
  await input.locator("textarea").fill("Use the warm path");
  await page.getByTestId("send").click();
  await expect(page.getByTestId("queued-message")).toContainText("Use the warm path");
  await input.locator("textarea").fill("And measure it");
  await page.getByTestId("queue-recall").click();
  await expect(page.getByTestId("queued-message").filter({ visible: true })).toHaveCount(0);
  await expect(input.locator("textarea")).toBeFocused();
  await page.keyboard.type(" first");
  await expect(input).toContainText(/And measure it[\s\u200b]+Use the warm path first/);
});

test("the name of a project is all its top shows, and a press opens its side", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Plain", "Open in under a second");
  const pill = page.getByTestId("workstream-pill");
  const arrow = page.getByTestId("workstream-pill-arrow");
  const name = pill.getByTestId("thread-title");
  await expect(page.getByTestId("thread-env")).toHaveCount(0);
  await page.mouse.move(4, 4);
  await expect(arrow).toHaveCSS("opacity", "0");
  const rest = await name.boundingBox();
  await pill.hover();
  await expect(arrow).toHaveCSS("opacity", "1");
  await expect.poll(() => name.boundingBox()).toEqual(rest);
  await pill.click();
  await expect(page.getByTestId("project-pane")).toHaveCount(0);
  await pill.click();
  await expect(page.getByTestId("project-pane")).toBeVisible();
  await expect(page.getByTestId("background-work")).toHaveCount(0);
});

test("one line says what a project does, and the reply takes its place", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Line", "Wait for me", "steer");
  const said = messages(page);
  const status = page.getByTestId("status").filter({ visible: true });
  await expect(status).toHaveAccessibleName("Thinking");
  const box = async (target: Locator) => (await target.boundingBox())!;
  const text = await box(page.getByTestId(/^box-itm_/).filter({ visible: true }));
  const line = await box(status);
  expect(line.y - text.y - text.height).toBeCloseTo(12, 0);
  expect(line.x).toBeCloseTo(text.x, 0);

  await page.getByTestId("composer-input").locator("textarea").fill("Use the warm path");
  await page.getByTestId("send").click();
  await page.getByTestId("queue-send").click();
  await expect(said.filter({ hasText: "Following the updated request: Use the warm path" })).toBeVisible();
  await expect(status).toHaveCount(0);
});

test("files, posts and routines of a project offer their list on a right click", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Lists", "Open in under a second");
  const names = async () => {
    const menu = page.getByRole("menu");
    await expect(menu).toHaveCount(1);
    const found = await menu.getByRole("menuitem").evaluateAll((rows) => rows.map((row) => row.getAttribute("aria-label")));
    await page.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
    return found;
  };
  const post = inFeed(page, "Opening the app now takes 250 ms");
  await post.getByTestId(/-title$/).click({ button: "right" });
  const said = await names();
  expect(said).toContain("Copy text");
  await post.getByTestId(/^feed-post-pst_.*-more$/).click();
  await expect.poll(names).toEqual(said);

  await tab(page, "files");
  const file = page.getByTestId("project-page-open-Startup time.html");
  await file.click({ button: "right" });
  const asked = await names();
  expect(asked).toEqual(["Pin", "Rename", "Show in File Manager", "Add to chat", "Download", "Delete…"]);
  await file.hover();
  await page.getByTestId("project-file-more-Startup time.html").click();
  await expect.poll(names).toEqual(asked);

  await page.getByTestId("workstream-pill").click({ button: "right" });
  await page.getByTestId("workstream-menu-settings").click();
  await page.getByTestId("project-settings-routines").click();
  const routine = page.getByTestId("project-routines").getByTestId(/^routine-rtn_/).filter({ hasText: "Measure startup" });
  await routine.click({ button: "right" });
  await page.getByTestId("routine-rename").click();
  const name = page.getByTestId("routine-name-input").locator("input");
  await name.fill("Measure every morning");
  await name.press("Enter");
  await expect(page.getByTestId("project-routines")).toContainText("Measure every morning");
});

test("what a project watches, its instructions and memory are kept", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Upkeep", "Keep the numbers honest");
  const settings = async (name: string) => {
    await page.getByTestId("workstream-pill").click({ button: "right" });
    await page.getByTestId("workstream-menu-settings").click();
    await page.getByTestId(`project-settings-${name}`).click();
  };
  await settings("routines");
  const own = page.getByTestId("project-routines");
  const daily = own.getByRole("switch", { name: "Daily summary" });
  await daily.click();
  await expect(daily).not.toBeChecked();
  await own.getByTestId(/^routine-rtn_/).filter({ hasText: "Measure startup" }).click();
  await expect(page.getByTestId("project-settings")).toHaveCount(0);
  await page.getByTestId("routine-enabled").click();
  await page.getByTestId("routine-repeat").click();
  await page.getByTestId("routine-repeat-workdays").click();
  await page.getByTestId("project-viewer-close").click();
  await settings("routines");
  await expect(own).toContainText("Weekdays · 09:00 · Off");
  await expect(daily).not.toBeChecked();

  await page.getByTestId("project-settings-brief").click();
  const brief = page.getByTestId("project-brief").locator("textarea");
  await expect(brief).toHaveValue("");
  await brief.fill("Measure ten times before and after.");
  await page.getByTestId("project-settings-memory").click();
  await page.getByTestId("project-remember").locator("textarea").fill("We ship on Tuesdays");
  await page.getByTestId("project-remember-send").click();
  const note = page.getByTestId(/^project-note-\d+$/).filter({ hasText: "We ship on Tuesdays" });
  await expect(note).toBeVisible();
  await note.getByRole("button", { name: "Undo" }).click();
  await expect(note).toHaveCount(0);
  await page.getByTestId("project-settings-brief").click();
  await expect(brief).toHaveValue("Measure ten times before and after.");
});

test("projects move between their workspace and a section of their own", async ({ page, baseURL }) => {
  const project = await createProject(page, baseURL!, "Docs");
  const row = page.getByTestId(`thread-${project}`);
  await expect(page.getByTestId("feed-empty")).toBeVisible();
  await expect(page.getByTestId("projects-section")).toHaveCount(0);
  await expect(row).toBeVisible();
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("setting-projects-in").click();
  await page.getByTestId("setting-projects-in-section").click();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("projects-section").getByTestId(`thread-${project}`)).toBeVisible();
  await expect(row).toHaveCount(1);
  await row.click({ button: "right" });
  await page.getByTestId("workstream-menu-look").click();
  await page.getByTestId("look-icon-book").click();
  await page.getByTestId("look-color-green").click();
  await expect.poll(async () => {
    const stream = (await threadsOf(baseURL!)).find((thread) => thread.thread_id === project)?.workstream;
    return [stream?.icon, stream?.color];
  }).toEqual(["book", "green"]);
});

test("a project keeps its own model for a kind of work and goes back to the default", async ({ page, baseURL }) => {
  const project = await createProject(page, baseURL!, "Weights", "Keep the numbers honest");
  const review = async () => (await threadsOf(baseURL!)).find((thread) => thread.thread_id === project)?.workstream?.work_models?.review?.model_id;
  await page.getByTestId("workstream-pill").click({ button: "right" });
  await page.getByTestId("workstream-menu-settings").click();
  const row = page.getByTestId("project-work-review");
  await expect(page.getByTestId("project-work-heavy")).toContainText("Project’s model, Extra High");
  await expect(row).toContainText("Another vendor’s model, High");
  await row.click();
  await pickScenario(page, "tools-rich", "project-work-review");
  await expect(row).toContainText("tools-rich");
  await expect.poll(review).toBe("tools-rich");
  await page.getByTestId("project-work-review-clear").click();
  await expect(row).toContainText("Another vendor’s model, High");
  await expect.poll(review).toBe(undefined);
});

test("finished chats of an open project are found in the project, in search and in the archive, not under Done", async ({ page, baseURL }) => {
  const project = await createProject(page, baseURL!, "Launch", "Open in under a second");
  await tab(page, "chats");
  const chat = async (title: string) => {
    await expect(page.getByTestId(/^project-chat-thr_/).filter({ hasText: title })).toBeVisible({ timeout: 20000 });
    return (await page.getByTestId(/^project-chat-thr_/).filter({ hasText: title }).getAttribute("data-testid"))!.slice("project-chat-".length);
  };
  const note = await chat("Write the release note");
  const tidy = await chat("Tidy the build output");
  await page.getByTestId(`project-chat-${note}`).hover();
  await page.getByTestId(`project-chat-done-${note}`).click();
  const row = async (id: string) => (await threadsOf(baseURL!)).find((thread) => thread.thread_id === id);
  await expect.poll(() => row(tidy), { timeout: 20000 }).toMatchObject({ status: "completed" });
  expect((await call(baseURL!, "thread.update", { thread_id: tidy, settled: true, archived: true })).ok).toBe(true);
  await expect(page.getByTestId(`project-chat-${tidy}`)).toHaveCount(0);
  await expect.poll(() => row(note)).toMatchObject({ parent_thread_id: project, organization: { settled_override: "settled" } });

  const toggle = page.getByTestId("done-toggle");
  if (await toggle.count() > 0 && await toggle.getAttribute("aria-expanded") === "false") await toggle.click();
  await expect(page.getByTestId("sidebar").getByTestId(`thread-${note}`)).toHaveCount(0);

  const close = page.getByTestId("project-viewer-close");
  await page.getByTestId(`project-chat-${note}`).click();
  await close.click();
  for (const title of ["Write the release note", "Tidy the build output"]) {
    await page.keyboard.press("ControlOrMeta+k");
    const palette = page.getByTestId("search-dialog");
    await palette.locator("input").fill(title);
    await palette.getByText(title).first().click();
    await close.click();
  }

  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-archive").click();
  await expect(page.getByTestId(`archived-${tidy}`)).toBeVisible();
});
