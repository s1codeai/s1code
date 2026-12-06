import { setColorScheme, signal } from "nsh";
import { readStored, writeStored } from "../lib/persisted";

export type ThemeChoice = "light" | "dark" | "system";

const storageKey = "theme";
const choice = signal<ThemeChoice>("system");

export const themeChoice = () => choice();

function apply(next: ThemeChoice) {
  choice.set(next);
  setColorScheme(next);
}

export function chooseTheme(next: ThemeChoice) {
  apply(next);
  writeStored(storageKey, next).catch((error) => console.log(`[s1] theme save failed ${String(error)}`));
}

export async function restoreTheme() {
  const saved = await readStored(storageKey);
  if (saved === "light" || saved === "dark" || saved === "system") apply(saved);
}
