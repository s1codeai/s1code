import { expect, test, type Locator, type Page } from "@playwright/test";
import { writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { afterFirstRun } from "./checkout";
import { call } from "./daemon";
import { createProject, messages, removeProjects, tab, threadsOf } from "./projects";

test.beforeEach(({ page }) => afterFirstRun(page));
test.afterEach(({ baseURL }) => removeProjects(baseURL!));

const report = "Startup time.html";
const clip = Buffer.from("GkXfo59ChoEBQveBAULygQRC84EIQoKEd2VibUKHgQJChYECGFOAZwEAAAAAAAIuEU2bdLpNu4tTq4QVSalmU6yBoU27i1OrhBZUrmtTrIHYTbuMU6uEElTDZ1OsggE0TbuMU6uEHFO7a1OsggIY7AEAAAAAAABZAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAVSalmsirXsYMPQkBNgI1MYXZmNjMuMTYuMTAwV0GNTGF2ZjYzLjE2LjEwMESJiEB5AAAAAAAAFlSua9euAQAAAAAAAE7XgQFzxYjqo7C8Xk1amZyBACK1nIN1bmSIgQCGhVZfVlA4g4EBI+ODhAvrwgDgkLCBQLqBJJqBAlWwhFW5gQFV7oEA7AEAAAAAAAACAAASVMNn/HNzoGPAgGfImkWjh0VOQ09ERVJEh41MYXZmNjMuMTYuMTAwc3PWY8CLY8WI6qOwvF5NWplnyKFFo4dFTkNPREVSRIeUTGF2YzYzLjI0LjEwMCBsaWJ2cHhnyKFFo4hEVVJBVElPTkSHkzAwOjAwOjAwLjQwMDAwMDAwMAAfQ7Z13ueBAKPBgQAAgFADAJ0BKkAAJAAARwiFhYiFhIgCAgJ1qgP4AgcI1WeZjzfSAP7/TRL//FhX8WFfxYV/8WFf/PzO7cX85gCjloEAyADRAQABEBAAGAAYWC/0AAiMAAAcU7trkbuPs4EAt4r3gQHxggG18IED", "base64");

async function reportFile(origin: string, project: string) {
  const find = async () => {
    const { result } = await call<{ files: { path: string; file: string }[] }>(origin, "workstream.contents", { thread_id: project });
    return result?.files.find((file) => file.path === report)?.file ?? "";
  };
  await expect.poll(find, { timeout: 20000 }).not.toBe("");
  return find();
}

const middle = (cover: Locator) => cover.evaluate(async (node) => {
  const shown = node instanceof HTMLImageElement ? node : node.querySelector("img")!;
  const picture = await createImageBitmap(await (await fetch(shown.src)).blob());
  const canvas = new OffscreenCanvas(1, 1).getContext("2d")!;
  canvas.drawImage(picture, picture.width / 2, picture.height / 2, 1, 1, 0, 0, 1, 1);
  const [red, green, blue] = canvas.getImageData(0, 0, 1, 1).data;
  const lit = (value: number | undefined) => (value ?? 0) > 128 ? 1 : 0;
  return [lit(red), lit(green), lit(blue)].join("");
});

const side = (page: Page) => page.getByTestId("project-pane");
const library = (page: Page) => page.getByTestId("project-files");
const cards = (page: Page) => library(page).getByTestId(/^project-page-open-/);
const cover = (page: Page, path: string) => library(page).getByTestId(`project-page-open-${path}`).getByTestId(/^item-/);

async function requests(page: Page) {
  const sent: { op?: string; params?: { subject?: { path?: string } } }[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      sent.push(JSON.parse(String(data)));
      server.send(data);
    });
  });
  return (op: string, path = "") => sent.filter((request) => request.op === op && (request.params?.subject?.path ?? "").endsWith(path)).length;
}

const green = '<body style="background:rgb(0,200,0)">';
const red = '<body style="background:rgb(220,0,0)">';

