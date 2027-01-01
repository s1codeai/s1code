import { expect, test, type Page } from "@playwright/test";
import { afterFirstRun } from "./checkout";
import { createProject, removeProjects } from "./projects";

test.use({ reducedMotion: "no-preference" });

test.beforeEach(({ page }) => afterFirstRun(page));

test.afterEach(({ baseURL }) => removeProjects(baseURL!));

type Frame = { column: number; pill: number; rail: number; panel: number | null };

async function frames(page: Page, press: string): Promise<Frame[]> {
  return page.evaluate((target) => new Promise<Frame[]>((done) => {
    const at = (id: string) => [...document.querySelectorAll(`[data-testid="${id}"]`)].find((node) => node.getBoundingClientRect().width > 0)?.getBoundingClientRect();
    const seen: Frame[] = [];
    const look = () => {
      const pill = at("workstream-pill")!;
      seen.push({ column: at("composer-bar")!.left, pill: pill.left + pill.width / 2, rail: at("nav-strip")!.left, panel: at("project-side")?.left ?? null });
      if (seen.length === 1) document.querySelector<HTMLElement>(`[data-testid="${target}"]`)!.click();
      if (seen.length < 45) requestAnimationFrame(look);
      else done(seen);
    };
    look();
  }), press);
}

const steps = (places: number[]) => places.slice(1).map((place, index) => place - places[index]!);

test("the right side of a project slides out and in without a jump, and the message rail stays where it is", async ({ page, baseURL }) => {
  await page.setViewportSize({ width: 1600, height: 900 });
  await createProject(page, baseURL!, "Motion", "Open in under a second");
  for (const text of ["First", "Second", "Third"]) {
    await page.getByTestId("composer-input").locator("textarea").fill(text);
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("conversation").getByText(text, { exact: true })).toBeVisible();
  }
  const strip = page.getByTestId("nav-strip");
  await expect(strip).toBeVisible();
  const box = (await strip.boundingBox())!;
  expect(Math.abs(box.y + box.height / 2 - 450)).toBeLessThan(1);

  const width = (await page.getByTestId("project-side").boundingBox())!.width;
  for (const press of ["project-side-close", "workstream-pill"]) {
    const seen = await frames(page, press);
    const way = press === "project-side-close" ? 1 : -1;
    for (const places of [seen.map((frame) => frame.column), seen.map((frame) => frame.pill)]) {
      expect(Math.abs(places.at(-1)! - places[0]!)).toBeGreaterThan(width / 3);
      for (const step of steps(places)) {
        expect(step * way).toBeGreaterThanOrEqual(-1);
        expect(Math.abs(step)).toBeLessThan(width / 4);
      }
    }
    expect(new Set(seen.map((frame) => Math.round(frame.rail))).size).toBe(1);
    expect(seen.filter((frame) => frame.panel !== null).length).toBeGreaterThan(8);
  }
});

test("a pointed tab of a project keeps its distance from the chosen one", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Tabs");
  const chosen = (await page.getByTestId("project-tab-feed").boundingBox())!;
  const next = (await page.getByTestId("project-tab-files").boundingBox())!;
  expect(next.x - chosen.x - chosen.width).toBe(3);
});
