import { expect, test, type Locator, type Page } from "@playwright/test";
import { afterFirstRun } from "./checkout";
import { call } from "./daemon";
import { createProject, inFeed, messages, removeProjects, tab } from "./projects";

test.beforeEach(({ page }) => afterFirstRun(page));
test.afterEach(({ baseURL }) => removeProjects(baseURL!));

const change = "https://github.com/example/repo/pull/7";
const feed = (page: Page) => page.getByTestId("project-feed");
const posts = (page: Page) => feed(page).getByTestId(/^feed-post-pst_[^-]+$/).filter({ hasNot: page.getByTestId("feed-around") });
const titles = (page: Page) => posts(page).getByTestId(/-title$/);
const following = (page: Page) => page.getByTestId("project-following");
const box = async (target: Locator) => (await target.boundingBox())!;

const update = (title: string, more: object = {}) => ({ action: "post", title, ...more });
const outside = (title: string, site: string, more: object = {}) =>
  update(title, { topic: "community", card: { type: "page", url: `https://${site}.example/news`, title }, ...more });

async function linkPullRequest(page: Page, project: string) {
  const at = new Date().toISOString();
  const link = { host: "github.com", repository: "example/repo", number: 7, url: change, source: "manual", linked_at: at, snapshot: {
    title: "Read the settings once", state: "open", is_draft: false, base_branch: "main", head_branch: "settings-once", mergeability: "mergeable",
    updated_at: at, synced_at: at, checks_state: "passing", comment_count: 0, author: { login: "viewer" }, additions: 31, deletions: 8,
  } };
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      for (const thread of frame.result?.threads ?? (frame.event?.type === "thread_upserted" ? [frame.event.thread] : [])) {
        if (thread.title === project) thread.pull_requests = [link];
      }
      route.send(JSON.stringify(frame));
    });
  });
}

const post = async (page: Page, origin: string, name: string, list: object[]) => {
  const project = await createProject(page, origin, name, "Post what follows", "posts");
  await expect(messages(page).filter({ hasText: "Send the posts as a JSON list" })).toBeVisible({ timeout: 20000 });
  const sent = await call(origin, "message.send", { thread_id: project, client_msg_id: crypto.randomUUID(), text: JSON.stringify(list) });
  expect(sent.ok).toBe(true);
  await expect(messages(page).filter({ hasText: "Every post is up." })).toBeVisible({ timeout: 20000 });
  return project;
};

test("a post with three files and a pull request is one card, and the card turns through every file", async ({ page, baseURL }) => {
  await linkPullRequest(page, "One card");
  await post(page, baseURL!, "One card", [update("The start takes half as long", { files: ["Before.svg", "After.svg", "Release note.md"], pullRequest: change })]);
  const shown = inFeed(page, "The start takes half as long");
  await expect(shown.getByTestId(/^feed-card-/)).toHaveCount(1);
  await expect(shown.getByTestId(/^feed-file-(?!count)/)).toHaveCount(1);
  await expect(shown.getByTestId("feed-file-Before.svg")).toBeVisible();
  await expect(shown.getByTestId("feed-pr-7")).toHaveCount(1);
  const [picture, state] = [await box(shown.getByTestId("feed-file-Before.svg")), await box(shown.getByTestId("feed-pr-7"))];
  expect(state.y).toBeGreaterThanOrEqual(picture.y + picture.height - 1);
  expect(state.width).toBeCloseTo(picture.width, 0);

  const count = shown.getByTestId("feed-file-count");
  await expect(count).toHaveText("3 files");
  await count.click();
  const viewer = page.getByTestId("project-viewer");
  const place = viewer.getByTestId("project-viewer-place");
  const next = viewer.getByTestId("project-viewer-next");
  for (const [at, name] of ["Before.svg", "After.svg", "Release note.md"].entries()) {
    if (at > 0) await next.click();
    await expect(viewer.getByTestId("project-viewer-title")).toHaveText(name);
    await expect(place).toHaveText(`${at + 1}/3`);
  }
  await expect(next).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(viewer).toHaveCount(0);
  await expect(shown).toBeVisible();
});

test("a post that gets the link of a told pull request joins its post", async ({ page, baseURL }) => {
  const project = await post(page, baseURL!, "One pull request", [update("The settings are read once", { pullRequest: change }), update("The start takes half as long")]);
  await expect(titles(page)).toHaveText(["The start takes half as long", "The settings are read once"]);
  const sent = await call<{ posts: { post_id: string }[] }>(baseURL!, "workstream.feed", { thread_id: project, limit: 10 });
  const [later, first] = sent.result!.posts.map((entry) => entry.post_id);
  const text = JSON.stringify([{ action: "edit", id: later, pullRequest: change }]);
  expect((await call(baseURL!, "message.send", { thread_id: project, client_msg_id: crypto.randomUUID(), text })).ok).toBe(true);
  await expect(titles(page)).toHaveText(["The start takes half as long"]);
  await expect(page.getByTestId(`feed-post-${first}`)).toBeVisible();
});

