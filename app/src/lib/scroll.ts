import { computed, type ListRef, type Point, type ScrollRef } from "nsh";
import { latest, watch } from "./reactive";
import { pending } from "./timers";

type Scrolled = { offset: Point };

const offsets = new Map<string, Point>();

export const dropScroll = (place: string) => offsets.delete(place);

export function keptScroll(place: () => string) {
  return {
    contentOffset: offsets.get(place()),
    onScroll: ({ offset }: Scrolled) => { offsets.set(place(), { x: Math.max(0, offset.x), y: Math.max(0, offset.y) }); },
  };
}

export function keptView(place: () => string | undefined, view: () => { setScrollOffset: (offset: Point) => void } | null | undefined) {
  const current = computed(place);
  const frame = pending();
  let opened = false;
  watch(current, (key) => {
    if (!opened || key === undefined) return;
    const start = offsets.get(key) ?? { x: 0, y: 0 };
    frame.frame(() => view()?.setScrollOffset(start));
  });
  return ({ offset }: Scrolled) => {
    const key = current();
    if (key === undefined || frame.waiting()) return;
    const start = opened ? undefined : offsets.get(key);
    opened = true;
    if (start) view()?.setScrollOffset(start);
    else offsets.set(key, offset);
  };
}

type Row = { key: string; offset: number };

const rows = new Map<string, Row>();

const settleFrames = 12;
const settled = 2;

export function keptList(list: () => ListRef | null, place: () => string | null, keys: () => string[]) {
  const saves = latest();
  const returns = latest();
  const frame = pending();
  const current = computed(place);
  let shown: string | undefined;
  let returning = false;
  const stop = () => {
    returns();
    frame.cancel();
    returning = false;
  };
  const save = () => {
    const view = list();
    const key = current();
    if (returning || !view || key === null) return;
    const fresh = saves();
    void view.measureScrollPosition().then((position) => {
      const row = position && keys()[position.index];
      if (fresh() && !returning && position && row !== null && row !== undefined) rows.set(key, { key: row, offset: position.offset });
    });
  };
  const back = (view: ListRef, saved: Row) => {
    const fresh = returns();
    returning = true;
    const step = (left: number) => {
      const index = keys().indexOf(saved.key);
      if (index < 0) {
        stop();
        view.scrollToOffset({ offset: 0, animated: false });
        return;
      }
      view.scrollToIndex({ index, viewOffset: -saved.offset, animated: false });
      frame.frame(() => void view.measureScrollPosition().then((at) => {
        if (!fresh()) return;
        const there = at?.index === index && Math.abs(at.offset - saved.offset) <= settled;
        if (at && !there && left > 0) return step(left - 1);
        stop();
        save();
      }));
    };
    void Promise.resolve().then(() => { if (fresh()) step(settleFrames); });
  };
  watch(() => [list(), current()] as const, ([view, key]) => {
    stop();
    if (!view || key === null) return;
    const saved = rows.get(key);
    const changed = shown !== undefined && shown !== key;
    shown = key;
    if (saved) back(view, saved);
    else if (changed) void Promise.resolve().then(() => view.scrollToOffset({ offset: 0, animated: false }));
  });
  return { scrolled: save, leave: stop };
}

export function chainedScroll(start = 0) {
  let view: ScrollRef | undefined;
  let shown = start;
  let wanted: { y: number; at: number } | undefined;
  return {
    ref: (target: ScrollRef) => { view = target; },
    scrolled: ({ offset }: Scrolled) => { shown = offset.y; },
    chain: (delta: number) => {
      const now = Date.now();
      const from = wanted && now - wanted.at < 120 ? wanted.y : shown;
      wanted = { y: Math.max(0, from + delta), at: now };
      view?.scrollTo({ y: wanted.y, animated: false });
    },
  };
}
