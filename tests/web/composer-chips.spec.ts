import { expect, type Page } from "@playwright/test";
import { scenarioTest as test } from "./scenarios";

const option = (page: Page) => page.getByTestId("question-option").first();

async function refuse(page: Page, refused: string) {
  const answers = { refuse: true, sent: 0 };
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op } = JSON.parse(String(data));
      if (op !== refused) return server.send(data);
      answers.sent += 1;
      if (!answers.refuse) return server.send(data);
      route.send(JSON.stringify({ id, ok: false, error: { code: "server_busy" } }));
    });
  });
  return answers;
}

test("a folded question becomes a chip, leaves the input for chat and opens again", async ({ page, startChat }) => {
  await startChat("question", "Fold the question");
  const dock = page.getByTestId("question-dock");
  const chip = page.getByTestId("question-chip");
  const input = page.getByTestId("composer-input").locator("textarea");
  await expect(dock).toBeVisible({ timeout: 15000 });
  await expect(chip).toHaveCount(0);
  await input.fill("My own answer");
  await page.getByTestId("question-toggle").click();
  await expect(dock).toHaveCount(0);
  await expect(chip).toHaveAccessibleName("Answer 2");
  await expect(page.getByTestId("composer-input")).not.toContainText("My own answer");
  await input.fill("A message for later");
  await page.getByTestId("send").click();
  await expect(page.getByTestId("queued-message").filter({ visible: true })).toContainText(["A message for later"]);
  await chip.click();
  await expect(dock).toBeVisible();
  await expect(chip).toHaveCount(0);
  await expect(page.getByTestId("composer-input")).toContainText("My own answer");
});

test("a refused answer keeps the card, turns the button red and can be sent again", async ({ page, startChat }) => {
  const answers = await refuse(page, "question.answer");
  await startChat("question", "Refuse the answer once");
  const submit = page.getByTestId("question-submit");
  await expect(page.getByTestId("question-dock")).toBeVisible({ timeout: 15000 });
  await expect(submit).toHaveText("Next");
  await expect(option(page)).toBeEnabled();
  await option(page).click();
  await submit.click();
  await expect(page.getByTestId("question-text")).toHaveText("What else should the tests cover?");
  await expect(submit).toHaveText("Submit");
  await page.getByTestId("composer-input").locator("textarea").fill("Empty files");
  await submit.click();
  await expect.poll(() => answers.sent).toBe(1);
  await expect(page.getByTestId("question-dock")).toBeVisible();
  await expect(submit).toHaveText("Submit");
  await page.getByTestId("thread-title").hover();
  await submit.hover();
  await expect(page.getByText("The host is busy", { exact: false }).filter({ visible: true })).toBeVisible();
  answers.refuse = false;
  await submit.click();
  await expect(page.getByTestId("question-dock")).toHaveCount(0);
  await expect(page.getByTestId("conversation")).toContainText("Answer: Unicode, Empty files");
});

test("a question that arrives while typing waits in a chip until the draft is cleared", async ({ page, startChat }) => {
  const held = Promise.withResolvers<() => void>();
  let holding = true;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    const waiting: (string | Buffer)[] = [];
    server.onMessage((data) => {
      if (holding && (waiting.length > 0 || String(data).includes("Which parser cases"))) {
        waiting.push(data);
        held.resolve(() => {
          holding = false;
          for (const entry of waiting) route.send(entry);
        });
        return;
      }
      route.send(data);
    });
  });
  await startChat("question", "Ask while I type");
  const release = await held.promise;
  const input = page.getByTestId("composer-input").locator("textarea");
  await input.fill("Half a thought");
  release();
  await expect(page.getByTestId("question-chip")).toHaveAccessibleName("Answer 2");
  await expect(page.getByTestId("question-dock")).toHaveCount(0);
  await expect(page.getByTestId("composer-input")).toContainText("Half a thought");
  await input.press("ControlOrMeta+a");
  await input.press("Backspace");
  await expect(page.getByTestId("question-dock")).toBeVisible();
  await expect(page.getByTestId("question-chip")).toHaveCount(0);
});

test("stopping the turn under an open question moves the unsent answer into the draft", async ({ page, startChat }) => {
  await startChat("question", "Stop under the question");
  await expect(page.getByTestId("question-dock")).toBeVisible({ timeout: 15000 });
  await page.getByTestId("composer-input").locator("textarea").fill("Keep these words");
  await page.getByTestId("stop").click();
  await expect(page.getByTestId("question-dock")).toHaveCount(0);
  await expect(page.getByTestId("question-chip")).toHaveCount(0);
  await expect(page.getByTestId("composer-input")).toContainText("Keep these words");
  await expect(page.getByTestId("send")).toBeEnabled();
});

test("a refused decision leaves the approval open and the next one confirms it", async ({ page, startChat }) => {
  const decisions = await refuse(page, "permission.resolve");
  await startChat("approvals", "Refuse the decision once");
  const allow = page.getByTestId("approval-once");
  await expect(allow).toBeEnabled({ timeout: 15000 });
  await allow.click();
  await expect.poll(() => decisions.sent).toBe(1);
  await expect(allow).toBeEnabled();
  await expect(allow).toHaveAccessibleDescription(/The host is busy/);
  decisions.refuse = false;
  await allow.click();
  await expect(page.getByTestId("question-chip")).toHaveText("Allowed");
  await expect(page.getByTestId("question-chip")).toHaveCount(0);
});
