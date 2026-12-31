import { computed, signal } from "nsh";

const limit = 500;
const choices = signal<ReadonlyMap<string, boolean>>(new Map());

export function keptOpen(place: () => string, fallback: () => boolean = () => false) {
  const open = computed(() => choices().get(place()) ?? fallback());
  const set = (value: boolean) => {
    const key = place();
    choices.update((saved) => {
      const next = new Map(saved);
      next.delete(key);
      next.set(key, value);
      return next.size > limit ? new Map([...next].slice(-limit)) : next;
    });
  };
  return Object.assign(() => open(), { set, update: (change: (value: boolean) => boolean) => set(change(open())) });
}
