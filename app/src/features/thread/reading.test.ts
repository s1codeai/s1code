import { expect, test } from "nsh/test";
import { batch, signal, type ScrollEvent } from "nsh";
import type { Row } from "./rows";
import { followsEnd, jumpToEnd, jumpToMessage, openingRowSize, outputFloor, readingOffset, returnTo, rowText, shiftWithinRow } from "./reading";

function scroll(y: number, height = 1000): ScrollEvent {
  return { offset: { x: 0, y }, size: { width: 400, height: 400 }, contentSize: { width: 400, height }, zoomScale: 1 };
}

test("a recycled row past the end keeps its text until rebound, including a missing or empty replacement", () => {
  const bound = signal(true);
  const body = signal<string | undefined>("First");
  let reads = 0;
  const text = rowText(bound, () => {
    reads++;
    return body();
  });
  expect(text()).toBe("First");
  batch(() => { body.set(undefined); bound.set(false); });
  expect(text()).toBe("First");
  body.set("Second");
  expect(text()).toBe("First");
  expect(reads).toBe(1);
  bound.set(true);
  expect(text()).toBe("Second");
  body.set("Restored after reconnect");
  expect(text()).toBe("Restored after reconnect");
  body.set("");
  expect(text()).toBe("");
  body.set("Third");
  expect(text()).toBe("Third");
  body.set(undefined);
  expect(text()).toBe("");
});

test("scrolling inside one measured row needs no new measurement until its boundary or layout changes", () => {
  const reading = { offset: 20, height: 80, event: scroll(100) };
  expect(shiftWithinRow(reading, scroll(118))).toBe(38);
  expect(shiftWithinRow(reading, scroll(80))).toBe(0);
  expect(shiftWithinRow(reading, scroll(79))).toBeUndefined();
  expect(shiftWithinRow(reading, scroll(160))).toBeUndefined();
  expect(shiftWithinRow(reading, scroll(110, 1010))).toBeUndefined();
  expect(shiftWithinRow(reading, { ...scroll(110), size: { width: 500, height: 400 } })).toBeUndefined();
  expect(shiftWithinRow({ ...reading, event: scroll(600) }, scroll(590))).toBeUndefined();
  expect(shiftWithinRow({ offset: 20 }, scroll(100))).toBeUndefined();
});

test("a list reporting its initial top before landing at the end does not save a reading at zero", () => {
  expect(followsEnd(undefined, scroll(0), true)).toBe(true);
  expect(followsEnd(undefined, scroll(0), false)).toBe(false);
  expect(followsEnd(scroll(600), scroll(0), true)).toBe(false);
});

test("the first layout follows output and tail truncation cannot move a paused reader", () => {
  expect(outputFloor(undefined, scroll(0), undefined, 0)).toBeUndefined();
  const end = scroll(600);
  const paused = scroll(588);
  expect(outputFloor(undefined, paused, undefined, 1000)).toBe(1000);
  expect(outputFloor(undefined, end, undefined, 1000)).toBeUndefined();
  const floor = outputFloor(end, paused, undefined, 1000);
  expect(floor).toBe(1000);
  expect(outputFloor(paused, scroll(588, 950), floor, 1000)).toBe(floor);
  expect(outputFloor(paused, scroll(588, 1100), floor, 1000)).toBe(floor);
  expect(outputFloor(paused, end, floor, 1000)).toBeUndefined();
});

test("an output floor honors the rendered end when scroll events arrive after another batch", () => {
  expect(outputFloor(undefined, scroll(1), undefined, 400)).toBeUndefined();
  const paused = scroll(589);
  const floor = outputFloor(scroll(1, 400), paused, undefined, 1000);
  expect(floor).toBe(1000);
  expect(outputFloor(paused, scroll(600, 1500), floor, 1000)).toBeUndefined();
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

test("a visible row keeps the last scroll step even if the previous layout was never sampled", () => {
  const last = { offset: 520, event: scroll(600, 1032) };
  expect(readingOffset(510, last, scroll(588), 508)).toBe(508);
  expect(readingOffset(510, undefined, scroll(588), 508)).toBe(508);
  expect(readingOffset(510, last, scroll(588), 300)).toBe(510);
  expect(readingOffset(510, { offset: 520, event: scroll(600) }, scroll(588), 510)).toBe(510);
});

test("long navigation jumps only animate the approach and reduced motion lands directly", () => {
  const requests: unknown[] = [];
  const record = (value: unknown) => requests.push(value);
  const list = { scrollToIndex: record, scrollToOffset: record, scrollToEnd: record };
  const visible = { first: 30, last: 34 };
  jumpToMessage(list, 0, visible, 400, true);
  expect(requests.splice(0)).toEqual([{ index: 0, viewOffset: -200, animated: false }, { index: 0, viewOffset: 0, animated: true }]);
  jumpToMessage(list, 60, visible, 700, true);
  expect(requests.splice(0)).toEqual([{ index: 60, viewOffset: 240, animated: false }, { index: 60, viewOffset: 0, animated: true }]);
  jumpToMessage(list, 35, visible, 400, true);
  expect(requests.splice(0)).toEqual([{ index: 35, viewOffset: 0, animated: true }]);
  jumpToMessage(list, 29, visible, 400, true, { index: 30, offset: 940 });
  expect(requests.splice(0)).toEqual([{ index: 29, viewOffset: -200, animated: false }, { index: 29, viewOffset: 0, animated: true }]);
  jumpToMessage(list, 0, visible, 400, false);
  expect(requests.splice(0)).toEqual([{ index: 0, viewOffset: 0, animated: false }]);
  jumpToEnd(list, scroll(0), true);
  expect(requests.splice(0)).toEqual([{ offset: 400, animated: false }, { animated: true }]);
  jumpToEnd(list, scroll(0), false);
  expect(requests).toEqual([{ animated: false }]);
});

test("opening estimates allow for long replies without inflating short chat tails", () => {
  const turn = [
    { kind: "bubble", itemId: "prompt", key: "prompt", gap: 0 },
    { kind: "worked", key: "work", gap: 12, turnId: "turn", durationMs: 1, stopped: false, open: false, itemIds: [] },
    { kind: "text", itemId: "reply", key: "reply", gap: 12 },
  ] satisfies [Row, Row, Row];
  const reply = (text: string) => (row: Row) => (row.kind === "text" ? text : undefined);
  const long = reply("x".repeat(2400));
  expect(openingRowSize(turn, long)).toBe(240);
  expect(openingRowSize(turn, reply("Done"))).toBe(80);
  expect(openingRowSize([...turn, ...Array.from({ length: 50 }, () => turn[0])], long)).toBe(80);
});

test("a chat returns to a row that is measured before the first frame", () => {
  expect(returnTo(4, { offset: 30, height: 200 }, 9, 600)).toEqual({ index: 5, viewOffset: 170 });
  expect(returnTo(4, { offset: 900, height: 2400 }, 9, 600)).toEqual({ index: 4, viewOffset: -900, rowSize: 2400 });
  expect(returnTo(8, { offset: 30, height: 200 }, 9, 600)).toEqual({ index: 8, viewOffset: -30, rowSize: 200 });
  expect(returnTo(4, { offset: 30 }, 9, 600)).toEqual({ index: 4, viewOffset: -30, rowSize: undefined });
});
