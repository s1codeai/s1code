import { signal } from "nsh";

const SENDING = "sending:";
export const sendingID = (at: string) => SENDING + at;
export const isSending = (id: string) => id.startsWith(SENDING);

export function useOptimistic<Change>() {
  const pending = signal<{ change: Change; saved: boolean }[]>([]);
  return {
    changes: () => pending().map(({ change }) => change),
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