test("every action of a post sits in one row", async ({ page, baseURL }) => {
  await post(page, baseURL!, "One row", [update("Open the app offline", { kind: "idea", card: { type: "idea", points: ["The list shows without a network", "New messages wait"] } })]);
  const shown = inFeed(page, "Open the app offline");
  await expect(shown.getByTestId("feed-idea")).toContainText("New messages wait");
  const row = await Promise.all([/^feed-vote-up-/, /^feed-vote-down-/, /^feed-talk-/, "feed-idea-start", /^feed-time-/, /^feed-post-pst_.*-more$/].map((id) => box(shown.getByTestId(id))));
  const middle = ({ y, height }: { y: number; height: number }) => y + height / 2;
  for (const [index, control] of row.entries()) {
    expect(Math.abs(middle(control) - middle(row[0]!))).toBeLessThan(2);
    if (index > 0) expect(control.x).toBeGreaterThan(row[index - 1]!.x);
  }
  await expect(shown.getByTestId("feed-idea-start")).toHaveCSS("border-top-width", "0px");
  await shown.getByTestId(/^feed-post-pst_.*-more$/).click();
  await expect(page.getByTestId("feed-menu-copy")).toBeVisible();
});

test("Following opens under its button while the feed stays in view, and closes on a press outside or Escape", async ({ page, baseURL }) => {
  await post(page, baseURL!, "Following", [update("The start takes half as long"), update("The build folder is smaller")]);
  const button = page.getByTestId("feed-following");
  const first = inFeed(page, "The start takes half as long");
  await expect(first).toBeInViewport();
  const before = await box(first);
  await button.click();
  await expect(following(page)).toBeVisible();
  await expect(posts(page)).toHaveCount(2);
  await expect(first).toBeInViewport();
  await expect.poll(() => box(first)).toEqual(before);
  const [panel, anchor, pane] = [await box(following(page)), await box(button), await box(feed(page))];
  expect(panel.y).toBeGreaterThanOrEqual(anchor.y + anchor.height);
  expect(panel.width).toBeLessThanOrEqual(336);
  expect(panel.width).toBeLessThan(pane.width);
  await expect(page.getByTestId("project-viewer")).toHaveCount(0);

  await page.keyboard.press("Escape");
  await expect(following(page)).toHaveCount(0);
  await expect(page.getByTestId("project-side")).toBeVisible();
  await button.click();
  await expect(following(page)).toBeVisible();
  await page.mouse.click(pane.x + pane.width - 8, pane.y + pane.height - 8);
  await expect(following(page)).toHaveCount(0);
  await expect(page.getByTestId("project-side")).toBeVisible();
});

test("Following switches a kind of news off and back on, and forgets what it learned", async ({ page, baseURL }) => {
  await post(page, baseURL!, "Kinds", [update("The start takes half as long"), outside("A thread about slow starts", "forum")]);
  const news = inFeed(page, "A thread about slow starts");
  await expect(news.getByTestId("feed-page")).toBeVisible();
  const own = inFeed(page, "The start takes half as long");
  await own.getByTestId(/^feed-vote-up-/).click();
  await expect(own.getByTestId(/^feed-lesson-/)).toContainText("Noted: ");

  await page.getByTestId("feed-following").click();
  const community = following(page).getByTestId("following-topic-community");
  await expect(community).toBeChecked();
  await community.click();
  await expect(community).not.toBeChecked();
  await expect(news).toHaveCount(0);
  await expect(own).toBeVisible();
  await expect(following(page)).toBeVisible();
  await community.click();
  await expect(news).toBeVisible();

  const learned = following(page).getByTestId("following-learned");
  await expect(learned).toHaveCount(1);
  await expect(learned).toContainText("1 vote");
  await learned.getByTestId("following-forget").click();
  await expect(learned).toHaveCount(0);
  await expect(following(page).getByTestId("following-none")).toBeVisible();

  await following(page).getByTestId("following-tell").click();
  await expect(following(page)).toHaveCount(0);
  await expect(page.getByTestId("composer-input")).toContainText("I want to see more about");
  await expect(page.getByTestId("composer-input").locator("textarea")).toBeFocused();
});

