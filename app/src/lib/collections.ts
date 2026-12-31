export function toggled<T>(set: ReadonlySet<T>, value: T, on: boolean = !set.has(value)): Set<T> {
  const next = new Set(set);
  if (on) next.add(value);
  else next.delete(value);
  return next;
}

export function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
}

export function firstBy<T, K>(items: readonly T[], key: (item: T) => K): Map<K, T> {
  const index = new Map<K, T>();
  for (const item of items) {
    const id = key(item);
    if (!index.has(id)) index.set(id, item);
  }
  return index;
}

export function groupBy<T, K>(items: T[], key: (item: T) => K): Map<K, T[]> {
  const groups = new Map<K, T[]>();
  for (const item of items) {
    const id = key(item);
    const rows = groups.get(id);
    if (rows) rows.push(item);
    else groups.set(id, [item]);
  }
  return groups;
}

export function rememberRecent<T>(entries: Map<string, T>, key: string, value: T, limit: number) {
  entries.delete(key);
  entries.set(key, value);
  if (entries.size > limit) {
    const oldest = entries.keys().next();
    if (!oldest.done) entries.delete(oldest.value);
  }
}

export function withinBudget<T>(newestFirst: readonly T[], size: (item: T) => number, budget: number): T[] {
  let used = 0;
  return newestFirst.filter((item) => {
    used += size(item);
    return used <= budget;
  });
}

export function partitionPoint<T>(items: readonly T[], before: (item: T) => boolean): number {
  let low = 0;
  let high = items.length;
  while (low < high) {
    const mid = Math.floor((low + high) / 2);
    const value = items[mid];
    if (value !== undefined && before(value)) low = mid + 1;
    else high = mid;
  }
  return low;
}
