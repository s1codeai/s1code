import { computed, effect, signal, untracked, type Accessor } from "nsh";
import { pending } from "./timers";

export function watch<T>(source: () => T, act: (value: T) => void | (() => void)): void {
  effect(() => {
    const value = source();
    return untracked(() => act(value));
  });
}

export type Task<A extends unknown[]> = ((...args: A) => Promise<void>) & { busy: Accessor<boolean> };

export function task<A extends unknown[]>(run: (...args: A) => Promise<unknown>): Task<A> {
  const busy = signal(false);
  const start = async (...args: A) => {
    if (untracked(busy)) return;
    busy.set(true);
    try {
      await run(...args);
    } finally {
      busy.set(false);
    }
  };
  return Object.assign(start, { busy: () => busy() });
}

export function shareInFlight<A extends unknown[], T>(key: (...args: A) => string, run: (...args: A) => Promise<T>) {
  const active = new Map<string, Promise<T>>();
  return (...args: A): Promise<T> => {
    const id = key(...args);
    const held = active.get(id);
    if (held) return held;
    const result = run(...args).finally(() => active.delete(id));
    active.set(id, result);
    return result;
  };
}

const lines = new Map<string, Promise<unknown>>();

export function inTurn<T>(key: string, run: () => Promise<T>): Promise<T> {
  const turn = (lines.get(key) ?? Promise.resolve()).then(run, run);
  const done = () => { if (lines.get(key) === turn) lines.delete(key); };
  lines.set(key, turn);
  turn.then(done, done);
  return turn;
}

export function latest(): () => () => boolean {
  let newest = 0;
  return () => {
    const mine = ++newest;
    return () => mine === newest;
  };
}

export function sustained(source: () => boolean, ms: number, since: () => number = Date.now): Accessor<boolean> {
  const left = () => Math.min(ms, since() + ms - Date.now());
  const shown = signal(untracked(() => source() && left() <= 0));
  const timer = pending();
  watch(computed(source), (active) => {
    timer.cancel();
    const rest = left();
    if (active && rest > 0) timer.after(rest, () => shown.set(true));
    else shown.set(active);
  });
  return () => shown();
}

export function lingering<T>(source: () => T | undefined, ms: number): Accessor<T | undefined> {
  const shown = signal<T | undefined>(untracked(source));
  const timer = pending();
  watch(source, (value) => {
    timer.cancel();
    if (value === undefined) timer.after(ms, () => shown.set(undefined));
    else shown.set(value);
  });
  return () => shown();
}

const QUICK_ANSWER_MS = 150;

export const slow = (busy: () => boolean): Accessor<boolean> => sustained(busy, QUICK_ANSWER_MS);

export function released(covered: () => boolean, delayMs: number): Accessor<boolean> {
  const free = signal(!untracked(covered));
  const timer = pending();
  watch(computed(covered), (held) => {
    timer.cancel();
    if (held) free.set(false);
    else if (!free()) timer.after(delayMs, () => free.set(true));
  });
  return () => free();
}

export function bridged<T>(source: () => T, gap: () => boolean): Accessor<T> {
  return computed<T>((before: T | undefined) => {
    const value = source();
    return gap() && before !== undefined ? before : value;
  });
}

export type Moment<T> = { value: Accessor<T | undefined>; show: (value: T) => void; clear: () => void };

export function moment<T>(ms: number): Moment<T> {
  const shown = signal<T | undefined>(undefined);
  const timer = pending();
  return {
    value: () => shown(),
    show(value) {
      shown.set(value);
      timer.after(ms, () => shown.set(undefined));
    },
    clear() {
      timer.cancel();
      shown.set(undefined);
    },
  };
}
