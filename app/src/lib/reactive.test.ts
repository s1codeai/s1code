import { signal } from "nsh";
import { expect, test } from "nsh/test";
import { bridged, released } from "./reactive";

test("a value read again after a short gap does not blink away", () => {
  const source = signal<string | null>("online");
  const gap = signal(false);
  const shown = bridged(source, gap);
  expect(shown()).toBe("online");
  gap.set(true);
  source.set(null);
  expect(shown()).toBe("online");
  source.set("restarted");
  gap.set(false);
  expect(shown()).toBe("restarted");
  source.set(null);
  expect(shown()).toBeNull();
});

test("a gap at the start hides nothing that is already known", () => {
  const source = signal("first");
  const shown = bridged(source, () => true);
  expect(shown()).toBe("first");
});

test("something just uncovered counts as covered until the delay has passed", () => {
  const covered = signal(false);
  const free = released(covered, 60_000);
  expect(free()).toBe(true);
  for (let round = 0; round < 2; round += 1) {
    covered.set(true);
    expect(free()).toBe(false);
    covered.set(false);
    expect(free()).toBe(false);
  }
});
