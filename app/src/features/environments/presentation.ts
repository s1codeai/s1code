import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { failureDetail, isUnlinked, networkNames } from "../../shared/connection";
import { failureText } from "../../shared/failures";
import type { EnvironmentView, RouteView } from "../../store/types";
import type { GlyphKind } from "../../ui/Glyph";
import type { Tone } from "../../ui/styles";
import type { WayKind } from "./ways";

type Status = { text: string; glyph: GlyphKind; tone: Tone };

export const wayName = (kind: WayKind) => kind === "connect" ? t("route.connect") : networkNames[kind]();

export const routeNetworkName = (route: RouteView) => wayName(route.connect ? "connect" : route.network);

export const agentsText = (count: number) => count ? tn("machines.agents", count) : t("machines.noAgents");

export function signInRecovery(env: EnvironmentView): "pair" | "connect" | undefined {
  if (!env.enabled || env.phase !== "blocked" || env.failure !== "authentication") return undefined;
  const refused = env.routes.filter((route) => route.signInRefused);
  if (refused.some((route) => !route.connect)) return "pair";
  return refused.length ? "connect" : undefined;
}

const muted = (text: string, glyph: GlyphKind = "idle"): Status => ({ text, glyph, tone: "3" });
const failed = (text: string, glyph: GlyphKind = "destructive"): Status => ({ text, glyph, tone: "destructive" });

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
    if (!reason) return muted(again ? t("connection.reconnecting") : t("connection.connecting"), "spin");
    return failed(again ? t("connection.reconnectingAfter", { reason }) : t("env.status.failedWithReason", { reason }), "spin");
  },
  blocked: (env) => {
    const reason = failureReason(env);
    return failed(reason ? t("env.status.failedWithReason", { reason }) : t("env.status.failed"));
  },
};

export function environmentStatus(env: EnvironmentView | undefined): Status {
  if (!env) return muted(t("connection.offlineShort"));
  if (isUnlinked(env)) return { text: failureDetail("notLinked"), glyph: "warning", tone: "warning" };
  if (!env.enabled) return muted(t("env.status.off"));
  if (env.phase === "blocked" && env.failure === "authentication") return failed(failureDetail(env.failure));
  if (env.phase === "blocked" && (env.failure === "daemonUpdateRequired" || env.failure === "clientUpdateRequired")) {
    return { text: failureDetail(env.failure), glyph: "warning", tone: "warning" };
  }
  if (env.phase !== "connected" && env.failure === "approvalPending") {
    return { text: t("remote.failure.approvalPending"), glyph: "warning", tone: "warning" };
  }
  return statuses[env.phase](env);
}
