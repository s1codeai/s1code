import { cleanup, signal, untracked, type Accessor, type Signal } from "nsh";
import { pending, type Pending } from "../../lib/timers";

const fastPixelsPerMs = 2.5;
const settleMs = 80;

type PacedMounts = {
  claim: () => Accessor<boolean>;
  scrolled: (offset: number, at?: number) => void;
};

type Clock = { turn: Pick<Pending, "frame" | "waiting">; settle: Pick<Pending, "after" | "cancel"> };

export function pacedMounts({ turn, settle }: Clock = { turn: pending(), settle: pending() }): PacedMounts {
  const waiting = new Set<Signal<boolean>>();
  let last: { offset: number; at: number } | undefined;
  let quick = false;
  let paused = false;

  const next = () => {
    if (paused) return;
    for (const ready of waiting) {
      waiting.delete(ready);
      ready.set(true);
      turn.frame(next);
      return;
    }
  };
  const resume = () => {
    paused = false;
    if (waiting.size && !turn.waiting()) turn.frame(next);
  };

  return {
    claim() {
      const free = !paused && !turn.waiting();
      const ready = signal(free);
      if (free) turn.frame(next);
      else waiting.add(ready);
      cleanup(() => waiting.delete(ready));
      return () => ready();
    },
    scrolled(offset, at = performance.now()) {
      const before = last;
      last = { offset, at };
      const elapsed = before ? at - before.at : Infinity;
      const fast = before !== undefined && elapsed < settleMs && Math.abs(offset - before.offset) > fastPixelsPerMs * Math.max(1, elapsed);
      const sustained = fast && quick;
      quick = fast;
      if (sustained) {
        paused = true;
        settle.after(settleMs, resume);
      } else if (paused && !fast) {
        settle.cancel();
        untracked(resume);
      }
    },
  };
}
