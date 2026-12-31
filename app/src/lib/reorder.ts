export function moved<T>(items: readonly T[], from: number, to: number): T[] {
  const next = [...items];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}

export function dropPlace(sizes: readonly number[], from: number, by: number): number {
  const ahead = by < 0 ? sizes.slice(0, from).toReversed() : sizes.slice(from + 1);
  let left = Math.abs(by);
  let passed = 0;
  for (const size of ahead) {
    if (left <= size / 2) break;
    left -= size;
    passed += 1;
  }
  return by < 0 ? from - passed : from + passed;
}

const between = (sizes: readonly number[], start: number, end: number) => sizes.slice(start, end).reduce((sum, size) => sum + size, 0);

export const dragRange = (sizes: readonly number[], from: number) => ({ min: -between(sizes, 0, from), max: between(sizes, from + 1, sizes.length) });

export function offsetAt(sizes: readonly number[], from: number, to: number, index: number): number {
  if (index === from) return to > from ? between(sizes, from + 1, to + 1) : -between(sizes, to, from);
  const size = sizes[from] ?? 0;
  if (index > from && index <= to) return -size;
  return index < from && index >= to ? size : 0;
}

export function pendingOrder(chosen: readonly string[] | null, saved: readonly string[]): readonly string[] | null {
  if (!chosen || chosen.length !== saved.length) return null;
  const known = new Set(saved);
  if (!chosen.every((key) => known.has(key))) return null;
  return chosen.some((key, index) => key !== saved[index]) ? chosen : null;
}
