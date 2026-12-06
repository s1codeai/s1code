import { signal } from "nsh";
import { targetRow } from "../navigation";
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

export function forProvider(agent: { agentId: string; name: string }, entry: SettingEntry): SettingEntry {
  return { ...entry, id: `${entry.id}-${agent.agentId}`, context: agent.name, open: () => selectProvider(agent.agentId) };
}
