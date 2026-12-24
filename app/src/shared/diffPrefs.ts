import { prefs, updatePrefs } from "../features/settings/prefs";
import { defaultEnvId, settingsIn } from "../store/session";
import type { DiffSettingsView } from "../store/types";
import { diffColors } from "../ui/PatchView";

export const diffPrefs = (): DiffSettingsView => prefs().diff ?? settingsIn(defaultEnvId()).diff;
export function setDiffPrefs(change: Partial<DiffSettingsView>) {
  const initial = settingsIn(defaultEnvId()).diff;
  return updatePrefs((current) => ({ ...current, diff: { ...(current.diff ?? initial), ...change } }));
}
export const diffTones = () => diffColors[diffPrefs().colorScheme];
