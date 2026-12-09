import { signal, untracked } from "nsh";
import { watch } from "./reactive";
import { pending } from "./timers";

const focused = signal(true);

export const windowFocused = () => focused();
export const setWindowFocused = (value: boolean) => focused.set(value);

export type VisibleTimer = { after(ms: number, run: () => void): void; cancel(): void };

export function visibleTimer(): VisibleTimer {
  const timer = pending();
  let run: (() => void) | null = null;
  let remaining = 0;
  let startedAt = 0;
  const resume = () => {
    const next = run;
    if (!next || timer.waiting()) return;
    startedAt = Date.now();
    timer.after(remaining, () => {
      run = null;
      next();
    });
  };
  const pause = () => {
    if (!run || !timer.waiting()) return;
    remaining = Math.max(0, remaining - (Date.now() - startedAt));
    timer.cancel();
  };
  watch(focused, (visible) => (visible ? resume() : pause()));
  return {
    after(ms, next) {
      timer.cancel();
      run = next;
      remaining = ms;
      if (untracked(focused)) resume();
    },
    cancel() {
      run = null;
      timer.cancel();
    },
  };
}
