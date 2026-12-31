import { signal } from "nsh";

export function useOptimistic<Change>() {
  const pending = signal<{ change: Change; saved: boolean }[]>([]);
  return {
    changes: () => pending().map(({ change }) => change),
    preview: () => pending().at(-1)?.change,
    async run(change: Change, send: () => Promise<boolean>) {
      const added = { change, saved: false };
      pending.update((all) => [...all, added]);
      const ok = await send();
      pending.update((all) => all.flatMap((entry) => {
        if (entry.change !== change) return entry;
        return ok ? { change, saved: true } : [];
      }));
      return ok;
    },
    settle(reread: (change: Change) => boolean) {
      if (pending().some((entry) => entry.saved && reread(entry.change))) {
        pending.update((all) => all.filter((entry) => !entry.saved || !reread(entry.change)));
      }
    },
  };
}
