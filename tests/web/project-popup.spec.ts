import { expect, test, type Page } from "@playwright/test";
import { afterFirstRun } from "./checkout";
import { call } from "./daemon";
import { createProject, inFeed, messages, removeProjects, tab, threadsOf } from "./projects";

const outside = "https://docs.invalid/guide";
const change = (number: number) => `https://github.com/example/repo/pull/${number}`;
const leadSays = "Four chats are working on it. The release note starts once the startup numbers and the build output are in.";
const childSays = "The build folder went from 1.9 GB to 640 MB, and all 212 tests pass.";

test.beforeEach(({ page }) => afterFirstRun(page));
test.afterEach(({ baseURL }) => removeProjects(baseURL!));

type Listed = { thread_id: string; title: string; parent_thread_id?: string; pull_requests: object[] };

function linked(number: number) {
  const at = new Date().toISOString();
  return { host: "github.com", repository: "example/repo", number, url: change(number), source: "manual", linked_at: at, snapshot: {
    title: `Change ${number}`, state: "open", is_draft: false, base_branch: "main", head_branch: `lab/${number}`, mergeability: "mergeable",
    updated_at: at, synced_at: at, checks_state: "passing", comment_count: 0, author: { login: "viewer" },
  } };
}

async function linkedProject(page: Page, origin: string) {
  const says = new Map<string, string>();
  const pulls: Record<string, number[]> = { "Tidy the build output": [7] };
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse([...says].reduce((text, [from, to]) => text.replaceAll(from, to), String(data)));
      const threads: Listed[] = frame.result?.threads ?? (frame.event?.type === "thread_upserted" ? [frame.event.thread] : []);
      for (const thread of threads) {
        const numbers = thread.parent_thread_id && pulls[thread.title];
        if (numbers) thread.pull_requests = numbers.map(linked);
      }
      route.send(JSON.stringify(frame));
    });
  });
  const project = await createProject(page, origin, "Links", "Open in under a second");
  await expect(messages(page).filter({ hasText: childSays })).toBeVisible({ timeout: 20000 });
  const { files } = (await call<{ files: { path: string; file: string }[] }>(origin, "workstream.contents", { thread_id: project })).result!;
  const shown = files.find((file) => file.path === "Startup time.html")!.file;
  const folder = shown.slice(0, shown.lastIndexOf("/"));
  const tidy = (await threadsOf(origin) as Listed[]).find((thread) => thread.parent_thread_id === project && thread.title === "Tidy the build output")!.thread_id;
  says.set(leadSays, [
    `[the page](<${shown}>)`, `[the shot](<${folder}/shot.png>)`, `[the clip](<${folder}/clip.mp4>)`, `[the table](<${folder}/table.csv>)`, `[the paper](<${folder}/paper.pdf>)`,
    `[the change](${change(7)})`, `[the chat](s1-thread://v2/local/${tidy})`, `[the guide](${outside})`,
  ].join(" and "));
  says.set(childSays, `The log is in [the log](build.log) and the change in [my change](${change(7)}).`);
  await page.evaluate(async () => {
    for (const { name } of await indexedDB.databases()) if (name) indexedDB.deleteDatabase(name);
  });
  await page.reload();
  await page.getByTestId("sidebar").getByRole("button", { name: "Links", exact: true }).click();
  const said = messages(page).filter({ hasText: "the page" });
  await expect(said).toBeVisible();
  return { project, tidy, said };
}

const viewer = (page: Page) => page.getByTestId("project-viewer");

async function onlyPopup(page: Page, kind: string, title: string) {
  await expect(viewer(page).getByTestId(`project-viewer-${kind}`)).toBeVisible();
  await expect(viewer(page)).toHaveCount(1);
  await expect(viewer(page).getByTestId("project-viewer-title").first()).toHaveText(title);
  await expect(page.getByTestId("workbench")).toHaveCount(0);
  await expect(page.getByTestId("result-backdrop")).toHaveCount(0);
  await expect(page.getByTestId("workstream-pill")).toHaveAccessibleName("Links");
}

async function close(page: Page) {
  await page.keyboard.press("Escape");
  await expect(viewer(page)).toHaveCount(0);
  await expect(page.getByTestId("workbench")).toHaveCount(0);
}

