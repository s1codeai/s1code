import { expect, test, type Page } from "@playwright/test";
import { changesTo } from "./changes";
import { afterFirstRun } from "./checkout";
import { firstTurnEnded } from "./daemon";
import { daemonToUpdate } from "./outage";
import { createProject, removeProjects } from "./projects";

test.use({ reducedMotion: "no-preference" });

test.beforeEach(({ page }) => afterFirstRun(page));

test.afterEach(({ baseURL }) => removeProjects(baseURL!));

type Frame = { due: number; ran: number; column: number; pill: number; rail: number; panel: number | null };

async function frames(page: Page, press: string): Promise<Frame[]> {
  return page.evaluate((target) => new Promise<Frame[]>((done) => {
    const at = (id: string) => [...document.querySelectorAll(`[data-testid="${id}"]`)].find((node) => node.getBoundingClientRect().width > 0)?.getBoundingClientRect();
    const seen: Frame[] = [];
    const look = (due: number) => {
      const pill = at("workstream-pill")!;
      seen.push({ due, ran: performance.now(), column: at("composer-bar")!.left, pill: pill.left + pill.width / 2, rail: at("nav-strip")!.left, panel: at("project-side")?.left ?? null });
      if (seen.length === 1) document.querySelector<HTMLElement>(`[data-testid="${target}"]`)!.click();
      if (seen.length < 45) requestAnimationFrame(look);
      else done(seen);
    };
    requestAnimationFrame(look);
  }), press);
}

const SLIDE_MS = 300;
const STEEPEST = 0.8 / 0.22;

function steps(seen: Frame[], place: (frame: Frame) => number) {
  const fastest = Math.abs(place(seen.at(-1)!) - place(seen[0]!)) * STEEPEST / SLIDE_MS;
  return seen.slice(1).map((frame, index) => {
    const before = seen[index]!;
    const drawn = seen[index - 1] ?? before;
    return { by: place(frame) - place(before), onTime: fastest * (frame.ran - drawn.due), handedOver: fastest * (before.ran - before.due) };
  });
}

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
  await expect.poll(async () => {
    const box = (await strip.boundingBox())!;
    return Math.abs(box.y + box.height / 2 - 450);
  }).toBeLessThan(1);

  const width = (await page.getByTestId("project-side").boundingBox())!.width;
  for (const press of ["project-side-close", "workstream-pill"]) {
    const seen = await frames(page, press);
    const way = press === "project-side-close" ? 1 : -1;
    for (const place of [(frame: Frame) => frame.column, (frame: Frame) => frame.pill]) {
      expect(Math.abs(place(seen.at(-1)!) - place(seen[0]!))).toBeGreaterThan(width / 3);
      for (const { by, onTime, handedOver } of steps(seen, place)) {
        expect(by * way).toBeGreaterThanOrEqual(-1 - handedOver);
        expect(by * way).toBeLessThan(Math.max(width / 4, onTime));
      }
    }
    expect(new Set(seen.map((frame) => Math.round(frame.rail))).size).toBe(1);
    const shown = seen.filter((frame) => frame.panel !== null);
    expect(shown.at(-1)!.due - shown[0]!.due).toBeGreaterThan(SLIDE_MS * 0.4);
  }
});

test("a pointed tab of a project keeps its distance from the chosen one", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Tabs");
  const chosen = (await page.getByTestId("project-tab-feed").boundingBox())!;
  const next = (await page.getByTestId("project-tab-files").boundingBox())!;
  expect(next.x - chosen.x - chosen.width).toBe(3);
});

const middles = (ids: Record<string, string>) => Object.fromEntries(Object.entries(ids).map(([name, id]) => {
  const box = [...document.querySelectorAll(`[data-testid="${id}"]`)].find((node) => node.getClientRects().length > 0)?.getBoundingClientRect();
  return [name, box && box.top + box.height / 2];
}));

test("an update leaves the message box of a project and the foot of the sidebar where they are", async ({ page, baseURL }) => {
  const daemon = await daemonToUpdate(page);
  await firstTurnEnded(baseURL!, await createProject(page, baseURL!, "Steady"));
  const update = page.getByTestId("sidebar-updates");
  const labelled = (label: string) => expect(update).toHaveAccessibleName(label);
  await labelled("Update all");
  const seen = await changesTo(page, middles, { message: "composer-bar", settings: "nav-settings" });
  await update.click();
  await labelled("Downloading…");
  daemon.fail();
  await labelled("Retry");
  await update.click();
  await labelled("Downloading…");
  daemon.finish();
  await labelled("Restart and update");
  await update.click();
  await labelled("Restarting…");
  await daemon.restart();
  await expect(page.getByTestId("updates-updated")).toBeVisible();
  await expect.poll(seen).toHaveLength(1);
});
