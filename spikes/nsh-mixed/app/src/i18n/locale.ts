import { signal, Storage } from "nsh";
import { setLocale } from "nsh/i18n";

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
  Storage.setItem(storageKey, next).catch((error) => console.log(`[spike] locale save failed ${String(error)}`));
}

export async function restoreLocale() {
  apply("en");
  const saved = await Storage.getItem(storageKey);
  if (saved === "en" || saved === "zh-CN" || saved === "system") apply(saved);
}
