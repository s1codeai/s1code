import { setSettingsOpen, type SettingsSubpage } from "../../../shared/dialogs";
import { agentOf } from "../../../store/session";
import { setSettingsTarget } from "../../environments/target";
import { openSetting, openSettingEntry } from "../navigation";
import type { SettingEntry } from "../rows";
import { runtimeEntries } from "./runtime";

type Owner = { agentId: string; name: string };

export const forProvider = (agent: Owner, entry: SettingEntry): SettingEntry => (
  { ...entry, id: `${entry.id}-${agent.agentId}`, context: agent.name, subpage: { kind: "agent", id: agent.agentId } }
);

export const forCommand = (agent: Owner, entry: SettingEntry): SettingEntry => (
  { ...forProvider(agent, entry), subpage: { kind: "agentCommand", id: agent.agentId } }
);

export function locateAgent(agentId: string, envId: string) {
  const agent = agentOf(agentId, envId);
  if (!agent) return;
  const entries = runtimeEntries(agent.kind);
  const field = agent.health?.message === "shadowHomeInvalid" ? entries.shadowHomePath : entries.binaryPath;
  if (field) openSettingEntry("agents", forCommand(agent, field));
}

export function openProviderSettings(target?: { envId: string; agentId: string; action?: "locate" }) {
  if (target) setSettingsTarget(target.envId);
  const page: SettingsSubpage | null = target ? { kind: "agent", id: target.agentId } : null;
  if (target?.action === "locate") locateAgent(target.agentId, target.envId);
  else openSetting("agents", undefined, undefined, page);
  setSettingsOpen(true);
}