test("a library of 600 files mounts and draws what is near, and a switch of tabs reads nothing", async ({ page, baseURL }) => {
  const sent = await requests(page);
  const project = await createProject(page, baseURL!, "Pages", "Open in under a second");
  const folder = dirname(await reportFile(baseURL!, project));
  for (let index = 100; index < 700; index++) writeFileSync(join(folder, `Page ${index}.html`), `${green}${index}`);
  await tab(page, "files");
  await expect(library(page).getByTestId(/^project-page-open-Page /).first()).toBeVisible({ timeout: 20000 });
  const near = async () => {
    const paths = () => cards(page).evaluateAll((nodes) => nodes.map((node) => node.dataset.testid!.slice("project-page-open-".length)));
    await expect.poll(async () => (await paths()).filter((path) => sent("asset.cover", path) === 0), { timeout: 20000 }).toEqual([]);
    return (await paths()).length;
  };
  const mounted = await near();
  expect(mounted).toBeGreaterThan(10);
  expect(mounted).toBeLessThan(60);
  expect(sent("asset.cover")).toBeLessThan(60);

  const last = library(page).getByTestId("project-page-open-Page 100.html");
  await library(page).evaluate((root) => {
    const scroll = [...root.querySelectorAll("*")].find((node) => node.scrollHeight > node.clientHeight * 2 && /auto|scroll/.test(getComputedStyle(node).overflowY))!;
    scroll.scrollTop = scroll.scrollHeight;
  });
  await expect(last).toBeInViewport();
  await expect.poll(near).toBeLessThan(60);
  await expect(side(page).locator("video, iframe")).toHaveCount(0);

  const card = (await last.elementHandle())!;
  const before = await last.boundingBox();
  await tab(page, "feed");
  await expect(page.getByTestId("project-feed").getByTestId(/^feed-post-pst_/).first()).toBeVisible();
  await expect.poll(() => sent("asset.cover", report)).toBeGreaterThan(0);
  await tab(page, "files");
  const reads = () => [sent("workstream.contents"), sent("asset.cover")];
  const asked = reads();
  for (const name of ["feed", "chats"] as const) {
    await tab(page, name);
    await expect(library(page)).toBeHidden();
    await tab(page, "files");
    await expect(last).toBeVisible();
    await expect.poll(() => last.boundingBox()).toEqual(before);
    await expect.poll(() => card.evaluate((node) => node.isConnected)).toBe(true);
  }
  expect(reads()).toEqual(asked);

  await last.click();
  await expect(page.getByTestId("project-viewer").frameLocator("iframe").getByText("100")).toBeVisible();
});

test("a video plays only once it is open", async ({ page, baseURL }) => {
  const project = await createProject(page, baseURL!, "Clips", "Measure it", "cards");
  writeFileSync(join(dirname(await reportFile(baseURL!, project)), "Clip.webm"), clip);
  await tab(page, "files");
  await expect.poll(() => middle(cover(page, "Clip.webm")), { timeout: 30000 }).toBe("001");
  await expect(side(page).locator("video")).toHaveCount(0);
  await library(page).getByTestId("project-page-open-Clip.webm").click();
  await expect(page.getByTestId("project-viewer").locator("video")).toBeVisible();
});

test("posts that arrive behind another tab stay unread until Activity is opened", async ({ page, baseURL }) => {
  const project = await createProject(page, baseURL!, "Unread", "Open in under a second", "project", "files");
  const unread = async () => (await threadsOf(baseURL!)).find((thread) => thread.thread_id === project)?.workstream?.unread ?? 0;
  await expect(messages(page).filter({ hasText: "all 212 tests pass" })).toBeVisible({ timeout: 20000 });
  await expect(page.getByTestId("project-feed")).toBeHidden();
  await expect.poll(unread).toBeGreaterThan(0);
  await tab(page, "feed");
  await expect.poll(unread).toBe(0);
});

test("a cover follows its file, whoever writes it, and is not drawn again behind another tab", async ({ page, baseURL }) => {
  const sent = await requests(page);
  const project = await createProject(page, baseURL!, "Covers", "Measure it", "cards");
  await expect(messages(page).filter({ hasText: "from one machine only" })).toBeVisible();
  const file = join(dirname(await reportFile(baseURL!, project)), "Beside.html");
  await tab(page, "files");
  const shown = cover(page, "Beside.html");
  writeFileSync(file, green);
  await expect.poll(() => middle(shown), { timeout: 30000 }).toBe("010");

  await tab(page, "chats");
  const asked = sent("asset.cover", "Beside.html");
  const read = sent("workstream.contents");
  writeFileSync(file, red);
  await expect.poll(() => sent("workstream.contents"), { timeout: 20000 }).toBeGreaterThan(read);
  await tab(page, "feed");
  await tab(page, "chats");
  expect(sent("asset.cover", "Beside.html")).toBe(asked);
  await tab(page, "files");
  await expect.poll(() => middle(shown), { timeout: 30000 }).toBe("100");
  expect(sent("asset.cover", "Beside.html")).toBe(asked + 1);
});

test("a page an agent saves again gets a new cover", async ({ page, baseURL }) => {
  const project = await createProject(page, baseURL!, "Again", "Measure it", "cards");
  await expect(messages(page).filter({ hasText: "from one machine only" })).toBeVisible();
  await tab(page, "files");
  writeFileSync(await reportFile(baseURL!, project), red);
  await expect.poll(() => middle(cover(page, report)), { timeout: 30000 }).toBe("100");
  await page.getByTestId("composer-input").locator("textarea").fill("Now on all three");
  await page.getByTestId("send").click();
  await expect(messages(page).filter({ hasText: "Three machines agree" })).toBeVisible();
  await expect.poll(() => middle(cover(page, report)), { timeout: 30000 }).toBe("111");
});
