import { context, signal, type ViewRef, type ListRef, type Signal } from "nsh";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import type { ResultFormat } from "../../store/types";
import { expandResult } from "./expanded";
import type { ShellRow } from "./display";
import type { ThreadScope } from "./scope";

export type Destination = { itemId: string; format: ResultFormat; excerpt: string; fallback: () => void };
type RowDestination = { itemId: string; reached: () => void };

export const ResultJump = context<Signal<Destination | null> | null>(null);

type Unfold = (itemId: string, open: (key: string) => void) => void;

export function resultNavigation(scope: ThreadScope, rows: () => ShellRow[], unfold: Unfold, list: () => ListRef | null, begin: () => void, room: () => number) {
  const request = ResultJump();
  const current = signal<Destination | null>(null);
  let wanted: Destination | RowDestination | null = null;
  const frame = pending();
  const rowOf = (itemId: string) => rows().findIndex(row => row.itemId === itemId);
  const cancel = () => {
    wanted = null;
    frame.cancel();
    current.set(null);
    request?.set(null);
  };
  const start = async (target: Destination | RowDestination) => {
    const selection = scope.selection();
    const valid = () => wanted === target && scope.selection() === selection;
    const history = scope.history();
    while (!scope.item(target.itemId) && history?.available() && !history.load.busy()) {
      const first = scope.itemIds()[0];
      await history.load(false);
      if (!valid()) return;
      if (history.failed() || scope.itemIds()[0] === first) break;
    }
    if (!valid()) return;
    unfold(target.itemId, (key) => expandResult(scope.threadId(), key));
    const index = rowOf(target.itemId);
    if (index < 0 || !list()) {
      cancel();
      if ("fallback" in target) target.fallback();
      return;
    }
    frame.frame(() => {
      if (!valid()) return;
      if ("format" in target) {
        list()?.scrollToIndex({ index, viewOffset: 24, animated: false });
        current.set(target);
        return;
      }
      cancel();
      list()?.scrollToIndex({ index, viewOffset: room(), animated: false });
      target.reached();
    });
  };
  const go = (target: Destination | RowDestination) => {
    begin();
    wanted = target;
    current.set(null);
    void start(target);
  };
  watch(scope.selection, cancel);
  watch(() => request?.(), target => { if (target) go(target); });
  const align = async (target: Destination, row: ViewRef, block: ViewRef) => {
    const viewport = list();
    if (!viewport || current() !== target) return false;
    const [pane, parent, child] = await Promise.all([viewport.measure(), row.measure(), block.measure()]);
    if (current() !== target || !pane || !parent || !child || !child.bounds.size.width) return false;
    const y = parent.pagePosition.y - pane.pagePosition.y;
    if (y >= pane.bounds.size.height || y + parent.bounds.size.height <= 0) return false;
    const index = rowOf(target.itemId);
    if (index < 0) return false;
    const inset = child.pagePosition.y - parent.pagePosition.y;
    viewport.scrollToIndex({ index, viewOffset: 36 - inset, animated: false });
    cancel();
    return true;
  };
  return { current, align, cancel, go };
}
