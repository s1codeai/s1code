import { t } from "nsh/i18n";
import { groupBy } from "../../../lib/collections";
import { agentsIn } from "../../../store/session";
import type { AgentKind, AgentView } from "../../../store/types";
import { agentBrand, driverName } from "./runtime";
import { providerPlan } from "./status";

export type AgentGroup = { key: string; kind: AgentKind; name: string; accounts: AgentView[] };

const ownKind = (agent: AgentView) => agent.kind === "acp" ? agent.agentId : agent.kind;

export function agentGroups(agents: AgentView[]): AgentGroup[] {
  return [...groupBy(agents, ownKind)].flatMap(([key, accounts]) => {
    const first = accounts[0];
    return first ? [{ key, kind: first.kind, name: accounts.length > 1 ? driverName(first.kind) : first.name, accounts }] : [];
  });
}

export const accountsOf = (agent: AgentView, envId: string) => agentsIn(envId).filter((entry) => ownKind(entry) === ownKind(agent));

export function accountName(agent: AgentView | undefined): string {
  if (!agent) return "";
  const driver = driverName(agent.kind);
  const named = agent.kind === "acp" || agent.name.startsWith(agentBrand({ kind: agent.kind, name: driver }));
  return named ? agent.name : t("settings.agents.accountName", { agent: driver, account: agent.name });
}

const ownName = (agent: AgentView) => agent.name.replace(driverName(agent.kind), "").trim();

export const accountTitle = (agent: AgentView) => agent.name === driverName(agent.kind) ? t("settings.agents.defaultAccount") : agent.name;

export const accountInitial = (agent: AgentView) => (Array.from(ownName(agent) || accountTitle(agent))[0] ?? "").toUpperCase();

export const accountInitials = (agents: AgentView[]) =>
  new Map(agentGroups(agents).filter((group) => group.accounts.length > 1)
    .flatMap((group) => group.accounts.filter(ownName).map((agent) => [agent.agentId, accountInitial(agent)] as const)));

export function repeatedAccount(agent: AgentView, accounts: AgentView[]): AgentView | undefined {
  const email = agent.health?.email;
  if (!email || agent.health?.authStatus !== "authenticated") return undefined;
  return accounts.find((other) => other.agentId !== agent.agentId
    && other.health?.email === email && providerPlan(other, true) === providerPlan(agent, true));
}

export const sameAccountAs = (agent: AgentView, envId: string) => repeatedAccount(agent, accountsOf(agent, envId));

export function freeName(base: string, taken: ReadonlySet<string>): string {
  let name = base;
  for (let index = 2; taken.has(name); index++) name = `${base} ${index}`;
  return name;
}

export const unusedName = (kind: AgentKind, base: string, envId: string, self?: string) =>
  freeName(base, new Set(agentsIn(envId).filter((agent) => agent.kind === kind && agent.agentId !== self).map((agent) => agent.name)));
