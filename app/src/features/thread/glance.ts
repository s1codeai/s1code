import { signal, untracked } from "nsh";
import { watch } from "../../lib/reactive";

const FRESH_MS = 600;
const target = signal<{ itemId: string; at: number } | null>(null);

export const glance = (itemId: string) => target.set({ itemId, at: Date.now() });

export function onGlance(itemId: () => string, act: () => void) {
  watch(target, (hit) => {
    if (hit && hit.itemId === untracked(itemId) && Date.now() - hit.at < FRESH_MS) act();
  });
}
