export function toggled<T>(set: ReadonlySet<T>, value: T, on: boolean = !set.has(value)): Set<T> {
  const next = new Set(set);
  if (on) next.add(value);
  else next.delete(value);
  return next;
}

export function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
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
