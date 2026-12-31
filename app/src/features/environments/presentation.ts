import { t } from "nsh/i18n";
import { joinDots, tn } from "../../i18n/format";
import { answered, failureDetail, networkNames } from "../../shared/connection";
import { failureText } from "../../shared/failures";
import type { EnvironmentView, RouteView } from "../../store/types";
import type { GlyphKind } from "../../ui/Glyph";
import type { Tone } from "../../ui/styles";
import type { WayKind } from "./ways";

type Status = { text: string; detail?: string; glyph: GlyphKind; tone: Tone };

export const wayName = (kind: WayKind) => kind === "connect" ? t("route.connect") : networkNames[kind]();

export const routeNetworkName = (route: RouteView) => {
  const name = wayName(route.connect ? "connect" : route.network);
  return route.carrier ? joinDots([name, networkNames[route.carrier]()]) : name;
};

export const agentsText = (count: number) => count ? tn("machines.agents", count) : t("machines.noAgents");

const hasConnect = (env: EnvironmentView) => env.routes.some((route) => route.connect);

export const isBarred = (env: EnvironmentView) => answered(env) === "deviceRemoved" || answered(env) === "requestDenied";

export const canAsk = (env: EnvironmentView) => isBarred(env) && hasConnect(env);

export function signInRecovery(env: EnvironmentView): "pair" | "connect" | undefined {
  if (!env.enabled || env.phase !== "blocked") return undefined;
  if (isBarred(env)) return hasConnect(env) ? undefined : "pair";
  if (env.failure !== "authentication") return undefined;
  const refused = env.routes.filter((route) => route.signInRefused);
  if (refused.some((route) => !route.connect)) return "pair";
  return refused.length ? "connect" : undefined;
}

const muted = (text: string, glyph: GlyphKind = "idle"): Status => ({ text, glyph, tone: "3" });
const failed = (text: string): Status => ({ text, glyph: "destructive", tone: "destructive" });

function failureReason(env: EnvironmentView): string | undefined {
  if (env.restoreError) return failureText(env.restoreError);
  return env.failure ? failureDetail(env.failure) : undefined;
}

const statuses: Record<EnvironmentView["phase"], (env: EnvironmentView) => Status> = {
  available: () => muted(t("connection.available")),
  offline: () => muted(t("connection.offlineShort")),
  connecting: () => muted(t("connection.connecting"), "spin"),
  connected: () => muted(t("env.status.connected"), "success"),
  backoff: (env) => {
    const again = env.connection === "reconnecting";
    const reason = failureReason(env);
    const status = muted(again ? t("connection.reconnecting") : t("connection.connecting"), "spin");
    return { ...status, detail: reason && (again ? t("connection.reconnectingAfter", { reason }) : t("env.status.failedWithReason", { reason })) };
  },
  blocked: (env) => failed(failureReason(env) ?? t("env.status.failed")),
};

export function environmentStatus(env: EnvironmentView | undefined): Status {
  if (!env) return muted(t("connection.offlineShort"));
  const answer = answered(env);
  if (answer === "sharingOff" || answer === "notLinked") return muted(failureDetail(answer));
  if (answer) return { text: failureDetail(answer), glyph: "warning", tone: "warning" };
  if (!env.enabled) return muted(t("env.status.off"));
  if (env.phase === "blocked" && env.failure === "authentication") return failed(failureDetail(env.failure));
  if (env.phase === "blocked" && (env.failure === "daemonUpdateRequired" || env.failure === "clientUpdateRequired")) {
    return { text: failureDetail(env.failure), glyph: "warning", tone: "warning" };
  }
  return statuses[env.phase](env);
}

export const isRetrying = (env: EnvironmentView) => env.phase === "backoff" && environmentStatus(env).glyph === "spin";
