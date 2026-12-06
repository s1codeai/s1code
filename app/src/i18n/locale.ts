import { signal } from "nsh";
import { readStored, writeStored } from "../lib/persisted";
import { setLocale, t } from "nsh/i18n";

export function translate(key: string, options: Parameters<typeof t>[1]) {
  return t(key, options);
}

export type LocaleChoice = "en" | "zh-CN" | "system";

const storageKey = "locale";
const choice = signal<LocaleChoice>("en");

export const localeChoice = () => choice();

function apply(next: LocaleChoice) {
  choice.set(next);
  setLocale(next === "system" ? null : next);
}

export function chooseLocale(next: LocaleChoice) {
  apply(next);
  writeStored(storageKey, next).catch((error) => console.log(`[s1] locale save failed ${String(error)}`));
}

export async function restoreLocale() {
  apply("en");
  const saved = await readStored(storageKey);
  if (saved === "en" || saved === "zh-CN" || saved === "system") apply(saved);
}
