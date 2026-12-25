import { signal } from "nsh";
import { expect, test } from "nsh/test";
import { bridged } from "./reactive";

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
