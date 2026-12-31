import { pickIcons, type PickIconName } from "../../ui/pickIcons";
import type { WorkstreamColor } from "../../store/types";

export const pickNames = Object.keys(pickIcons).filter((name): name is PickIconName => name in pickIcons);

export const colors: WorkstreamColor[] = ["red", "orange", "yellow", "green", "cyan", "blue", "purple", "pink"];

const fresh: WorkstreamColor[] = ["purple", "blue", "orange", "green", "pink", "cyan", "red", "yellow"];

export function nextColor(used: (WorkstreamColor | null | undefined)[]): WorkstreamColor {
  const count = (color: WorkstreamColor) => used.filter((other) => other === color).length;
  return fresh.reduce((best, color) => (count(color) < count(best) ? color : best));
}

const wordsOf = (name: PickIconName): string[] => {
  const { en, zh, words } = pickIcons[name];
  return [en.toLowerCase(), zh, ...words.split(" ")];
};

export function searchPicks(query: string): PickIconName[] {
  const text = query.trim().toLowerCase();
  if (!text) return pickNames;
  return pickNames.filter((name) => wordsOf(name).some((word) => word.includes(text)));
}

const latin = /^[a-z]+$/;

export function guessPick(title: string): PickIconName | null {
  const text = title.toLowerCase();
  const spoken = new Set(text.match(/[a-z]+/g) ?? []);
  let best: { name: PickIconName; length: number } | null = null;
  for (const name of pickNames) {
    for (const word of wordsOf(name)) {
      const hit = latin.test(word) ? spoken.has(word) : text.includes(word);
      if (hit && word.length > (best?.length ?? 0)) best = { name, length: word.length };
    }
  }
  return best?.name ?? null;
}
