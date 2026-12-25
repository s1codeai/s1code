import { localeSettings, platform, signal } from "nsh";
import { readStored, writeStored } from "../lib/persisted";
import { setLocale, t, type LocaleTag } from "nsh/i18n";

const dynamicT = t as (key: string, options?: Record<string, unknown>) => string;

export function translate(key: string, options?: Record<string, unknown>) {
  return dynamicT(key, options);
}

type Desktop = "windows" | "linux" | "mac";
type Label = (options?: { locale: LocaleTag }) => string;

const desktops: Record<typeof platform.os, Desktop> = { windows: "windows", linux: "linux", macos: "mac", web: "mac", ios: "mac", android: "mac" };
const thisPC: Label = (options) => t("env.thisPC", options);
const thisComputer: Label = (options) => t("env.thisComputer", options);
const revealInExplorer: Label = (options) => t("files.revealInExplorer", options);
const revealInFileManager: Label = (options) => t("files.revealInFileManager", options);

const desktopLabels = {
  "env.local": { windows: thisPC, linux: thisComputer, mac: (options) => t("env.local", options) },
  "details.thisMac": { windows: thisPC, linux: thisComputer, mac: (options) => t("details.thisMac", options) },
  "settings.env.thisMac": { windows: thisPC, linux: thisComputer, mac: (options) => t("settings.env.thisMac", options) },
  "settings.provider.detected": {
    windows: (options) => t("settings.provider.detectedOnPC", options),
    linux: (options) => t("settings.provider.detectedOnComputer", options),
    mac: (options) => t("settings.provider.detected", options),
  },
  "editor.finder": { windows: (options) => t("editor.explorer", options), linux: (options) => t("editor.fileManager", options), mac: (options) => t("editor.finder", options) },
  "files.revealInFinder": { windows: revealInExplorer, linux: revealInFileManager, mac: (options) => t("files.revealInFinder", options) },
  "settings.env.reveal": { windows: revealInExplorer, linux: revealInFileManager, mac: (options) => t("settings.env.reveal", options) },
  "settings.workspace.reveal": { windows: revealInExplorer, linux: revealInFileManager, mac: (options) => t("settings.workspace.reveal", options) },
} satisfies Record<string, Record<Desktop, Label>>;

export function desktopText(key: keyof typeof desktopLabels, locale?: LocaleTag): string {
  return desktopLabels[key][desktops[platform.os]](locale && { locale });
}

export type LocaleChoice = "en" | "zh-CN" | "system";

const storageKey = "locale";
const choice = signal<LocaleChoice>("system");

export const localeChoice = () => choice();

export function languageFor(languages: readonly string[]): LocaleTag {
  const known = languages.find((tag) => /^(en|zh)(-|$)/i.test(tag));
  if (!known) return "en";
  return /^zh/i.test(known) ? "zh-CN" : known;
}

function systemLocale(): LocaleTag {
  setLocale(null);
  return languageFor(localeSettings().languages);
}

function apply(next: LocaleChoice) {
  choice.set(next);
  setLocale(next === "system" ? systemLocale() : next);
}

export function chooseLocale(next: LocaleChoice): Promise<void> {
  apply(next);
  return writeStored(storageKey, next);
}

export async function restoreLocale() {
  apply("system");
  const saved = await readStored(storageKey);
  if (saved === "en" || saved === "zh-CN" || saved === "system") apply(saved);
}
