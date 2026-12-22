import { computed, type ListRef, type Point } from "nsh";
import { latest, watch } from "./reactive";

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
  let opened = false;
  return ({ offset }: Scrolled) => {
    const key = place();
    if (key === undefined) return;
    const start = opened ? undefined : offsets.get(key);
    opened = true;
    if (start) view()?.setScrollOffset(start);
    else offsets.set(key, offset);
  };
}

type Row = { key: string; offset: number };

const rows = new Map<string, Row>();

export function keptList(list: () => ListRef | null, place: () => string | null, keys: () => string[]) {
  const newest = latest();
  const current = computed(place);
  let shown: string | undefined;
  watch(() => [list(), current()] as const, ([view, key]) => {
    const fresh = newest();
    if (!view || key === null) return;
    const saved = rows.get(key);
    const changed = shown !== undefined && shown !== key;
    shown = key;
    if (!saved && !changed) return;
    void Promise.resolve().then(() => {
      if (!fresh()) return;
      const index = saved ? keys().indexOf(saved.key) : -1;
      if (saved && index >= 0) view.scrollToIndex({ index, viewOffset: -saved.offset, animated: false });
      else view.scrollToOffset({ offset: 0, animated: false });
    });
  });
  return () => {
    const view = list();
    const key = current();
    if (!view || key === null) return;
    const fresh = newest();
    void view.measureScrollPosition().then((position) => {
      const row = position && keys()[position.index];
      if (fresh() && row !== null && row !== undefined) rows.set(key, { key: row, offset: position?.offset ?? 0 });
    });
  };
}