test("whatever a project's chat names opens in the one popup, and outside pages in the browser", async ({ page, baseURL }) => {
  const { said } = await linkedProject(page, baseURL!);
  const opens = [
    ["the page", "file", "Startup time.html"], ["the shot", "file", "shot.png"], ["the clip", "file", "clip.mp4"], ["the table", "file", "table.csv"],
    ["the paper", "file", "paper.pdf"], ["the change", "pull", "#7"], ["the chat", "chat", "Tidy the build output"],
  ] as const;
  for (const [name, kind, title] of opens) {
    await said.getByRole("link", { name, exact: true }).click();
    await onlyPopup(page, kind, title);
    await close(page);
  }
  await page.context().route(outside, (route) => route.abort());
  const opened = page.context().waitForEvent("page");
  await said.getByRole("link", { name: "the guide", exact: true }).click();
  await opened;
  await expect(viewer(page)).toHaveCount(0);
  await expect(page.getByTestId("workbench")).toHaveCount(0);
});

test("one file is the same popup from the chat, the activity and the library", async ({ page, baseURL }) => {
  const { said } = await linkedProject(page, baseURL!);
  const seen: string[] = [];
  const look = async () => {
    await onlyPopup(page, "file", "Startup time.html");
    await expect(viewer(page).frameLocator("iframe").getByText("Read the settings")).toBeVisible();
    await expect(viewer(page).getByTestId("project-viewer-pin")).toBeVisible();
    seen.push((await viewer(page).getByRole("button").evaluateAll((buttons) => buttons.map((button) => button.getAttribute("aria-label")))).join());
    await close(page);
  };
  await said.getByRole("link", { name: "the page", exact: true }).click();
  await look();
  await inFeed(page, "Opening the app now takes 250 ms").getByTestId("feed-file-Startup time.html").click();
  await look();
  await tab(page, "files");
  await page.getByTestId("project-page-open-Startup time.html").click();
  await look();
  expect(new Set(seen).size).toBe(1);
});

test("the popup goes from a chat to what it names and back, without a second layer", async ({ page, baseURL }) => {
  await linkedProject(page, baseURL!);
  await tab(page, "chats");
  const row = page.getByTestId("project-tasks").getByTestId(/^project-chat-thr_/).filter({ hasText: "Tidy the build output" });
  const back = viewer(page).getByTestId("project-viewer-back");
  await row.click();
  await onlyPopup(page, "chat", "Tidy the build output");
  await expect(back).toHaveCount(0);

  await viewer(page).getByRole("link", { name: "the log", exact: true }).click();
  await onlyPopup(page, "file", "build.log");
  await viewer(page).getByTestId("project-viewer-maker").click();
  await expect(viewer(page).getByTestId("project-viewer-beside").getByTestId("project-chat-title")).toHaveText("Tidy the build output");
  await back.click();
  await onlyPopup(page, "chat", "Tidy the build output");

  await viewer(page).getByRole("link", { name: "my change", exact: true }).click();
  await onlyPopup(page, "pull", "#7");
  await back.click();
  await onlyPopup(page, "chat", "Tidy the build output");
  await close(page);
  await expect(row).toBeVisible();
});

test("a chat of a project opens in the popup from the sidebar, also while another chat is open", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Links", "Open in under a second");
  const sidebar = page.getByTestId("sidebar");
  const row = sidebar.getByRole("button", { name: "Check the long tables", exact: true });
  await expect(messages(page).filter({ hasText: childSays })).toBeVisible({ timeout: 20000 });
  await row.click();
  await onlyPopup(page, "chat", "Check the long tables");
  await close(page);
  await expect(async () => {
    await sidebar.getByRole("button", { name: /^Fix the workspace/ }).first().click();
    await expect(page.getByTestId("workstream-pill")).toHaveCount(0, { timeout: 1000 });
  }).toPass();
  await row.click();
  await onlyPopup(page, "chat", "Check the long tables");
  await viewer(page).getByTestId("project-chat-more").click();
  await page.getByTestId("project-chat-main").click();
  await expect(viewer(page)).toHaveCount(0);
  await expect(page.getByTestId("workstream-pill")).toHaveCount(0);
  await page.getByTestId("toggle-workbench").click();
  await expect(page.getByTestId("workbench")).toBeVisible();
});

