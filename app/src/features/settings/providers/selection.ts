import { signal } from "nsh";
import type { SettingEntry } from "../rows";

const selected = signal("");

export const selectedProvider = () => selected();
export const selectProvider = (id: string) => selected.set(id);

export function forProvider(agent: { agentId: string; name: string }, entry: SettingEntry): SettingEntry {
  return { ...entry, id: `${entry.id}-${agent.agentId}`, context: agent.name, open: () => selectProvider(agent.agentId) };
}
