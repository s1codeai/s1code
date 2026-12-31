import type { MemoryShown } from "../../shared/projectPanel";
import type { MemoryEntryView } from "../../store/types";

const kept: Record<MemoryShown, (entry: MemoryEntryView) => boolean> = {
  all: () => true,
  yours: (entry) => entry.by === "you",
  learned: (entry) => entry.by === "votes",
};

const byDay = (a: MemoryEntryView, b: MemoryEntryView) => (b.day ?? "").localeCompare(a.day ?? "");

export function memoryLines(entries: MemoryEntryView[], shown: MemoryShown, asked?: string): MemoryEntryView[] {
  const lines = entries.filter(kept[shown]).sort(byDay);
  const first = lines.filter((entry) => entry.text === asked);
  return first.length ? [...first, ...lines.filter((entry) => entry.text !== asked)] : lines;
}

export const latestLine = (entries: MemoryEntryView[]): string | undefined => memoryLines(entries, "all")[0]?.text;
