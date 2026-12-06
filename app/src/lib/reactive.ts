import { effect, signal, untracked, type Accessor } from "nsh";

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

export function latest(): () => () => boolean {
  let newest = 0;
  return () => {
    const mine = ++newest;
    return () => mine === newest;
  };
}
