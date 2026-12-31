import { expect, test } from "nsh/test";
import { agreed } from "./everyMachine";

test("machines agree on one value, or the rule reads as mixed", () => {
  expect(agreed([30, 30])).toEqual({ mixed: false, value: 30 });
  expect(agreed([30, 7])).toEqual({ mixed: true, value: undefined });
  expect(agreed([false, true])).toEqual({ mixed: true, value: undefined });
  expect(agreed([])).toEqual({ mixed: false, value: undefined });
});

test("a machine that never cleans up agrees with one that leaves the limit out", () => {
  expect(agreed([null, undefined]).mixed).toBe(false);
  expect(agreed([null, 30]).mixed).toBe(true);
});
