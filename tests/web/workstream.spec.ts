import { expect, test, type Locator, type Page } from "@playwright/test";
import { activeThread, afterFirstRun } from "./checkout";
import { call } from "./daemon";
import { pickScenario } from "./scenarios";

const made: string[] = [];

test.beforeEach(({ page }) => afterFirstRun(page));

test.afterEach(async ({ baseURL }) => {
  for (const thread_id of made.splice(0)) {
    const deleted = async () => {
      const reply = await call(baseURL!, "thread.delete", { thread_id });
      return reply.ok || reply.error?.code === "not_found";
    };
    await expect.poll(deleted, { timeout: 15000 }).toBe(true);
  }
});

type Listed = { thread_id: string; parent_thread_id?: string; workstream?: { icon?: string; color?: string; unread?: number } };

const threadsOf = async (origin: string) => (await call<{ threads: Listed[] }>(origin, "env.subscribe")).result?.threads ?? [];

const tab = (page: Page, name: "feed" | "files" | "chats") => page.getByTestId(`project-tab-${name}`).click();

async function createProject(page: Page, origin: string, name: string, goal = "", scenario = "project") {
  await page.goto("/");
  await page.getByTestId(/^workspace-prj_/).first().hover();
  await page.getByTestId(/^workspace-new-prj_/).first().click();
  await page.getByTestId("workspace-menu-new-project").click();
  await page.getByTestId("new-workstream-name").locator("input").fill(name);
  if (goal) {
    await page.getByTestId("new-workstream-goal").locator("textarea").fill(goal);
    await page.getByTestId("new-workstream-model").click();
    await pickScenario(page, scenario, "new-workstream-model");
  }
  await page.getByTestId("new-workstream-create").click();
  await expect(page.getByTestId("workstream-pill")).toHaveAccessibleName(name);
  await expect(page.getByTestId("project-pane")).toBeVisible();
  const { threadId } = await activeThread(page, origin);
  made.push(threadId);
  return threadId;
}

const messages = (page: Page) => page.getByTestId(/^said-(?!from|reply|copy|steps|more)/).filter({ visible: true });

async function toolsOf(message: Locator) {
  const id = (await message.getAttribute("data-testid"))!.slice("said-".length);
  return message.page().getByTestId(`tools-${id}`).filter({ visible: true });
}

const inFeed = (page: Page, text: string) => page.getByTestId(/^feed-post-pst_[^-]+$/).filter({ hasText: text });

