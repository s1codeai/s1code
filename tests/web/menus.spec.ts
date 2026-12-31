import { expect, test, type Locator, type Page } from "@playwright/test";
import { afterFirstRun, openSeededThread } from "./checkout";
import { askCard, askLine, createProject, removeProjects } from "./projects";
import { linkedReview, openReviewPage } from "./review";
import { scenarioTest, sendImages } from "./scenarios";

type MenuFrame = { lit: number; place: string };

const middle = async (row: Locator) => {
  const box = await row.boundingBox();
  if (!box) throw new Error("the row is not on screen");
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
};

async function everyFrame(page: Page, run: () => Promise<void>): Promise<MenuFrame[][]> {
  await page.evaluate(() => {
    const frames: { lit: number; place: string }[][] = [];
    const sample = () => {
      frames.push([...document.querySelectorAll('[role="menu"]')].map((menu) => {
        const { x, y, width, height } = menu.getBoundingClientRect();
        return { lit: menu.querySelectorAll('[data-testid$="-lit"]').length, place: [x, y, width, height].map(Math.round).join() };
      }));
      handle = requestAnimationFrame(sample);
    };
    let handle = requestAnimationFrame(sample);
    Object.assign(window, {
      menuFrames: () => {
        cancelAnimationFrame(handle);
        return frames;
      },
    });
  });
  await run();
  return page.evaluate(() => (window as unknown as { menuFrames: () => { lit: number; place: string }[][] }).menuFrames());
}

test("an open menu keeps its place and lights one row in every frame", async ({ page }) => {
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("sidebar-options").click();
  await id("sidebar-status").hover();
  await expect(id("sidebar-status-draft")).toBeVisible();
  await expect(id("sidebar-status-lit")).toBeVisible();
  const frames = await everyFrame(page, async () => {
    await id("sidebar-status-draft").click();
    await expect(id("sidebar-status")).toHaveAccessibleName(/6 of 7$/);
    await id("sidebar-status-draft").click();
    await expect(id("sidebar-status")).toHaveAccessibleName(/All$/);
    for (const row of ["sidebar-mark-read", "sidebar-auto-done", "sidebar-ordering", "sidebar-grouping"]) {
      const { x, y } = await middle(id(row));
      await page.mouse.move(x, y, { steps: 8 });
      await expect(id(`${row}-lit`)).toBeVisible();
    }
  });
  const root = frames.map(([menu]) => menu);
  expect([...new Set(root.map((menu) => menu?.place))]).toHaveLength(1);
  expect([...new Set(root.map((menu) => menu?.lit))]).toEqual([1]);
  expect(frames.flat().filter((menu) => menu.lit > 1)).toEqual([]);
});

test("the pointer may cross a row on its way into a submenu, and resting there switches to it", async ({ page }) => {
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("sidebar-options").click();
  await id("sidebar-auto-done").hover();
  const target = id("sidebar-auto-days-30");
  await expect(target).toBeVisible();
  const [from, crossed, to] = [await middle(id("sidebar-auto-done")), await middle(id("sidebar-mark-read")), await middle(target)];
  const x = from.x + (to.x - from.x) * (crossed.y - from.y) / (to.y - from.y);
  await page.mouse.move(x, crossed.y);
  await page.mouse.move(to.x, to.y);
  await expect(id("sidebar-auto-days-30-lit")).toBeVisible();
  await expect(id("sidebar-auto-done-lit")).toBeVisible();

  await id("sidebar-auto-done").hover();
  await page.mouse.move(x, crossed.y);
  await expect(id("sidebar-mark-read-lit")).toBeVisible();
  await expect(target).toHaveCount(0);
});

async function actionsOf(page: Page, trigger: Locator) {
  await trigger.click({ button: "right" });
  const menu = page.getByRole("menu");
  await expect(menu).toHaveCount(1);
  const actions = await menu.locator('[role^="menuitem"]').evaluateAll((rows) => rows.map((row) => ({
    name: row.getAttribute("aria-label") ?? (row as HTMLElement).innerText,
    icon: row.querySelector("img")?.src.split("/").pop() ?? "",
  })));
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  return actions;
}

function expectOwnIcons(actions: { name: string; icon: string }[]) {
  expect(actions.length).toBeGreaterThan(0);
  expect(actions.filter(({ icon }) => !icon)).toEqual([]);
  expect(actions.filter(({ icon }, at) => actions.findIndex((other) => other.icon === icon) !== at)).toEqual([]);
}

test("one object has one list wherever it is right clicked, and every action has an icon of its own", async ({ page }) => {
  const row = await openSeededThread(page);
  const chat = await actionsOf(page, row);
  await expect.poll(() => actionsOf(page, page.getByTestId("thread-title"))).toEqual(chat);
  const conversation = page.getByTestId("conversation");
  const others = [
    page.getByTestId("sidebar").getByTestId(/^workspace-prj_/).first(),
    page.getByTestId("composer-branch-picker"),
    conversation.getByTestId(/^bubble-text-/).filter({ visible: true }).first(),
  ];
  const lists = [chat];
  for (const other of others) lists.push(await actionsOf(page, other));
  for (const list of lists) expectOwnIcons(list);
});

