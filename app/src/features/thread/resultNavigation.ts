import { context, signal, type ViewRef, type ListRef, type Signal } from "nsh";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import type { ResultFormat } from "../../store/types";
import { expandResult } from "./expanded";
import { itemKey, type Row } from "./rows";
import type { ThreadScope } from "./scope";

export type Destination = { itemId: string; format: ResultFormat; excerpt: string; fallback: () => void };

export const ResultJump = context<Signal<Destination | null> | null>(null);

function revealStep(scope: ThreadScope, rows: () => Row[], id: string) {
  const thread = scope.threadId();
  const turn = rows().find(row => row.kind === "worked" && row.itemIds.includes(id));
  if (turn) expandResult(thread, turn.key);
  const group = rows().find(row => row.kind === "explored" && row.itemIds.includes(id));
  if (group?.kind === "explored") expandResult(thread, group.groupKey);
  const index = rows().findIndex(row => "itemId" in row && row.itemId === id);
  if (rows()[index]?.kind === "step") expandResult(thread, itemKey(id));
  return index;
}

export function resultNavigation(scope: ThreadScope, rows: () => Row[], list: () => ListRef | null, begin: () => void) {
  const request = ResultJump();
  const current = signal<Destination | null>(null);
  const frame = pending();
  const cancel = () => {
    frame.cancel();
    current.set(null);
    request?.set(null);
  };
  const start = async (target: Destination) => {
    const selection = scope.selection();
    const valid = () => request?.() === target && scope.selection() === selection;
    const history = scope.history();
    while (!scope.item(target.itemId) && history?.available() && !history.load.busy()) {
      const first = scope.itemIds()[0];
      await history.load(false);
      if (!valid()) return;
      if (history.failed() || scope.itemIds()[0] === first) break;
    }
    if (!valid()) return;
    const index = revealStep(scope, rows, target.itemId);
    if (index < 0 || !list()) {
      cancel();
      target.fallback();
      return;
    }
    frame.frame(() => {
      if (!valid()) return;
      list()?.scrollToIndex({ index, viewOffset: 24, animated: false });
      current.set(target);
    });
  };
  watch(scope.selection, cancel);
  watch(() => request?.(), target => {
    if (!target) return;
    begin();
    current.set(null);
    void start(target);
  });
  const align = async (target: Destination, row: ViewRef, block: ViewRef) => {
    const viewport = list();
    if (!viewport || current() !== target) return false;
    const [pane, parent, child] = await Promise.all([viewport.measure(), row.measure(), block.measure()]);
    if (current() !== target || !pane || !parent || !child || !child.bounds.size.width) return false;
    const y = parent.pagePosition.y - pane.pagePosition.y;
    if (y >= pane.bounds.size.height || y + parent.bounds.size.height <= 0) return false;
    const index = rows().findIndex(entry => "itemId" in entry && entry.itemId === target.itemId);
    if (index < 0) return false;
    const inset = child.pagePosition.y - parent.pagePosition.y;
    viewport.scrollToIndex({ index, viewOffset: 36 - inset, animated: false });
    cancel();
    return true;
  };
  return { current, align, cancel };
}
