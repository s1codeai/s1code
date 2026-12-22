import { prefs, setPref } from "../features/settings/prefs";
import { defaultEnvId, settingsIn } from "../store/session";
import type { DiffSettingsView } from "../store/types";
import { diffColors } from "../ui/PatchView";

export const diffPrefs = (): DiffSettingsView => prefs().diff ?? settingsIn(defaultEnvId()).diff;
export const setDiffPrefs = (change: Partial<DiffSettingsView>) => setPref("diff", { ...diffPrefs(), ...change });
export const diffTones = () => diffColors[diffPrefs().colorScheme];
