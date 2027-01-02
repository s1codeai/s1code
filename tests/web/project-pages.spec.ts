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

async function reopen(page: Page, name: string) {
  await page.reload();
  await page.getByTestId("sidebar").getByRole("button", { name, exact: true }).click();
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

test("the library shows covers, runs no player and no page, and stays as it was while the tabs change", async ({ page, baseURL }) => {
  const project = await createProject(page, baseURL!, "Pages", "Open in under a second");
  const folder = dirname(await reportFile(baseURL!, project));
  for (let index = 10; index < 50; index++) writeFileSync(join(folder, `Page ${index}.html`), `<body style="background:rgb(0,200,0)">${index}`);
  writeFileSync(join(folder, "Clip.webm"), clip);
  await reopen(page, "Pages");
  await tab(page, "files");
  const library = page.getByTestId("project-files");
  const clipCard = library.getByTestId("project-page-open-Clip.webm");
  await expect(library.getByTestId(/^project-page-open-/)).toHaveCount(42);
  await expect.poll(() => middle(clipCard.getByTestId("item-video")), { timeout: 20000 }).toBe("001");
  await expect(library.getByTestId("item-html").first()).toBeVisible({ timeout: 20000 });
  await expect(page.getByTestId("project-pane").locator("video, iframe")).toHaveCount(0);

  const last = library.getByTestId("project-page-open-Page 10.html");
  await last.scrollIntoViewIfNeeded();
  await expect(last.getByTestId("item-html")).toBeVisible({ timeout: 20000 });
  await expect(page.getByTestId("project-pane").locator("video, iframe")).toHaveCount(0);
  const card = (await last.elementHandle())!;
  const before = await last.boundingBox();
  for (const name of ["feed", "chats"] as const) {
    await tab(page, name);
    await expect(library).toBeHidden();
    await tab(page, "files");
    await expect(last).toBeVisible();
    await expect.poll(() => last.boundingBox()).toEqual(before);
    await expect.poll(() => card.evaluate((node) => node.isConnected)).toBe(true);
  }

  await last.click();
  await expect(page.getByTestId("project-viewer").frameLocator("iframe").getByText("10")).toBeVisible();
  await page.getByTestId("project-viewer-close").click();
  await clipCard.click();
  await expect(page.getByTestId("project-viewer").locator("video")).toBeVisible();
});

test("posts that arrive behind another tab stay unread until Activity is opened", async ({ page, baseURL }) => {
  const project = await createProject(page, baseURL!, "Unread", "Open in under a second");
  await tab(page, "files");
  const unread = async () => (await threadsOf(baseURL!)).find((thread) => thread.thread_id === project)?.workstream?.unread ?? 0;
  await expect(messages(page).filter({ hasText: "all 212 tests pass" })).toBeVisible({ timeout: 20000 });
  await expect(page.getByTestId("project-feed")).toBeHidden();
  await expect.poll(unread).toBeGreaterThan(0);
  await tab(page, "feed");
  await expect.poll(unread).toBe(0);
});

test("a cover follows its file", async ({ page, baseURL }) => {
  const project = await createProject(page, baseURL!, "Covers", "Measure it", "cards");
  await expect(messages(page).filter({ hasText: "from one machine only" })).toBeVisible();
  writeFileSync(await reportFile(baseURL!, project), '<body style="background:rgb(220,0,0)">');
  await reopen(page, "Covers");
  await tab(page, "files");
  const cover = page.getByTestId("project-files").getByTestId("item-html");
  await expect.poll(() => middle(cover), { timeout: 20000 }).toBe("100");
  await page.getByTestId("composer-input").locator("textarea").fill("Now on all three");
  await page.getByTestId("send").click();
  await expect(messages(page).filter({ hasText: "Three machines agree" })).toBeVisible();
  await expect.poll(() => middle(cover), { timeout: 20000 }).toBe("111");
});