test("a chat a project sent out has one list on its line, on the card it asks with and on what is left of the card", async ({ page, baseURL }) => {
  await afterFirstRun(page);
  await page.setViewportSize({ width: 1200, height: 1500 });
  try {
    await createProject(page, baseURL!, "Menus", "Open in under a second");
    const card = askCard(page, "echo fake-inbox");
    const list = await actionsOf(page, card.getByTestId("ask-from"));
    expectOwnIcons(list);
    const line = page.getByTestId(/^sent-thr_/).filter({ hasText: "Check the long tables", visible: true }).first();
    await expect.poll(() => actionsOf(page, line)).toEqual(list);
    await card.getByTestId("approval-once").click();
    await askLine(page, "echo fake-inbox").click();
    const left = page.getByTestId("ask-details").getByTestId("ask-from");
    await expect.poll(async () => (await actionsOf(page, left))[0]).toEqual(list[0]);
  } finally {
    await removeProjects(baseURL!);
  }
});

scenarioTest("a picture in the chat is copied as a picture, and a drawing the clipboard refuses never offers it", async ({ page, context, startChat }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await startChat("attach", "Keep these pictures");
  const picture = await sendImages(page, { "wide.png": [320, 120] });
  expectOwnIcons(await actionsOf(page, picture));
  await picture.click({ button: "right" });
  await page.getByTestId("sent-image-menu-copy-image").click();
  await expect(page.getByTestId("notice")).toContainText("Image copied");
  await expect.poll(() => page.evaluate(async () => {
    const [item] = await navigator.clipboard.read();
    if (!item?.types.includes("image/png")) return null;
    const { width, height } = await createImageBitmap(await item.getType("image/png"));
    return [width, height];
  })).toEqual([320, 120]);

  await startChat("tools-rich", "Look at a drawing");
  await expect(page.getByTestId("worked")).toBeVisible();
  const drawing = page.getByTestId("viewed-image-thumbnail").filter({ visible: true });
  await drawing.click({ button: "right" });
  await expect(page.getByTestId("viewed-image-thumbnail-menu-copy-path")).toBeVisible();
  await expect(page.getByTestId("viewed-image-thumbnail-menu-copy-image")).toHaveCount(0);
});

scenarioTest("the first right click beside selected text opens a menu, for the text or for the code block it lands on", async ({ page, context, startChat }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await startChat("markdown", "Show a table and code");
  await expect(page.getByTestId("copy-answer")).toBeVisible();
  const answer = page.getByTestId(/^answer-itm_/).filter({ visible: true }).last();
  const words = answer.locator("p, span").filter({ hasText: /\w{4,}/ }).first();
  const bar = page.getByTestId("selection-bar");
  const selected = () => page.evaluate(() => getSelection()!.toString().trim());
  const copied = () => page.evaluate(() => navigator.clipboard.readText());
  await words.dblclick({ position: { x: 12, y: 12 } });
  await expect(bar).toBeVisible();
  const word = await selected();
  expect(word).not.toBe("");

  await words.click({ button: "right", position: { x: 12, y: 12 } });
  await expect(page.getByTestId("selection-menu-add-to-chat")).toBeVisible();
  await expect(bar).toHaveCount(0);
  await page.getByTestId("selection-copy").click();
  await expect.poll(copied).toBe(word);

  await words.dblclick({ position: { x: 12, y: 12 } });
  await expect(bar).toBeVisible();
  await answer.getByTestId("code-block").first().click({ button: "right", position: { x: 3, y: 3 } });
  await expect.poll(selected).toBe(word);
  await page.getByTestId("code-block-menu-copy").click();
  await expect.poll(copied).not.toBe(word);

  await words.dblclick({ position: { x: 12, y: 12 } });
  await expect(bar).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(bar).toHaveCount(0);
  await expect.poll(selected).toBe("");
});

test("a pull request can be checked out at every width, by a button or from its menu", async ({ page, baseURL }) => {
  await linkedReview(page, baseURL!);
  await page.goto("/");
  await openReviewPage(page);
  const panel = page.getByTestId("pr-panel");
  const checkout = page.getByTestId("forge-start-thread");
  const places = new Set<string>();
  for (const width of [1800, 1280, 1120, 1000, 390]) {
    await page.setViewportSize({ width, height: 900 });
    await panel.getByTestId("pr-panel-options").click();
    const menu = page.getByRole("menu");
    await expect(menu).toHaveCount(1);
    await expect(checkout, `${width} px`).toHaveCount(1);
    places.add(await menu.getByTestId("forge-start-thread").count() ? "menu" : "button");
    await page.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
  }
  expect([...places].sort()).toEqual(["button", "menu"]);
});
