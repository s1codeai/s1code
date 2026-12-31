import { expect, test, type Page } from "@playwright/test";
import { openSeededThread, selectSeededThread } from "./checkout";
import { linkedReview, openReviewPage } from "./review";

const paragraphs = (count: number) => Array.from({ length: count }, (_, index) => `Paragraph ${index + 1} explains one more part of the change.`).join("\n\n");
const more = (page: Page) => page.getByTestId("pr-panel").getByTestId("pr-read-more");
const folded = "Show more";
const unfolded = "Show less";

async function openPanel(page: Page) {
  await page.getByTestId("details-links").click();
  await page.getByTestId("details-pr-open").click();
  await expect(page.getByTestId("pr-description")).toBeVisible();
}

const places = {
  panel: async (page: Page) => { await openSeededThread(page); await openPanel(page); },
  "review page": async (page: Page) => { await page.goto("/"); await openReviewPage(page); },
};

const refreshes = {
  panel: async (page: Page, review: Awaited<ReturnType<typeof linkedReview>>) => {
    review.push();
    await expect(page.getByTestId("pr-title")).toHaveText("Validate every marker");
  },
  "review page": async (page: Page) => {
    await page.getByTestId("forge-refresh").click();
    await expect(page.getByRole("button", { name: "Validate every marker", exact: true })).toBeVisible();
  },
};

for (const place of ["panel", "review page"] as const) {
  const open = places[place];
  test(`an opened description stays open through a refresh (${place})`, async ({ page, baseURL }) => {
    const review = await linkedReview(page, baseURL!);
    review.body = paragraphs(60);
    await open(page);
    await expect(more(page)).toHaveText(folded);
    await more(page).click();
    await expect(more(page)).toHaveText(unfolded);
    review.snapshot.title = "Validate every marker";
    review.snapshot.comment_count = 1;
    await refreshes[place](page, review);
    await expect(more(page)).toHaveText(unfolded);
    await page.getByTestId("pr-tab-changes").click();
    await page.getByTestId("pr-tab-summary").click();
    await expect(more(page)).toHaveText(unfolded);
  });

  test(`a running check turns, counts up and settles without a press (${place})`, async ({ page, baseURL }) => {
    await page.clock.install();
    const start = await page.evaluate(() => Date.now());
    const review = await linkedReview(page, baseURL!, start);
    review.checks = [{ name: "build", status: "pending", run_id: "build", started_at: review.at(65) }];
    await open(page);
    const checks = page.getByTestId("pr-checks");
    if (await page.getByTestId("pr-checks-toggle").getAttribute("aria-expanded") !== "true") await page.getByTestId("pr-checks-toggle").click();
    await expect(checks.getByTestId("pr-check-running")).toHaveCount(2);
    await expect(checks.getByTestId("pr-check-elapsed")).toHaveText(/^1m/);
    await page.clock.runFor(60_000);
    await expect(checks.getByTestId("pr-check-elapsed")).toHaveText(/^2m/);
    await page.clock.runFor(400_000);
    Object.assign(review.checks[0]!, { status: "success", completed_at: review.at(-3) });
    review.snapshot.checks_state = "passing";
    await page.clock.runFor(60_000);
    await expect(checks.getByTestId("pr-check-running")).toHaveCount(0);
    await expect(checks).toContainText("1 of 1 checks passed");
    await expect(checks).toContainText("1m 08s");
  });
}

test("an opened description survives another tab, another chat and another pull request", async ({ page, baseURL }) => {
  const review = await linkedReview(page, baseURL!);
  review.body = paragraphs(60);
  await openSeededThread(page);
  await openPanel(page);
  await more(page).click();
  await expect(more(page)).toHaveText(unfolded);
  await page.getByTestId("nav-new").click();
  await expect(page.getByTestId("pr-panel")).toHaveCount(0);
  await selectSeededThread(page);
  await expect(more(page)).toHaveText(unfolded);
});

test("only a description longer than the page folds, and the width decides again", async ({ page, baseURL }) => {
  const review = await linkedReview(page, baseURL!);
  const sentence = "Every worker reads the marker, so a second write is refused before the first reader starts and nothing is lost. ";
  review.body = Array.from({ length: 14 }, () => sentence).join("\n\n");
  await page.goto("/");
  await openReviewPage(page);
  const description = page.getByTestId("pr-description");
  const height = async () => (await description.boundingBox())!.height;
  await expect(description).toBeVisible();
  const visible = (await page.getByTestId("pr-panel").getByTestId("pr-summary").boundingBox())!.height;
  await expect.poll(height).toBeGreaterThan(360);
  await expect.poll(height).toBeLessThan(visible);
  await expect(more(page)).toHaveCount(0);
  await page.setViewportSize({ width: 900, height: 800 });
  await expect(more(page)).toHaveText(folded);
  await expect.poll(height).toBeGreaterThan(visible);
  await page.setViewportSize({ width: 1200, height: 800 });
  await expect(more(page)).toHaveCount(0);
});

test("the selected tab is underlined exactly under its words", async ({ page, baseURL }) => {
  await linkedReview(page, baseURL!);
  await page.goto("/");
  await page.getByTestId("nav-review").click();
  for (const name of ["review-all", "review-pull-requests", "review-issues"]) {
    await page.getByTestId(name).click();
    await expect(page.getByTestId(name)).toHaveAttribute("aria-selected", "true");
    await expect.poll(() => page.getByTestId(name).evaluate((tab) => {
      const words = document.createRange();
      words.selectNodeContents(tab.firstElementChild!);
      const [text, line] = [words.getBoundingClientRect(), tab.lastElementChild!.getBoundingClientRect()];
      return Math.max(Math.abs(line.left - text.left), Math.abs(line.right - text.right));
    })).toBeLessThan(1);
  }
});

