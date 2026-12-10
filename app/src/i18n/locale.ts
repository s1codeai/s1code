import { platform, signal } from "nsh";
import { readStored, writeStored } from "../lib/persisted";
import { setLocale, t } from "nsh/i18n";

const dynamicT = t as (key: string, options?: Record<string, unknown>) => string;

export function translate(key: string, options?: Record<string, unknown>) {
  return dynamicT(key, options);
}

const thisPC = () => t("env.thisPC");
const revealInExplorer = () => t("files.revealInExplorer");

const desktopLabels = {
  "env.local": [thisPC, () => t("env.local")],
  "details.thisMac": [thisPC, () => t("details.thisMac")],
  "settings.env.thisMac": [thisPC, () => t("settings.env.thisMac")],
  "settings.provider.detected": [() => t("settings.provider.detectedOnPC"), () => t("settings.provider.detected")],
  "editor.finder": [() => t("editor.explorer"), () => t("editor.finder")],
  "files.revealInFinder": [revealInExplorer, () => t("files.revealInFinder")],
  "settings.env.reveal": [revealInExplorer, () => t("settings.env.reveal")],
  "settings.workspace.reveal": [revealInExplorer, () => t("settings.workspace.reveal")],
} satisfies Record<string, readonly [windows: () => string, other: () => string]>;

export function desktopText(key: keyof typeof desktopLabels): string {
  const [windows, other] = desktopLabels[key];
  return platform.os === "windows" ? windows() : other();
}

export type LocaleChoice = "en" | "zh-CN" | "system";

const storageKey = "locale";
const choice = signal<LocaleChoice>("en");

export const localeChoice = () => choice();

function apply(next: LocaleChoice) {
  choice.set(next);
  setLocale(next === "system" ? null : next);
}

export function chooseLocale(next: LocaleChoice): Promise<void> {
  apply(next);
  return writeStored(storageKey, next);
}

export async function restoreLocale() {
  apply("en");
  const saved = await readStored(storageKey);
  if (saved === "en" || saved === "zh-CN" || saved === "system") apply(saved);
}
