import { expect, test } from "nsh/test";
import { pacedMounts } from "./pacedMounts";

function manualFrames() {
  let queued: (() => void) | undefined;
  let late: (() => void) | undefined;
  return {
    turn: { frame: (run: () => void) => { queued = run; }, waiting: () => queued !== undefined },
    settle: { after: (_ms: number, run: () => void) => { late = run; }, cancel: () => { late = undefined; } },
    frame() { const run = queued; queued = undefined; run?.(); },
    rest() { const run = late; late = undefined; run?.(); },
  };
}

const shown = (bodies: (() => boolean)[]) => bodies.map((ready) => ready());

test("one file body is built per frame, the first at once", () => {
  const clock = manualFrames();
  const mounts = pacedMounts(clock);
  const bodies = [mounts.claim(), mounts.claim(), mounts.claim()];
  expect(shown(bodies)).toEqual([true, false, false]);
  clock.frame();
  expect(shown(bodies)).toEqual([true, true, false]);
  clock.frame();
  expect(shown(bodies)).toEqual([true, true, true]);
  clock.frame();
  expect(mounts.claim()()).toBe(true);
});

test("a fling builds nothing until it slows down or stops", () => {
  const clock = manualFrames();
  const mounts = pacedMounts(clock);
  mounts.scrolled(0, 0);
  mounts.scrolled(600, 16);
  mounts.scrolled(1200, 32);
  const passing = mounts.claim();
  clock.frame();
  expect(passing()).toBe(false);
  mounts.scrolled(1210, 48);
  clock.frame();
  expect(passing()).toBe(true);
  mounts.scrolled(2000, 64);
  mounts.scrolled(2800, 80);
  clock.frame();
  const last = mounts.claim();
  clock.frame();
  expect(last()).toBe(false);
  clock.rest();
  clock.frame();
  expect(last()).toBe(true);
});

test("a single jump to a file does not hold its body back", () => {
  const clock = manualFrames();
  const mounts = pacedMounts(clock);
  mounts.scrolled(0, 0);
  mounts.scrolled(9000, 16);
  expect(mounts.claim()()).toBe(true);
  mounts.scrolled(9002, 32);
  clock.frame();
  expect(mounts.claim()()).toBe(true);
});