test("what waits for the user docks above the project chat, one at a time", async ({ page, baseURL }) => {
  const project = await createProject(page, baseURL!, "Performance", "Open in under a second");
  await expect(page.getByTestId("approval-dock")).toContainText("Check the long tables");
  await expect(inFeed(page, "Opening the app now takes 250 ms")).toBeVisible();
  await expect(inFeed(page, "should it go?")).toHaveCount(0);

  await tab(page, "chats");
  const checking = page.getByTestId("project-chats").getByTestId(/^project-chat-thr_/).filter({ hasText: "Check the long tables" });
  await checking.hover();
  await checking.getByTestId(/^project-chat-stop-/).click();
  await expect(page.getByTestId("approval-dock")).toHaveCount(0);
  const dock = page.getByTestId("question-dock");
  await expect(dock).toContainText("The old file cache still takes 1.2 GB");
  await page.getByTestId("question-toggle").click();
  await expect(dock).toHaveCount(0);
  await page.getByTestId("question-chip").click();
  await dock.getByTestId("question-option").filter({ hasText: "Keep it for a month" }).click();
  await expect(page.getByTestId("conversation")).toContainText("Done, the way you asked.");

  await expect(dock.getByTestId("question-toggle")).toContainText("“Compare startup time” needs an answer");
  await dock.getByTestId("question-option").filter({ hasText: "Unicode" }).click();
  await page.getByTestId("question-submit").click();
  await expect(page.getByTestId("question-text")).toHaveText("What else should the tests cover?");
  await page.getByTestId("composer-input").locator("textarea").fill("Empty files");
  await page.getByTestId("question-submit").click();
  await expect(dock).toHaveCount(0);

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
  await page.getByTestId("project-page-back").click();
  await expect(post).toBeVisible();

  await post.getByTestId(/-more$/).click();
  await page.getByTestId("feed-menu-remove").click();
  await expect(post).toHaveCount(0);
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
  const chats = page.getByTestId("project-chats").getByTestId(/^project-chat-thr_/);
  await expect(chats).toHaveCount(5);
  await chats.filter({ hasText: "Check the long tables" }).click();
  await expect(page.getByTestId("project-chat-title")).toHaveText("Check the long tables");
  await expect(page.getByTestId("workstream-pill")).toHaveAccessibleName("Startup");
  const dock = page.getByTestId("approval-dock");
  await expect(page.getByTestId("project-chat").locator("textarea")).toHaveCount(0);
  await dock.getByTestId("approval-once").click();
  await expect(dock).toHaveCount(0);

  await page.keyboard.press("ControlOrMeta+Alt+E");
  const tidy = page.getByTestId(/^project-chat-thr_/).filter({ hasText: "Tidy the build output" });
  await tidy.click();
  await expect(page.getByTestId("project-chat-title")).toHaveText("Tidy the build output");
  await page.getByTestId("maximize-workbench").click();
  await page.getByTestId("project-chat-back").click();

  await expect(tidy).toContainText("The build folder went from 1.9 GB to 640 MB");
  await tidy.hover();
  await tidy.getByTestId(/^project-chat-done-/).click();
  await expect(tidy).toHaveCount(0);
  await page.getByTestId("project-chats-done").click();
  await tidy.click({ button: "right" });
  await page.getByTestId("project-chat-delete").click();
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
  const chat = id("project-chats").getByTestId(/^project-chat-thr_/).filter({ hasText: "Check the long tables" });
  const thread_id = ((await chat.getAttribute("data-testid")) ?? "").replace("project-chat-", "");
  await chat.click({ button: "right" });
  await expect(id("project-chat-delete")).toBeVisible();
  await rename("Steadier");
  await expect(id("project-chat-delete")).toBeVisible();
  await id("project-chat-rename").click();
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
  await expect(page.getByTestId("approval-dock")).toBeVisible();
  await page.getByTestId("approval-once").click();
  await expect(page.getByTestId("question-dock")).toBeVisible();
  const post = inFeed(page, "Opening the app now takes 250 ms");
  await post.getByTestId(/^feed-talk-/).click();
  await expect(page.getByTestId("question-dock")).toHaveCount(0);
  await expect(input).toContainText("Opening the app now");
  await expect(page.getByTestId("project-pane").locator("textarea")).toHaveCount(0);
  await page.keyboard.type("Measure it on an older laptop too");
  await page.keyboard.press("Enter");
  const sent = page.getByTestId("conversation").getByRole("link", { name: /^Opening the app now/ });
  await expect(sent).toBeVisible();
  await expect(page.getByTestId("conversation")).toContainText("Done, the way you asked.");

  await tab(page, "files");
  await expect(post).toHaveCount(0);
  await sent.click();
  await expect(post).toBeInViewport();

  await tab(page, "chats");
  await page.getByTestId("project-chats").getByTestId(/^project-chat-thr_/).filter({ hasText: "Tidy the build output" }).click();
  await page.getByTestId("project-chat-talk").click();
  await expect(input).toContainText("Tidy the build output");
});

