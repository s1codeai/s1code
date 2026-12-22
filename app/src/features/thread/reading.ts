import { computed, type ListRef, type ScrollEvent } from "nsh";
import type { Row } from "./rows";

export const endSlack = 1;
export const estimatedRow = 80;
const listSlack = 2;

export function rowText(bound: () => boolean, read: () => string | undefined) {
  return computed<string>((previous: string | undefined) => bound() ? read() ?? "" : previous ?? "");
}

export function openingRowSize(rows: readonly Row[], text: (id: string) => string | undefined) {
  const charsPerLine = 60;
  const lineHeight = 20;
  const maxLinesPerReply = 36;
  const tail = rows.slice(-12);
  if (!tail.length) return estimatedRow;
  let lines = 0;
  for (const row of tail) {
    if (row.kind === "text") lines += Math.min(maxLinesPerReply, Math.floor((text(row.itemId)?.length ?? 0) / charsPerLine));
  }
  return Math.max(estimatedRow, Math.min(240, Math.round(lines * lineHeight / tail.length)));
}

export const distanceToEnd = (event: ScrollEvent) => event.contentSize.height - event.size.height - event.offset.y;

export function restAtEnd(list: Pick<ListRef, "scrollToEnd">, last: ScrollEvent | undefined, offset: ScrollEvent["offset"]) {
  if (last && distanceToEnd({ ...last, offset }) <= endSlack) list.scrollToEnd({ animated: false });
}

export function followsEnd(last: ScrollEvent | undefined, event: ScrollEvent, pinned: boolean, frameHeight?: number): boolean {
  const atEnd = distanceToEnd(event) <= endSlack || (frameHeight !== undefined && event.offset.y + event.size.height >= frameHeight - endSlack);
  if (!last) return atEnd || (pinned && frameHeight === undefined && event.offset.y <= endSlack);
  if (atEnd) return pinned || (distanceToEnd(last) > endSlack && event.offset.y > last.offset.y);
  if (frameHeight !== undefined) return false;
  if (event.offset.y < last.offset.y && event.contentSize.height >= last.contentSize.height - endSlack) return false;
  return pinned;
}

export function outputFloor(last: ScrollEvent | undefined, event: ScrollEvent, held: number | undefined, frameHeight: number) {
  if (followsEnd(last, event, held === undefined, frameHeight)) return undefined;
  return held ?? event.contentSize.height;
}

const reached = ({ offset, size, contentSize }: ScrollEvent) => Math.max(0, Math.min(offset.y, contentSize.height - size.height));

export function shiftWithinRow(
  last: { offset: number; event?: ScrollEvent; height?: number },
  event: ScrollEvent,
): number | undefined {
  const before = last.event;
  if (!before || !last.height || before.size.width !== event.size.width || before.size.height !== event.size.height ||
    before.contentSize.height !== event.contentSize.height || distanceToEnd(before) <= endSlack) return undefined;
  const offset = last.offset + reached(event) - reached(before);
  return offset >= 0 && offset < last.height ? offset : undefined;
}

export function readingOffset(
  measured: number,
  last: { offset: number; event?: ScrollEvent } | undefined,
  event: ScrollEvent | undefined,
  shown?: number,
): number {
  const offset = shown ?? (event && last?.event?.contentSize.height === event.contentSize.height
    ? last.offset + reached(event) - reached(last.event) : measured);
  return Math.abs(offset - measured) <= listSlack ? offset : measured;
}

type Visible = { first: number; last: number };
type Position = { index: number; offset: number };

export function jumpToMessage(list: Pick<ListRef, "scrollToIndex">, index: number, visible: Visible, height: number, animated: boolean, reading?: Position) {
  const outside = index < visible.first ? index - visible.first : Math.max(0, index - visible.last);
  const distance = outside * estimatedRow - (reading && index <= reading.index ? Math.max(0, reading.offset) : 0);
  if (animated && height > 0 && Math.abs(distance) > height) {
    const approach = Math.sign(distance) * Math.min(240, height / 2);
    list.scrollToIndex({ index, viewOffset: approach, animated: false });
  }
  list.scrollToIndex({ index, viewOffset: 0, animated });
}

export function jumpToEnd(list: Pick<ListRef, "scrollToOffset" | "scrollToEnd">, last: ScrollEvent | undefined, animated: boolean) {
  if (animated && last && distanceToEnd(last) > last.size.height) {
    const end = last.contentSize.height - last.size.height;
    list.scrollToOffset({ offset: end - Math.min(240, last.size.height / 2), animated: false });
  }
  list.scrollToEnd({ animated });
}
