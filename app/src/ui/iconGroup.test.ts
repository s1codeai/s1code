import { expect, test } from "nsh/test";
import { rowHitSlop } from "./hitSlop";

test("adjacent icons stop their hit areas at the middle of the gap between them", () => {
  expect(rowHitSlop(10, 4, 4)).toEqual({ top: 10, right: 2, bottom: 10, left: 2 });
  expect(rowHitSlop(10, undefined, 4)).toEqual({ top: 10, right: 2, bottom: 10, left: 10 });
  expect(rowHitSlop(1, 4, 4)).toEqual({ top: 1, right: 1, bottom: 1, left: 1 });
  expect(rowHitSlop(0, 4, 4)).toEqual({ top: 0, right: 0, bottom: 0, left: 0 });
});
