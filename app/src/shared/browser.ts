import { t } from "nsh/i18n";
import type { BrowserAppearance, BrowserProfileView, BrowserSettingsView, BrowserViewport } from "../store/types";

export const zoomLevels = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200];

export function viewportOptions(): { value: BrowserViewport; label: string; detail?: string }[] {
  return [
    { value: "fill", label: t("browser.fit") },
    { value: "phone", label: t("browser.phone"), detail: "390 × 844" },
    { value: "tablet", label: t("browser.tablet"), detail: "768 × 1024" },
    { value: "desktop", label: t("browser.desktop"), detail: "1440 × 900" },
  ];
}

export function appearanceOptions(): { value: BrowserAppearance; label: string }[] {
  return [
    { value: "system", label: t("theme.system") },
    { value: "light", label: t("theme.light") },
    { value: "dark", label: t("theme.dark") },
  ];
}

export function browserProfiles(settings: BrowserSettingsView): BrowserProfileView[] {
  return [
    { id: "default", name: t("browser.profileDefault") },
    ...settings.profiles,
    { id: "incognito", name: t("browser.private") },
  ];
}
