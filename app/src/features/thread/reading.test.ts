import { expect, test } from "nsh/test";
import type { ScrollEvent } from "nsh";
import { followsEnd, jumpToEnd, jumpToMessage, outputFloor } from "./reading";

function scroll(y: number, height = 1000): ScrollEvent {
  return { offset: { x: 0, y }, size: { width: 400, height: 400 }, contentSize: { width: 400, height }, zoomScale: 1 };
}

test("the first layout follows output and tail truncation cannot move a paused reader", () => {
  expect(outputFloor(undefined, scroll(0), undefined)).toBeUndefined();
  const end = scroll(600);
  const paused = scroll(588);
  expect(outputFloor(undefined, paused, undefined)).toBe(1000);
  expect(outputFloor(undefined, end, undefined)).toBeUndefined();
  const floor = outputFloor(end, paused, undefined);
  expect(floor).toBe(1000);
  expect(outputFloor(paused, scroll(588, 950), floor)).toBe(floor);
  expect(outputFloor(paused, scroll(588, 1100), floor)).toBe(floor);
  expect(outputFloor(paused, end, floor)).toBeUndefined();
});

test("a small upward scroll leaves follow until the reader returns to the end", () => {
  expect(followsEnd(undefined, scroll(588), true)).toBe(false);
  expect(followsEnd(scroll(600), scroll(588), true)).toBe(false);
  expect(followsEnd(scroll(588), scroll(588, 1500), false)).toBe(false);
  expect(followsEnd(scroll(588), scroll(598), false)).toBe(false);
  expect(followsEnd(scroll(588), scroll(600), false)).toBe(true);
  expect(followsEnd(scroll(600), scroll(600, 1032), true)).toBe(true);
  expect(followsEnd(scroll(600), scroll(600, 1000), false)).toBe(false);
});

test("long navigation jumps only animate the approach and reduced motion lands directly", () => {
  const requests: unknown[] = [];
  const record = (value: unknown) => requests.push(value);
  const list = { scrollToIndex: record, scrollToOffset: record, scrollToEnd: record };
  const visible = { first: 30, last: 34 };
  jumpToMessage(list, 0, visible, 400, true);
  expect(requests.splice(0)).toEqual([{ index: 0, viewOffset: -188, animated: false }, { index: 0, viewOffset: 12, animated: true }]);
  jumpToMessage(list, 60, visible, 700, true);
  expect(requests.splice(0)).toEqual([{ index: 60, viewOffset: 252, animated: false }, { index: 60, viewOffset: 12, animated: true }]);
  jumpToMessage(list, 35, visible, 400, true);
  expect(requests.splice(0)).toEqual([{ index: 35, viewOffset: 12, animated: true }]);
  jumpToMessage(list, 29, visible, 400, true, { index: 30, offset: 940 });
  expect(requests.splice(0)).toEqual([{ index: 29, viewOffset: -188, animated: false }, { index: 29, viewOffset: 12, animated: true }]);
  jumpToMessage(list, 0, visible, 400, false);
  expect(requests.splice(0)).toEqual([{ index: 0, viewOffset: 12, animated: false }]);
  jumpToEnd(list, scroll(0), true);
  expect(requests.splice(0)).toEqual([{ offset: 400, animated: false }, { animated: true }]);
  jumpToEnd(list, scroll(0), false);
  expect(requests).toEqual([{ animated: false }]);
});
