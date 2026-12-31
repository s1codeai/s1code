import type { Bounds, Point } from "nsh";

type Edge = { at: number; start: number; end: number };

const reach = 8;

export function within(box: Bounds, point: Point): boolean {
  return point.x >= box.origin.x && point.x <= box.origin.x + box.size.width
    && point.y >= box.origin.y && point.y <= box.origin.y + box.size.height;
}

function between(at: number, cross: number, from: Edge, to: Edge): boolean {
  const progress = (at - from.at) / (to.at - from.at || 1);
  if (progress < 0 || progress > 1) return false;
  return cross >= from.start + progress * (to.start - from.start) && cross <= from.end + progress * (to.end - from.end);
}

const middle = (box: Bounds): Point => ({ x: box.origin.x + box.size.width / 2, y: box.origin.y + box.size.height / 2 });

function facing(trigger: Bounds, card: Bounds): { near: Edge; far: Edge; along: "x" | "y" } {
  const right = (box: Bounds) => box.origin.x + box.size.width;
  const bottom = (box: Bounds) => box.origin.y + box.size.height;
  const rows = (box: Bounds, at: number): Edge => ({ at, start: box.origin.y, end: bottom(box) });
  const columns = (box: Bounds, at: number): Edge => ({ at, start: box.origin.x, end: right(box) });
  if (card.origin.x >= right(trigger)) return { near: rows(trigger, right(trigger)), far: rows(card, card.origin.x), along: "x" };
  if (right(card) <= trigger.origin.x) return { near: rows(trigger, trigger.origin.x), far: rows(card, right(card)), along: "x" };
  if (card.origin.y < trigger.origin.y) return { near: columns(trigger, trigger.origin.y), far: columns(card, bottom(card)), along: "y" };
  return { near: columns(trigger, bottom(trigger)), far: columns(card, card.origin.y), along: "y" };
}

const placed = (point: Point, along: "x" | "y") => along === "x" ? [point.x, point.y] as const : [point.y, point.x] as const;

export function withinCorridor(point: Point, exit: Point | null, trigger: Bounds, card: Bounds): boolean {
  if (within(trigger, point) || within(card, point)) return true;
  const { near, far, along } = facing(trigger, card);
  const [at, cross] = placed(point, along);
  const [apex, side] = placed(exit ?? middle(trigger), along);
  return between(at, cross, near, far) || between(at, cross, { at: apex, start: side, end: side }, far);
}

export function headsFor(card: Bounds, from: Point, at: Point): boolean {
  const ahead = card.origin.x + card.size.width / 2 > from.x;
  if (ahead ? at.x <= from.x : at.x >= from.x) return false;
  const edge = ahead ? card.origin.x : card.origin.x + card.size.width;
  return between(at.x, at.y, { at: from.x, start: from.y, end: from.y },
    { at: edge, start: card.origin.y - reach, end: card.origin.y + card.size.height + reach });
}
