import { expect, type Locator, type Page } from "@playwright/test";
import { afterFirstRun, openSeededThread } from "./checkout";
import { call } from "./daemon";
import { scenarioTest as test } from "./scenarios";

const guide = "docs/markdown.md";

const drawn = ["Read line", "Nursery", "Record", "Waiting", "RECORD", "Read", "Valid", "survey", "Greenhouse", "Records", "Imports", "Frequent", "Autumn", "Result"];

async function show(scroller: Locator, target: Locator) {
  await expect(async () => {
    if (!await target.first().isVisible().catch(() => false)) {
      await scroller.hover();
      await scroller.page().mouse.wheel(0, 400);
    }
    await target.first().scrollIntoViewIfNeeded({ timeout: 500 });
  }).toPass();
}

async function readGuide(page: Page, body: Locator, scroller: Locator, pictures = true) {
  const text = (value: string) => body.getByText(value, { exact: false });
  await test.step("front matter is quiet code and never a heading", async () => {
    await expect(text("title: Import guide")).toBeVisible();
    await expect(body.getByRole("heading", { name: "title: Import guide" })).toHaveCount(0);
  });
  await test.step("an anchor link brings its heading to the top and a link back returns", async () => {
    const top = (await scroller.boundingBox())!.y;
    await body.getByRole("link", { name: "Formulas" }).click();
    const heading = body.getByRole("heading", { name: "Formulas" });
    await expect.poll(async () => (await heading.boundingBox())!.y - top).toBeLessThan(80);
    await expect(heading).toBeInViewport();
    await scroller.hover();
    await page.mouse.wheel(0, -40000);
    await body.getByRole("link", { name: "Notes" }).click();
    await body.getByRole("link", { name: "Back to the top" }).press("Enter");
    await expect(body.getByRole("heading", { name: "Import guide" })).toBeInViewport();
  });
  await test.step("shortcodes, footnotes and inline elements read as written", async () => {
    await expect(text("Short codes: 🚀 ✅ ⚠️ 👍 but not")).toBeVisible();
    await expect(text(":unknown_code:")).toBeVisible();
    await expect(text("Each record is a key, an equals sign and a value.")).toBeAttached();
  });
  await test.step("a drawing and pictures show, and a missing one keeps its name", async () => {
    await show(scroller, text("A picture that does not exist"));
    if (pictures) await expect(body.getByRole("img", { name: "Record flow", exact: true }).first()).toBeVisible();
    await expect(body.getByRole("img", { name: "Inline drawing", exact: true }).first()).toBeVisible();
  });
  await test.step("active content is text and never runs", async () => {
    await expect(text("<script>document.title = \"changed by Markdown\"</script>")).toBeAttached();
    await expect(body.getByRole("link", { name: /tour\.mp4$/ })).toBeAttached();
    await expect(body.getByRole("link", { name: "https://example.org/embedded" })).toBeAttached();
    await expect(page).not.toHaveTitle(/changed by Markdown/);
  });
  await test.step("every diagram kind draws and a broken one stays readable", async () => {
    const blocks = body.getByTestId("mermaid-block");
    await expect(blocks).toHaveCount(drawn.length + 1);
    for (const [index, word] of drawn.entries()) {
      const frame = blocks.nth(index).locator("iframe");
      await show(scroller, blocks.nth(index));
      await expect(frame).toHaveCSS("opacity", "1", { timeout: 15000 });
      await expect(frame.contentFrame().locator("#s1-diagram")).toContainText(word);
    }
    await show(scroller, blocks.last());
    await expect(blocks.last()).toContainText("this is not a diagram");
  });
}

test.describe("the same guide reads alike everywhere", () => {
  test.describe.configure({ timeout: 90000 });

  test("in the file panel", async ({ page }) => {
    await openSeededThread(page);
    await page.keyboard.press("ControlOrMeta+Shift+f");
    await page.getByTestId("file-dir-docs").click();
    await page.getByTestId(`file-tree-${guide}`).click();
    const file = page.getByTestId("file-markdown");
    await readGuide(page, file, file);
    await page.keyboard.press("Escape");
  });

  test("in an answer", async ({ page, startChat }) => {
    await startChat("render", `Render the guide answer=${guide}`);
    const answer = page.getByTestId("answer-row").filter({ visible: true }).last();
    await expect(page.getByTestId("copy-answer")).toBeAttached();
    const transcript = page.getByTestId("conversation");
    await transcript.hover();
    await page.mouse.wheel(0, -40000);
    await readGuide(page, answer, transcript, false);
  });

  test("in the files of a project", async ({ page, baseURL }) => {
    await afterFirstRun(page);
    await page.goto("/");
    await page.getByTestId(/^workspace-prj_/).first().hover();
    await page.getByTestId(/^workspace-new-prj_/).first().click();
    await page.getByTestId("workspace-menu-new-project").click();
    await page.getByTestId("new-workstream-name").locator("input").fill("Guides");
    await page.getByTestId("new-workstream-create").click();
    await expect(page.getByTestId("project-pane")).toBeVisible();
    const row = page.getByTestId("sidebar").locator('[data-testid^="thread-thr_"][aria-selected="true"]');
    const thread_id = (await row.getAttribute("data-testid"))!.slice("thread-".length);
    try {
      await page.getByTestId("project-tab-files").click();
      const picking = page.waitForEvent("filechooser");
      await page.getByTestId("project-files-add").click();
      await page.getByTestId("project-files-pick").click();
      await (await picking).setFiles(`../../scripts/sandbox-project/${guide}`);
      await page.getByTestId("project-file-markdown.md").click();
      const file = page.getByTestId("project-viewer").getByTestId("file-markdown");
      await readGuide(page, file, file, false);
    } finally {
      expect((await call(baseURL!, "thread.delete", { thread_id })).ok).toBe(true);
    }
  });
});
