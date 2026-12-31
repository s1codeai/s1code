import { expect, test } from "nsh/test";
import { withinBudget } from "./collections";

test("a budget keeps the newest entries and drops every older one once it is spent", async () => {
  const kept = (...sizes: number[]) => withinBudget(sizes, (size) => size, 10);
  expect(kept(4, 6, 1)).toEqual([4, 6]);
  expect(kept(4, 7, 1)).toEqual([4]);
  expect(kept()).toEqual([]);
});
