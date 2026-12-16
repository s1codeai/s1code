import { expect, test } from "nsh/test";
import type { ScrollEvent } from "nsh";
import { followsEnd, jumpToEnd, jumpToMessage, readingOffset } from "./reading";

function scroll(y: number, height = 1000): ScrollEvent {
  return { offset: { x: 0, y }, size: { width: 400, height: 400 }, contentSize: { width: 400, height }, zoomScale: 1 };
}

test("a small upward scroll leaves follow until the reader returns to the end", () => {
  expect(followsEnd(undefined, scroll(588), true)).toBe(false);
  expect(followsEnd(scroll(600), scroll(588), true)).toBe(false);
  expect(followsEnd(scroll(588), scroll(588, 1500), false)).toBe(false);
  expect(followsEnd(scroll(588), scroll(598), false)).toBe(false);
  expect(followsEnd(scroll(588), scroll(600), false)).toBe(true);
  expect(followsEnd(scroll(600), scroll(600, 1032), true)).toBe(true);
  expect(followsEnd(scroll(600), scroll(600, 1000), false)).toBe(false);
});

test("streaming output follows when its first scroll is reported after the output grows", () => {
  expect(followsEnd(undefined, scroll(1), true, 400)).toBe(true);
});

test("streaming output ignores an offset past the old end but respects a reader scrolling up", () => {
  expect(followsEnd(scroll(1, 400), scroll(0), true, 400)).toBe(true);
  expect(followsEnd(scroll(601), scroll(600, 1500), true, 1000)).toBe(true);
  expect(followsEnd(scroll(601), scroll(589), true, 1000)).toBe(false);
  expect(followsEnd(scroll(589), scroll(589, 1500), false, 1000)).toBe(false);
  expect(followsEnd(scroll(589, 1500), scroll(1101, 1500), false, 1500)).toBe(true);
  expect(followsEnd(scroll(589), scroll(600, 1500), false, 1000)).toBe(true);
  expect(followsEnd(scroll(1101, 1500), scroll(600), true, 1500)).toBe(true);
});

test("scrolling up before the output reports its new end stops following even if another batch arrives", () => {
  expect(followsEnd(scroll(1, 400), scroll(589), true, 1000)).toBe(false);
  expect(followsEnd(scroll(1, 400), scroll(589, 1500), true, 1000)).toBe(false);
});

test("a reading keeps the last small step of a scroll the list does not report", () => {
  expect(readingOffset(510, { offset: 520, event: scroll(600) }, scroll(588))).toBe(508);
  expect(readingOffset(510, { offset: 520, event: scroll(634) }, scroll(588))).toBe(508);
  expect(readingOffset(510, { offset: 520, event: scroll(600, 1032) }, scroll(588))).toBe(510);
  expect(readingOffset(300, { offset: 520, event: scroll(600) }, scroll(588))).toBe(300);
  expect(readingOffset(510, undefined, scroll(588))).toBe(510);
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