test("instructions, memory and routines open in the popup", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Links", "Open in under a second");
  const open = async (testID: string, kind: string, title: string) => {
    await page.getByTestId(testID).click();
    const pane = viewer(page).getByTestId(kind);
    await expect(pane).toBeVisible();
    await expect(pane.getByTestId("project-viewer-title")).toHaveText(title);
    await expect(page.getByTestId("workbench")).toHaveCount(0);
  };
  await page.getByTestId("workstream-pill").click({ button: "right" });
  await page.getByTestId("workstream-menu-settings").click();
  await page.getByTestId("project-settings-routines").click();
  await page.getByTestId("project-routines").getByTestId(/^routine-rtn_/).filter({ hasText: "Measure startup" }).click();
  await expect(viewer(page).getByTestId("routine-detail")).toBeVisible();
  await expect(page.getByTestId("project-settings")).toHaveCount(0);
  await close(page);
  await tab(page, "files");
  await open("project-known-brief", "project-brief-page", "Instructions");
  await viewer(page).getByTestId("brief-edit").click();
  const brief = viewer(page).getByTestId("project-brief").locator("textarea");
  await brief.fill("Measure ten times.");
  await viewer(page).getByTestId("brief-edit").click();
  await expect(viewer(page).getByTestId("project-brief-text")).toContainText("Measure ten times.");
  await close(page);
  await open("project-known-memory", "project-memory-lines", "Memory");
  await close(page);
});

test("the arrows turn through the library in its order", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Links", "Open in under a second");
  await tab(page, "files");
  const first = page.getByTestId("project-page-open-Startup time.html");
  await expect(first).toBeVisible();
  await page.getByTestId("project-files").evaluate((target) => {
    const data = new DataTransfer();
    data.items.add(new File(["a,b"], "numbers.csv", { type: "text/csv" }));
    for (const type of ["dragenter", "dragover", "drop"]) target.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: data }));
  });
  await expect(page.getByTestId("project-file-numbers.csv")).toBeVisible();
  await first.click();
  const title = viewer(page).getByTestId("project-viewer-title");
  await expect(title).toHaveText("Startup time.html");
  await expect(viewer(page).getByTestId("project-viewer-previous")).toBeDisabled();
  await viewer(page).getByTestId("project-viewer-next").click();
  await expect(title).toHaveText("numbers.csv");
  await expect(viewer(page).getByTestId("project-viewer-next")).toBeDisabled();
  await page.keyboard.press("ArrowLeft");
  await expect(title).toHaveText("Startup time.html");
});

test("the side of a project stays as it was left and never covers a narrow window by itself", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Links", "Open in under a second");
  const pane = page.getByTestId("project-pane");
  await page.getByTestId("project-side-close").click();
  await expect(pane).toHaveCount(0);
  await page.reload();
  await page.getByTestId("sidebar").getByRole("button", { name: "Links", exact: true }).click();
  await expect(page.getByTestId("workstream-pill")).toBeVisible();
  await expect(pane).toHaveCount(0);
  await page.getByTestId("workstream-pill").click();
  await expect(pane).toBeVisible();
  await page.setViewportSize({ width: 390, height: 800 });
  await expect(pane).toHaveCount(0);
  await expect(page.getByTestId("composer-input")).toBeVisible();
  await page.getByTestId("workstream-pill").click();
  await tab(page, "files");
  await page.getByTestId("project-page-open-Startup time.html").click();
  const frame = (await viewer(page).boundingBox())!;
  expect([frame.x, frame.y, frame.width, frame.height]).toEqual([0, 0, 390, 800]);
});

test("tabs an earlier version kept for a project are dropped, whether its side was open is kept", async ({ page, baseURL }) => {
  const project = await createProject(page, baseURL!, "Links", "Open in under a second");
  const pane = page.getByTestId("project-pane");
  const openAgain = async (open: boolean) => {
    await page.evaluate(({ owner, open }) => {
      const key = (name: string) => `nsh:dev.s1code.app:${name}`;
      localStorage.removeItem(key("project-side"));
      localStorage.setItem(key("workbench-by-thread"), JSON.stringify([[owner, {
        panes: [{ id: "workstream", kind: "workstream" }, { id: "linked", kind: "linked" }], activeId: "linked", chatFocus: [], open, maximized: open, back: [], forward: [], recent: [],
      }]]));
    }, { owner: `local/${project}`, open });
    await page.reload();
    await page.getByTestId("sidebar").getByRole("button", { name: "Links", exact: true }).click();
    await expect(page.getByTestId("workstream-pill")).toBeVisible();
    await expect(pane).toHaveCount(open ? 1 : 0);
    await expect(page.getByTestId("workbench")).toHaveCount(0);
  };
  await openAgain(false);
  await openAgain(true);
});