test("the plus of a project opens the list its slash opens", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Menu", "Open in under a second");
  await page.getByTestId("approval-once").click();
  await page.getByTestId("question-toggle").click();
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

test("the filters of the feed leave with the posts and come back with the tab", async ({ page, baseURL }) => {
  await page.setViewportSize({ width: 1280, height: 420 });
  await createProject(page, baseURL!, "Scroll", "Open in under a second");
  await expect(inFeed(page, "Opening the app now takes 250 ms")).toBeVisible();
  const filter = page.getByTestId("feed-filter-all");
  const fade = page.getByTestId("project-feed").getByTestId("pane-fade");
  await expect(page.getByTestId("approval-dock")).toBeVisible();
  await expect(fade).toHaveCSS("opacity", "0");
  await page.getByTestId("project-feed").hover();
  await page.mouse.wheel(0, 160);
  await expect(filter).not.toBeInViewport();
  await expect(fade).toHaveCSS("opacity", "1");
  await page.getByTestId("approval-once").click();
  await expect(page.getByTestId("question-dock")).toBeVisible();
  await expect(filter).not.toBeInViewport();
  await expect(fade).toHaveCSS("opacity", "1");
  await expect(page.getByTestId("project-tab-feed")).toBeInViewport();
  await tab(page, "feed");
  await expect(filter).toBeInViewport();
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
  await expect(result.getByTestId("said-from")).toHaveAccessibleName(/Tidy the build output/, { timeout: 20000 });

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

  await chat("Tidy the build output").click();
  await expect(page.getByTestId("project-chat-title")).toHaveText("Tidy the build output");

  await chat("Write the release note").click();
  await expect(page.getByTestId("side-queue-state")).toHaveText("After Compare startup time");
  await page.getByTestId("side-queue-start").click();
  await expect(said.filter({ hasText: "The release note is ready" })).toBeVisible();
});

test("what a project says between its steps stays among the steps, while it works and after it", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Startup", "Find the slow start", "notes");
  const note = page.getByTestId("conversation").getByText("The cold one reads the index twice.").filter({ visible: true });
  const said = messages(page);
  await expect(page.getByTestId("approval-dock")).toContainText("cargo bench startup");
  await expect(said).toHaveCount(1);
  await expect(said).toContainText("I will compare the two ways the app starts.");
  await expect(page.getByTestId("status").filter({ visible: true })).toHaveCount(0);
  const opening = await said.elementHandle();

  await page.getByTestId("approval-once").click();
  await expect(said).toHaveCount(2);
  const answer = said.filter({ hasText: "The cold start takes 1,120 ms" });
  await expect(answer).toBeVisible();
  await expect(note).toHaveCount(0);
  await expect.poll(() => opening?.evaluate((element) => element.isConnected)).toBe(true);

  const tools = await toolsOf(answer);
  await answer.hover();
  await tools.getByTestId("said-steps").click();
  await expect(note).toBeVisible();
  await expect(said).toHaveCount(2);
  await tools.getByTestId("said-steps").click();
  await expect(note).toHaveCount(0);

  await page.getByTestId("close-workbench").click();
  await page.setViewportSize({ width: 390, height: 800 });
  await tools.getByTestId("said-more").click();
  await page.getByTestId("said-steps").click();
  await expect(note).toBeVisible();
});

test("one line says what a project does, and the reply takes its place", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Line", "Wait for me", "steer");
  const said = messages(page);
  const status = page.getByTestId("status").filter({ visible: true });
  await expect(status).toHaveAccessibleName("Thinking");
  const box = async (target: Locator) => (await target.boundingBox())!;
  const text = await box(page.getByTestId(/^answer-itm_/).filter({ visible: true }));
  const line = await box(status);
  expect(line.y - text.y - text.height).toBeCloseTo(12, 0);
  expect(line.x).toBeCloseTo(text.x, 0);

  await page.getByTestId("composer-input").locator("textarea").fill("Use the warm path");
  await page.getByTestId("send").click();
  await page.getByTestId("queue-send").click();
  await expect(said.filter({ hasText: "Following the updated request: Use the warm path" })).toBeVisible();
  await expect(status).toHaveCount(0);
});

test("what a project watches, its instructions and memory are kept", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Upkeep", "Keep the numbers honest");
  await page.getByTestId("feed-watch").click();
  const watching = page.getByTestId("project-watch");
  const daily = watching.getByRole("switch", { name: "Daily summary" });
  await daily.click();
  await expect(daily).not.toBeChecked();
  await watching.getByTestId(/^routine-.*-open$/).filter({ hasText: "Measure startup" }).click();
  await page.getByTestId("routine-enabled").click();
  await page.getByTestId("routine-repeat").click();
  await page.getByTestId("routine-repeat-workdays").click();
  await page.getByTestId("project-page-back").click();
  await expect(watching).toContainText("Weekdays · 09:00 · Off");
  await expect(daily).not.toBeChecked();

  await page.getByTestId("workstream-pill").click({ button: "right" });
  await page.getByTestId("workstream-menu-settings").click();
  await page.getByTestId("project-settings-brief").click();
  const brief = page.getByTestId("project-brief").locator("textarea");
  await expect(brief).toHaveValue(/Keep the numbers honest/);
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
