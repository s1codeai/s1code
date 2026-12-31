import { expect, test } from "nsh/test";
import { dragRange, dropPlace, moved, offsetAt, pendingOrder } from "./reorder";

const sizes = [36, 36, 60, 36];

test("a held row takes the place of a neighbour once it covers more than half of it", () => {
  expect([0, 18, 19, 54, 66, 67].map((by) => dropPlace(sizes, 0, by))).toEqual([0, 0, 1, 1, 1, 2]);
  expect([-18, -19, -500].map((by) => dropPlace(sizes, 1, by))).toEqual([1, 0, 0]);
  expect(dropPlace(sizes, 3, 500)).toBe(3);
  expect(dragRange(sizes, 1)).toEqual({ min: -36, max: 96 });
});

test("the offsets while a row is held match the places after it is dropped", () => {
  for (const from of sizes.keys()) {
    for (const to of sizes.keys()) {
      const top = (list: readonly number[], index: number) => list.slice(0, index).reduce((sum, size) => sum + size, 0);
      const after = moved([...sizes.keys()], from, to);
      const landed = after.map((index) => sizes[index] ?? 0);
      expect(after.map((index) => top(sizes, index) + offsetAt(sizes, from, to, index))).toEqual(after.map((_, place) => top(landed, place)));
    }
  }
});

test("a chosen order shows until it is saved or the rows are no longer the same", () => {
  expect(pendingOrder(["b", "a"], ["a", "b"])).toEqual(["b", "a"]);
  expect(pendingOrder(["b", "a"], ["b", "a"])).toBeNull();
  expect(pendingOrder(["b", "a"], ["a", "b", "c"])).toBeNull();
  expect(pendingOrder(["b", "a"], ["a", "c"])).toBeNull();
  expect(pendingOrder(null, ["a"])).toBeNull();
});
