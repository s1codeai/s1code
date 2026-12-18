import { signal } from "nsh";
import { setSettingsOpen } from "../../../shared/dialogs";
import { setSettingsTarget } from "../../environments/target";
import { openSetting, targetRow } from "../navigation";
import type { SettingEntry } from "../rows";

export type ProviderAction = "signIn" | "locate";
type ProviderPage = { type: "overview" } | { type: "add" } | { type: "detail"; id: string; action?: ProviderAction };

export const providerPage = signal<ProviderPage>({ type: "overview" });
export function showProviders() {
  targetRow.set(null);
  providerPage.set({ type: "overview" });
}
export function addProvider() {
  targetRow.set(null);
  providerPage.set({ type: "add" });
}
export function selectProvider(id: string, action?: ProviderAction) {
  targetRow.set(null);
  providerPage.set({ type: "detail", id, action });
}

export function openProviderSettings(target?: { envId: string; agentId: string; action?: ProviderAction }) {
  if (target) {
    setSettingsTarget(target.envId);
    selectProvider(target.agentId, target.action);
  } else showProviders();
  openSetting("providers");
  setSettingsOpen(true);
}

export function forProvider(agent: { agentId: string; name: string }, entry: SettingEntry): SettingEntry {
  return { ...entry, id: `${entry.id}-${agent.agentId}`, context: agent.name, open: () => selectProvider(agent.agentId) };
}
