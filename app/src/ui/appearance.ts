import { setColorScheme, signal, Storage } from "nsh";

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
  Storage.setItem(storageKey, next).catch((error) => console.log(`[s1] theme save failed ${String(error)}`));
}

export async function restoreTheme() {
  const saved = await Storage.getItem(storageKey).catch(() => null);
  if (saved === "light" || saved === "dark" || saved === "system") apply(saved);
}
