import { computed } from "nsh";
import { expect, test } from "nsh/test";
import { horizontalMeasurements } from "./layout";

test("a selection measures only its own horizontal slot, including a later resize", () => {
  const positions = horizontalMeasurements();
  const bounds = (x: number) => ({ origin: { x, y: 0 }, size: { width: 42, height: 28 } });
  let reads = 0;
  const current = computed(() => {
    reads++;
    return positions.get("current")?.x;
  });
  expect(current()).toBeUndefined();
  positions.measure("current", bounds(4));
  expect(current()).toBe(4);
  const initial = reads;
  for (let i = 0; i < 200; i++) positions.measure(String(i), bounds(i * 12));
  positions.measure("current", bounds(4));
  expect(current()).toBe(4);
  expect(reads).toBe(initial);
  positions.measure("current", bounds(16));
  expect(current()).toBe(16);
  expect(positions.get("199")?.x).toBe(2388);
});
