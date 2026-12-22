import { cleanup, keymap, signal } from "nsh";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { windowFocused } from "../../lib/windowFocus";

let activeControl: { clear: () => void; dismissOnPointer: boolean } | undefined;

export function cancelReviewConfirmation(): boolean {
  if (!activeControl) return false;
  activeControl.clear();
  return true;
}

export function claimReviewCancel(clear: () => void): () => void {
  cancelReviewConfirmation();
  const control = { clear, dismissOnPointer: false };
  activeControl = control;
  return () => { if (activeControl === control) activeControl = undefined; };
}

export function dismissReviewConfirmationOnPointer() {
  if (activeControl?.dismissOnPointer) activeControl.clear();
}

const EXPIRES_MS = 3000;
const DOUBLE_CLICK_MS = 350;

export function reviewConfirmation<T>(scope: () => string | null, patient = false) {
  const active = signal<{ scope: string; value: T } | null>(null);
  const settled = signal(false);
  const timer = pending();
  const clear = () => {
    if (activeControl?.clear === clear) activeControl = undefined;
    active.set(null);
    settled.set(false);
    timer.cancel();
  };
  const value = () => {
    const current = active();
    return current && current.scope === scope() ? current.value : undefined;
  };
  watch(scope, clear);
  watch(() => Boolean(active()), (armed) => {
    if (!armed) return;
    const stopEscape = keymap.bind("escape", clear, { when: "always", overFocused: true });
    const stopTab = patient ? undefined : keymap.bind({ tab: clear, "shift+tab": clear }, { when: "always", passThrough: true });
    return () => { stopEscape(); stopTab?.(); };
  });
  watch(windowFocused, (focused) => { if (!focused && !patient) clear(); });
  cleanup(clear);
  return {
    value,
    clear,
    settled: () => settled(),
    arm(next: T, dismissOnPointer = true) {
      const key = scope();
      if (!key) return;
      cancelReviewConfirmation();
      active.set({ scope: key, value: next });
      activeControl = { clear, dismissOnPointer };
      timer.after(patient ? DOUBLE_CLICK_MS : EXPIRES_MS, patient ? () => settled.set(true) : clear);
    },
  };
}
