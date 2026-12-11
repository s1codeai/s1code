import { computed, signal, untracked } from "nsh";
import { toggled } from "../../lib/collections";
import { layoutNext } from "../../ui/motion";

const expanded = signal<Map<string, Set<string>>>(new Map());
const lastToggle = signal<{ threadId: string; key: string; serial: number } | null>(null);

export function isExpanded(threadId: string | null, key: string): boolean {
  if (!threadId) return false;
  return expanded().get(threadId)?.has(key) ?? false;
}

export function toggleExpanded(threadId: string | null, key: string) {
  if (!threadId) return;
  lastToggle.update((last) => ({ threadId, key, serial: (last?.serial ?? 0) + 1 }));
  expanded.update((current) => {
    return new Map(current).set(threadId, toggled(current.get(threadId) ?? new Set<string>(), key));
  });
}

export function toggleGroup(threadId: string | null, key: string) {
  layoutNext();
  toggleExpanded(threadId, key);
}

export const lastToggled = () => lastToggle();

export function userToggled(threadId: () => string | null, key: () => string, open: () => boolean): () => boolean {
  let seen = untracked(() => lastToggle()?.serial ?? 0);
  return computed(() => {
    open();
    const last = untracked(lastToggle);
    if (!last || last.serial <= seen) return false;
    seen = last.serial;
    return last.threadId === untracked(threadId) && last.key === untracked(key);
  });
}
