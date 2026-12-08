import { token } from "nsh";
import { t } from "nsh/i18n";
import type { EnvironmentView, RouteView } from "../../../store/types";
import type { Tone } from "../../../ui/styles";
import { isUnlinked } from "../presentation";

export type RouteState = "in-use" | "standby" | "trying" | "down" | "idle" | "refused" | "offered";

const phaseState: Record<EnvironmentView["phase"], RouteState> = {
  available: "idle",
  offline: "down",
  connecting: "trying",
  backoff: "trying",
  connected: "standby",
  blocked: "down",
};

export function routeState(env: EnvironmentView, route: RouteView): RouteState {
  if (route.inUse) return "in-use";
  if (route.signInRefused) return "refused";
  if (!env.enabled) return "idle";
  return isUnlinked(env) ? "down" : phaseState[env.phase];
}

export const routeStyles: Record<RouteState, {
  label: () => string;
  stroke: () => string;
  tone: Tone;
  width: number;
  dash: number[];
}> = {
  "in-use": { label: () => t("remote.route.inUse"), stroke: () => token("success"), tone: "success", width: 2, dash: [] },
  standby: { label: () => t("env.map.standby"), stroke: () => token("fg-3"), tone: "3", width: 1, dash: [] },
  trying: { label: () => t("env.map.trying"), stroke: () => token("warning"), tone: "warning", width: 1.5, dash: [5, 4] },
  down: { label: () => t("connection.available"), stroke: () => token("destructive"), tone: "destructive", width: 1, dash: [3, 4] },
  idle: { label: () => t("env.map.idle"), stroke: () => token("fg-4"), tone: "3", width: 1, dash: [2, 4] },
  refused: { label: () => t("env.map.refused"), stroke: () => token("destructive"), tone: "destructive", width: 1.5, dash: [6, 3] },
  offered: { label: () => t("env.map.offered"), stroke: () => token("fg-4"), tone: "3", width: 1, dash: [5, 5] },
};
