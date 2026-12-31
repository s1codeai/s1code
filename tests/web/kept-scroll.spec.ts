import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { basename, join } from "node:path";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { activeCheckout, openSeededThread, selectSeededThread } from "./checkout";
import { call } from "./daemon";

const settled = async (line: Locator) => {
  let last = NaN;
  await expect.poll(async () => {
    const y = (await line.boundingBox())?.y ?? NaN;
    const still = Math.abs(y - last) < 1;
    last = y;
    return still;
  }).toBe(true);
  return last;
};

const wheelTo = async (page: Page, area: Locator, line: Locator, y = 300) => {
  await area.hover({ position: { x: 120, y } });
  await expect(async () => {
    await page.mouse.wheel(0, 300);
    await expect(line).toBeInViewport({ timeout: 80 });
  }).toPass({ intervals: [20] });
  return settled(line);
};

const numbered = (name: string, count: number) => Array.from({ length: count }, (_, index) => `${name} line ${index + 1}`).join("\n") + "\n";

test("files and changes come back where they were left", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  const collapse = async (files_collapsed: boolean) => expect((await call(origin, "settings.update", { diff: { files_collapsed } })).ok).toBe(true);
  await openSeededThread(page);
  const root = await activeCheckout(page, origin);
  const fixture = await mkdtemp(join(root, "a-kept-scroll-"));
  const folder = basename(fixture);
  const id = (name: string) => page.getByTestId(name).filter({ visible: true });
  const text = (area: Locator, value: string) => area.getByText(value, { exact: true }).first();
  const reopen = async () => {
    await id("close-workbench").click();
    await expect(page.getByTestId("workbench")).toHaveCount(0);
    await id("toggle-workbench").click();
  };
  const elsewhere = async (kind: string, back: string) => {
    await id("workbench-add-trigger").click();
    await id(`add-${kind}`).click();
    await expect(id(back)).toHaveCount(0);
  };
  try {
    await collapse(false);
    await mkdir(join(fixture, "many"));
    await Promise.all([
      writeFile(join(fixture, "code.txt"), numbered("code", 400)),
      writeFile(join(fixture, "notes.md"), Array.from({ length: 120 }, (_, index) => `Paragraph ${index + 1}`).join("\n\n")),
      ...Array.from({ length: 50 }, (_, index) => writeFile(join(fixture, "many", `item-${String(index).padStart(2, "0")}.txt`), numbered(`item ${index}`, 3))),
    ]);
    await id("toggle-workbench").click();
    await id("launch-files").click();
    await id(`file-dir-${folder}`).click();
    await id(`file-dir-${folder}/many`).click();
    const entry = id(`file-tree-${folder}/many/item-45.txt`);
    const tree = await wheelTo(page, id("files-tree-scroll"), entry);
    await reopen();
    await expect.poll(async () => (await entry.boundingBox())?.y).toBeCloseTo(tree, 0);
    await id("nav-settings").click();
    await id("settings-back").click();
    await expect.poll(async () => (await entry.boundingBox())?.y).toBeCloseTo(tree, 0);

    await id("files-filter").getByRole("textbox").fill("code.txt");
    await id(`file-hit-${folder}/code.txt`).click();
    const line = text(id("file-text"), "code line 200");
    const code = await wheelTo(page, id("file-text"), line);
    await reopen();
    await expect.poll(async () => (await line.boundingBox())?.y).toBeCloseTo(code, 0);

    await id("files-filter").getByRole("textbox").fill("notes.md");
    await id(`file-hit-${folder}/notes.md`).click();
    const paragraph = text(id("file-markdown"), "Paragraph 60");
    const prose = await wheelTo(page, id("file-markdown"), paragraph);
    await id("files-back").click();
    await expect.poll(async () => (await line.boundingBox())?.y).toBeCloseTo(code, 0);
    await id("files-forward").click();
    await expect.poll(async () => (await paragraph.boundingBox())?.y).toBeCloseTo(prose, 0);

    await elsewhere("changes", "files-panel");
    const diff = id("workbench-diff");
    const changed = text(diff, "code line 150");
    const long = await wheelTo(page, diff, changed);
    await reopen();
    await expect.poll(async () => (await changed.boundingBox())?.y).toBeCloseTo(long, 0);
    const small = id(`diff-file-${folder}/many/item-30.txt`);
    let list = await wheelTo(page, diff, small, 14);
    for (const further of [0, 40, 40]) {
      if (further) {
        const before = list;
        await diff.hover({ position: { x: 120, y: 14 } });
        await page.mouse.wheel(0, further);
        await expect.poll(async () => (await small.boundingBox())?.y).toBeLessThan(before - further / 2);
        list = await settled(small);
      }
      await reopen();
      await expect.poll(async () => (await small.boundingBox())?.y).toBeCloseTo(list, 0);
    }
    await elsewhere("files", "diff-panel");
    await elsewhere("changes", "files-panel");
    await expect.poll(async () => (await small.boundingBox())?.y).toBeCloseTo(list, 0);
    await id("nav-new").click();
    await expect(id("new-input")).toBeVisible();
    await selectSeededThread(page);
    await expect.poll(async () => (await small.boundingBox())?.y).toBeCloseTo(list, 0);
  } finally {
    await collapse(true);
    await rm(fixture, { recursive: true });
  }
});

