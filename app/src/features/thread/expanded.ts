import { signal } from "nsh";
import { toggled } from "../../lib/collections";

const expanded = signal<Map<string, Set<string>>>(new Map());
const lastToggle = signal<{ threadId: string; key: string; serial: number } | null>(null);

export const expandedKeys = (threadId: string | null) => threadId ? expanded().get(threadId) : undefined;

export function isExpanded(threadId: string | null, key: string): boolean {
  return expandedKeys(threadId)?.has(key) ?? false;
}

export function toggleExpanded(threadId: string | null, key: string) {
  if (!threadId) return;
  lastToggle.update((last) => ({ threadId, key, serial: (last?.serial ?? 0) + 1 }));
  expanded.update((current) => {
    return new Map(current).set(threadId, toggled(current.get(threadId) ?? new Set<string>(), key));
  });
}

export const lastToggled = () => lastToggle();

export function expandResult(threadId: string | null, key: string) {
  if (!threadId || isExpanded(threadId, key)) return;
  expanded.update(current => new Map(current).set(threadId, new Set(current.get(threadId)).add(key)));
}
