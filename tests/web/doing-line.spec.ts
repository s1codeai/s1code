import { expect, test, type Page } from "@playwright/test";
import { afterFirstRun } from "./checkout";
import { createProject, removeProjects } from "./projects";

test.use({ reducedMotion: "no-preference" });

test.beforeEach(({ page }) => afterFirstRun(page));

test.afterEach(({ baseURL }) => removeProjects(baseURL!));

type Frame = { at: number; work: string; turn: number; moving: boolean };

async function frames(page: Page, changes: number, ms: number): Promise<Frame[]> {
  return page.evaluate(([wanted, least]) => new Promise<Frame[]>((done) => {
    const seen: Frame[] = [];
    const look = (at: number) => {
      const line = [...document.querySelectorAll('[data-testid="status"]')].find((node) => node.getBoundingClientRect().width > 0);
      const stage = line?.querySelector('[aria-hidden="true"]');
      const part = stage?.querySelector<HTMLElement>('[style*="rotate"]');
      if (line && stage && part) {
        seen.push({
          at,
          work: line.getAttribute("aria-label") ?? "",
          turn: Number(/rotate\(([-\d.]+)deg/.exec(part.style.transform)?.[1]),
          moving: getComputedStyle(stage).opacity === "1",
        });
      }
      const changed = seen.filter((frame, index) => index > 0 && frame.work !== seen[index - 1]!.work).length;
      if (changed >= wanted! && at - (seen[0]?.at ?? at) >= least!) done(seen);
      else requestAnimationFrame(look);
    };
    requestAnimationFrame(look);
  }), [changes, ms]);
}

const WIDEST = 18;
const FASTEST = 0.0304;
const CYCLE_MS = 3000;

test("the icon of a working project plays through a change of work and stops for reduced motion", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Moving", "Open in under a second", "steer-compact");
  const seen = await frames(page, 1, CYCLE_MS * 1.5);
  expect(Math.max(...seen.map((frame) => Math.abs(frame.turn)))).toBeGreaterThan(WIDEST * 0.9);
  expect(seen.some((frame) => !frame.moving)).toBe(true);
  seen.slice(1).forEach((frame, index) => {
    const before = seen[index]!;
    const drawn = seen[index - 1] ?? before;
    expect(Math.abs(frame.turn - before.turn)).toBeLessThan(1 + FASTEST * (frame.at - drawn.at));
  });

  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect.poll(async () => (await frames(page, 0, 0))[0]!.moving).toBe(false);
  const still = await frames(page, 0, CYCLE_MS);
  expect(new Set(still.map((frame) => `${frame.moving} ${frame.turn}`))).toEqual(new Set(["false 0"]));
});