test("the changes tree stays the same tree when the panel gets narrow and wide again", async ({ page, baseURL }) => {
  await openSeededThread(page);
  const root = await activeCheckout(page, baseURL ?? "");
  const fixture = await mkdtemp(join(root, "a-tree-width-"));
  const id = (name: string) => page.getByTestId(name).filter({ visible: true });
  try {
    await Promise.all(Array.from({ length: 60 }, (_, index) =>
      writeFile(join(fixture, `item-${String(index).padStart(2, "0")}.txt`), numbered(`item ${index}`, 2))));
    await id("toggle-workbench").click();
    await id("launch-changes").click();
    await expect(id("workbench-diff")).toBeVisible();
    await id("maximize-workbench").click();
    await id("diff-tree-toggle").click();
    const entry = id(`diff-tree-${basename(fixture)}/item-45.txt`);
    const place = await wheelTo(page, id("diff-tree"), entry);
    await id("diff-tree").evaluate((element) => element.setAttribute("data-first", "true"));
    await id("maximize-workbench").click();
    await expect(page.getByTestId("diff-tree")).toBeHidden();
    await id("maximize-workbench").click();
    await expect(id("diff-tree")).toHaveAttribute("data-first", "true");
    await expect.poll(async () => (await entry.boundingBox())?.y).toBeCloseTo(place, 0);
    await id("maximize-workbench").click();
    await id("diff-tree-toggle").click();
    await expect(id("diff-tree-overlay")).toBeVisible();
    await entry.click();
    await expect(page.getByTestId("diff-tree")).toBeHidden();
    await expect(id("workbench-diff").getByText("item 45 line 1", { exact: true })).toBeInViewport();
  } finally {
    await rm(fixture, { recursive: true });
  }
});

test("a link to a line wins over the place the file was left at", async ({ page }) => {
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op !== "workspace.file.read" || params.path !== "code.txt") return server.send(data);
      const text = numbered("code", 400);
      route.send(JSON.stringify({ id, ok: true, result: { path: "code.txt", text, size_bytes: text.length } }));
    });
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (frame.result?.mode === "snapshot" && frame.result.turns?.length) {
        const { turn_id, started_at, ended_at } = frame.result.turns[0];
        const item = { turn_id, status: "completed", created_at: started_at, updated_at: ended_at ?? started_at };
        frame.result.items = [
          { ...item, item_id: "itm_ask", kind: "user_msg", text: "Where is it?" },
          { ...item, item_id: "itm_links", kind: "agent_msg", text: "Start at [early](code.txt#L40), then see [late](code.txt#L300)." },
        ];
      }
      route.send(JSON.stringify(frame));
    });
  });
  await openSeededThread(page);
  const chat = page.getByTestId("conversation");
  const file = page.getByTestId("file-text");
  const line = (n: number) => file.getByText(`code line ${n}`, { exact: true });
  const link = (name: string) => chat.getByText(name, { exact: true });
  await link("late").click();
  await expect(line(300)).toBeInViewport();
  await link("early").click();
  await expect(line(40)).toBeInViewport();
  await wheelTo(page, file, line(150));
  await page.getByTestId("close-workbench").click();
  await expect(file).toHaveCount(0);
  await page.getByTestId("toggle-workbench").click();
  await expect(line(150)).toBeInViewport();
  await link("early").click();
  await expect(line(40)).toBeInViewport();
});

test("each diff scope keeps its own place without rebuilding the file", async ({ page, baseURL }) => {
  await openSeededThread(page);
  const root = await activeCheckout(page, baseURL ?? "");
  const fixture = await mkdtemp(join(root, "a-scope-place-"));
  const id = (name: string) => page.getByTestId(name).filter({ visible: true });
  const pick = async (scope: string) => {
    await id("diff-scope-trigger").click();
    await id(`diff-scope-${scope}`).click();
    await expect(page.getByTestId(`diff-scope-${scope}`)).toHaveCount(0);
  };
  try {
    await writeFile(join(fixture, "code.txt"), numbered("scope", 200));
    await id("toggle-workbench").click();
    await id("launch-changes").click();
    const diff = id("workbench-diff");
    const line = (n: number) => diff.getByText(`scope line ${n}`, { exact: true }).filter({ visible: true });
    await expect(line(1)).toBeVisible();
    const first = await line(1).elementHandle();
    await pick("uncommitted");
    await expect(id("diff-totals")).toBeVisible();
    await expect(line(1)).toBeInViewport();
    await expect.poll(() => first!.evaluate((node) => node.isConnected)).toBe(true);
    await pick("base");
    const left = await wheelTo(page, diff, line(100));
    await pick("uncommitted");
    await expect(line(1)).toBeInViewport();
    await pick("base");
    await expect.poll(async () => (await line(100).boundingBox())?.y).toBeCloseTo(left, 0);
  } finally {
    await rm(fixture, { recursive: true });
  }
});
