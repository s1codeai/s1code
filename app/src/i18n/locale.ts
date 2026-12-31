import { localeSettings, platform } from "nsh";
import { devicePreference } from "../lib/persisted";
import { logProblem } from "../lib/problems";
import { setLocale, t, type LocaleTag } from "nsh/i18n";

const dynamicT = t as (key: string, options?: Record<string, unknown>) => string;

export function translate(key: string, options?: Record<string, unknown>) {
  return dynamicT(key, options);
}

type Desktop = "windows" | "linux" | "mac";
type Label = (options?: { locale: LocaleTag }) => string;

const desktops: Record<typeof platform.os, Desktop> = { windows: "windows", linux: "linux", macos: "mac", web: "linux", ios: "mac", android: "mac" };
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
  const options = locale && { locale };
  if (platform.os === "web" && (key === "env.local" || key === "details.thisMac" || key === "settings.env.thisMac")) {
    return t("env.webHost", options);
  }
  return desktopLabels[key][desktops[platform.os]](options);
}

export type LocaleChoice = "en" | "zh-CN" | "system";

export function languageFor(languages: readonly string[]): LocaleTag {
  const known = languages.find((tag) => /^(en|zh)(-|$)/i.test(tag));
  if (!known) return "en";
  return /^zh/i.test(known) ? "zh-CN" : known;
}

let ofSystem: LocaleTag | undefined;

function systemLocale(): LocaleTag {
  ofSystem ??= languageFor(localeSettings().languages);
  return ofSystem;
}

const apply = (next: LocaleChoice) => setLocale(next === "system" ? systemLocale() : next);

const choice = devicePreference<LocaleChoice>("locale", "system", {
  parse: (raw) => raw === "en" || raw === "zh-CN" || raw === "system" ? raw : undefined,
  format: String,
}, { separate: true, apply });

export const localeChoice = () => choice();
export const localeOptions = (): { value: LocaleChoice; label: string }[] => [
  { value: "en", label: t("language.en") },
  { value: "zh-CN", label: t("language.zh") },
  { value: "system", label: t("language.system") },
];

export const chooseLocale = choice.set;

export async function restoreLocale() {
  apply("system");
  await choice.restore().catch((error: unknown) => logProblem("Could not read the language", error));
}
