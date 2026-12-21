import { signal } from "nsh";
import { later } from "../../lib/timers";

export const ROW_CARD_CLOSE_GRACE_MS = 100;

export type RowCardClock = { after: (ms: number, run: () => void) => () => void };

export function rowCards(clock: RowCardClock) {
  const shown = signal<string | null>(null);
  let closing: (() => void) | undefined;
  const cancel = () => {
    closing?.();
    closing = undefined;
  };
  const dismiss = () => {
    cancel();
    shown.set(null);
  };
  return {
    open: (key: string) => shown() === key,
    request(key: string, open: boolean) {
      if (open) {
        cancel();
        shown.set(key);
        return;
      }
      if (shown() !== key) return;
      cancel();
      closing = clock.after(ROW_CARD_CLOSE_GRACE_MS, () => {
        closing = undefined;
        shown.set(null);
      });
    },
    dismiss,
    forget(key: string) {
      if (shown() === key) dismiss();
    },
  };
}

const cards = rowCards({ after: later });

export const rowCardOpen = cards.open;
export const requestRowCard = cards.request;
export const dismissRowCard = cards.dismiss;
export const forgetRowCard = cards.forget;
