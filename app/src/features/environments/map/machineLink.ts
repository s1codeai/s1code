import { token } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../../i18n/format";
import { agentsIn, LOCAL, threads } from "../../../store/session";
import type { EnvironmentView, RouteNetwork } from "../../../store/types";
import type { Tone } from "../../../ui/styles";
import { rowState } from "../../sidebar/view";
import { environmentStatus, isUnlinked } from "../presentation";

export type LinkState = "up" | "trying" | "refused" | "down" | "off";

const phases: Record<EnvironmentView["phase"], LinkState> = {
  available: "down",
  offline: "down",
  connecting: "trying",
  connected: "up",
  backoff: "trying",
  blocked: "refused",
};

const needsYou = new Set<EnvironmentView["failure"]>(["approvalPending", "daemonUpdateRequired", "clientUpdateRequired"]);

export function linkState(env: EnvironmentView): LinkState {
  if (env.kind === "local") {
    if (env.connection === "online") return "up";
    return env.connection === "connecting" ? "trying" : "down";
  }
  if (!env.enabled) return "off";
  if (env.phase !== "connected" && (isUnlinked(env) || needsYou.has(env.failure))) return "refused";
  return phases[env.phase];
}

export const linkStyles: Record<LinkState, { stroke: () => string; dash: number[]; port: string }> = {
  up: { stroke: () => token("fg-4"), dash: [], port: "border-success bg-success" },
  trying: { stroke: () => token("fg-4"), dash: [4, 4], port: "border-fg-4 bg-raised" },
  refused: { stroke: () => token("warning"), dash: [4, 4], port: "border-warning bg-warning" },
  down: { stroke: () => token("fg-4"), dash: [2, 5], port: "border-fg-4 bg-raised" },
  off: { stroke: () => token("line-2"), dash: [2, 5], port: "border-line-2 bg-raised" },
};

const networks: Record<RouteNetwork, () => string> = {
  loopback: () => t("route.loopback"),
  lan: () => t("machines.lan"),
  tailnet: () => t("route.tailnet"),
  vpn: () => t("route.vpn"),
  public: () => t("route.public"),
  ssh: () => t("route.ssh"),
};

export function linkNetwork(env: EnvironmentView): string | undefined {
  if (env.kind === "local") return t("transport.local");
  const route = env.routes.find((entry) => entry.inUse) ?? env.routes[0];
  if (!route) return undefined;
  return route.connect ? t("route.connect") : networks[route.network]();
}

export type MachineWork = { waiting: number; running: number; agents: number };

export function machineWork(envId: string): MachineWork {
  const states = threads().filter((thread) => thread.envId === envId).map(rowState);
  return {
    waiting: states.filter((state) => state === "attention").length,
    running: states.filter((state) => state === "working").length,
    agents: agentsIn(envId).filter((agent) => agent.available).length,
  };
}

const quiet = (text: string): { text: string; tone: Tone } => ({ text, tone: "3" });

function workNote(work: MachineWork): { text: string; tone: Tone } {
  if (work.waiting) return { text: tn("machines.needYou", work.waiting), tone: "warning" };
  if (work.running) return { text: tn("machines.running", work.running), tone: "2" };
  return quiet(tn("machines.agents", work.agents));
}

const linkNotes: Record<LinkState, (env: EnvironmentView, work: MachineWork) => { text: string; tone: Tone }> = {
  up: (_, work) => workNote(work),
  trying: () => quiet(t("connection.connecting")),
  refused: (env) => ({ text: environmentStatus(env).text, tone: "warning" }),
  down: () => quiet(t("connection.offlineShort")),
  off: () => quiet(t("env.status.off")),
};

export const machineNote = (env: EnvironmentView, work: MachineWork) => linkNotes[linkState(env)](env, work);

export const machineIcon = (env: EnvironmentView) => env.envId === LOCAL ? "laptop" as const : "cloud" as const;
