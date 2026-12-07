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

export function chooseTheme(next: ThemeChoice): Promise<void> {
  apply(next);
  return writeStored(storageKey, next);
}

export async function restoreTheme() {
  const saved = await readStored(storageKey);
  if (saved === "light" || saved === "dark" || saved === "system") apply(saved);
}
