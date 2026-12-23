import type { ViewRef } from "nsh";
import { inputAge, noteInput } from "../../lib/input";

const MOVED_ROW_PRESS_DELAY_MS = 500;
export const recentInput = () => inputAge() < 500;

type Place = { top: number; height: number };

const rows = new Map<string, ViewRef>();
const movedAt = new Map<string, number>();
let origin: ViewRef | null = null;
let places = new Map<string, Place>();
let queued = false;
let pass = 0;

export function setListOrigin(view: ViewRef | null): void {
  origin = view;
  places = new Map();
  movedAt.clear();
}

export function trackRow(key: string, view: ViewRef): () => void {
  rows.set(key, view);
  rowsMayMove();
  return () => {
    if (rows.get(key) !== view) return;
    rows.delete(key);
    movedAt.delete(key);
    rowsMayMove();
  };
}

export function rowsMayMove(): void {
  if (queued) return;
  queued = true;
  void Promise.resolve().then(measure);
}

async function measure() {
  queued = false;
  const list = origin;
  if (!list) return;
  const mine = ++pass;
  const entries = [...rows];
  const [anchor, ...found] = await Promise.all([list.measure(), ...entries.map(([, view]) => view.measure())]);
  if (mine !== pass || !anchor) return;
  const now = Date.now();
  const own = places.size === 0 || recentInput();
  let previousBottom = 0;
  for (const place of places.values()) previousBottom = Math.max(previousBottom, place.top + place.height);
  const next = new Map<string, Place>();
  entries.forEach(([key], index) => {
    const spot = found[index];
    if (!spot) return;
    const place = { top: spot.pagePosition.y - anchor.pagePosition.y, height: spot.bounds.size.height };
    next.set(key, place);
    const before = places.get(key);
    if (before && Math.abs(place.top - before.top) * 2 < place.height) return;
    if (own || (!before && place.top >= previousBottom)) movedAt.delete(key);
    else movedAt.set(key, now);
  });
  places = next;
}

export type PressGate = { down: () => void; take: () => boolean };

export function pressGate(key: () => string): PressGate {
  let dropped = false;
  return {
    down() {
      const moved = movedAt.get(key());
      dropped = moved !== undefined && Date.now() - moved < MOVED_ROW_PRESS_DELAY_MS;
      if (!dropped) noteInput();
    },
    take() {
      const allowed = !dropped;
      dropped = false;
      return allowed;
    },
  };
}