test("reading the page of a post is noted once", async ({ page, baseURL }) => {
  const opened: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { op, params } = JSON.parse(String(data));
      if (op === "workstream.post.edit" && params.edit.action === "opened") opened.push(params.post_id);
      server.send(data);
    });
  });
  await page.context().route("https://forum.example/**", (route) => route.fulfill({ contentType: "text/html", body: "<title>Slow starts</title>" }));
  await post(page, baseURL!, "Reading", [outside("A thread about slow starts", "forum")]);
  const news = inFeed(page, "A thread about slow starts");
  for (const _ of [1, 2]) {
    const popup = page.waitForEvent("popup");
    await news.getByTestId("feed-page").click();
    await (await popup).close();
    await expect.poll(() => opened.length).toBe(1);
  }
});

test("Activity is one stream: a decision comes first and leaves with its answer, and only Tasks starts a task", async ({ page, baseURL }) => {
  const question = "Should the old file cache go?";
  await post(page, baseURL!, "Stream", [
    update("The build folder is smaller"),
    { title: question, options: [{ label: "Delete it" }, { label: "Keep it for a month" }] },
    update("The start takes half as long"),
  ]);
  const decisions = page.getByTestId("feed-decisions");
  await expect(decisions).toContainText(question);
  await expect(titles(page)).toHaveText(["The start takes half as long", "The build folder is smaller"]);
  const asked = await box(decisions);
  await expect.poll(async () => (await box(posts(page).first())).y).toBeGreaterThanOrEqual(asked.y + asked.height - 1);

  const side = page.getByTestId("project-side");
  await expect(side.getByRole("tablist")).toHaveCount(1);
  await expect(side.getByTestId("project-task-new").filter({ visible: true })).toHaveCount(0);
  await decisions.getByTestId("feed-ask-option-0").click();
  await expect(decisions).toHaveCount(0);
  await expect(posts(page)).toHaveCount(2);

  await tab(page, "files");
  await expect(side.getByTestId("project-task-new").filter({ visible: true })).toHaveCount(0);
  await expect(side.getByTestId("feed-following")).toHaveCount(0);
  await expect(page.getByTestId("project-files-all")).toHaveCSS("border-bottom-width", "0px");
  await tab(page, "chats");
  await expect(side.getByTestId("project-task-new")).toBeVisible();
  await expect(side.getByTestId("feed-following")).toHaveCount(0);
});

test("no three posts from outside follow each other, and each shows who published it", async ({ page, baseURL }) => {
  await post(page, baseURL!, "Spread", [
    update("The build folder is smaller"), update("The start takes half as long"),
    ...["alpha", "beta", "gamma", "delta"].map((site) => outside(`News from ${site}`, site)),
  ]);
  await expect(posts(page)).toHaveCount(6);
  await expect(titles(page)).toHaveText(["News from delta", "News from gamma", "The start takes half as long", "News from beta", "News from alpha", "The build folder is smaller"]);
  const face = inFeed(page, "News from delta").getByTestId(/^feed-face-/);
  await expect(face).toHaveAccessibleName("delta.example");
  await expect(face.getByTestId("post-face-letter")).toHaveText("D");
});

test("a feed of 60 posts asks only for the logos and pictures that are near, each once", async ({ page, baseURL }) => {
  const asked: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { op, params } = JSON.parse(String(data));
      if (op === "asset.cover" && params.subject.kind === "source") asked.push(`${params.purpose} ${params.subject.url}`);
      server.send(data);
    });
  });
  const sites = Array.from({ length: 60 }, (_, index) => `site${index}`);
  await post(page, baseURL!, "Many sources", sites.map((site) => outside(`News from ${site}`, site)));
  const first = inFeed(page, "News from site59");
  await expect(first).toBeVisible();
  asked.length = 0;
  await page.reload();
  await page.getByTestId("sidebar").getByRole("button", { name: "Many sources", exact: true }).click();
  await tab(page, "feed");
  await expect(posts(page)).toHaveCount(60);
  await expect.poll(() => asked.filter((entry) => entry.startsWith("cover")).length).toBeGreaterThan(4);
  const askedFor = (site: number) => asked.some((entry) => entry === `logo https://site${site}.example`);
  await expect.poll(() => askedFor(59) && askedFor(55)).toBe(true);
  expect(askedFor(20)).toBe(false);

  for (const name of ["files", "chats", "feed"] as const) await tab(page, name);
  await expect(first).toBeVisible();
  await posts(page).last().scrollIntoViewIfNeeded();
  await expect.poll(() => askedFor(0)).toBe(true);
  expect(asked.length).toBeLessThan(60);
  expect(new Set(asked).size).toBe(asked.length);
});
