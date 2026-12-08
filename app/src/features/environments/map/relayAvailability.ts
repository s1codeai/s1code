import { cleanup, signal } from "nsh";
import { t } from "nsh/i18n";
import { latest, watch } from "../../../lib/reactive";
import { failureText } from "../../../shared/failures";
import { checkConnectEnvironment } from "../../../store/connect";
import type { ConnectEnvironmentView, ConnectListView, FailureCode } from "../../../store/types";
import type { GlyphKind } from "../../../ui/Glyph";

export type RelayAvailability =
  | { kind: "checking" | "online" }
  | { kind: "offline" | "error"; code: FailureCode | null };

const offlineCodes = new Set<FailureCode>([
  "tunnelDown", "tunnelPending", "tunnelNotEnabled", "originUnreachable",
  "remoteEndpointUnavailable", "remoteDns", "remoteTls", "remoteRefused", "remoteTimeout",
]);

const checking: RelayAvailability = { kind: "checking" };

const glyphs: Record<RelayAvailability["kind"], GlyphKind> = {
  checking: "spin",
  online: "success",
  offline: "idle",
  error: "destructive",
};

const labels: Record<RelayAvailability["kind"], () => string> = {
  checking: () => t("env.map.relayChecking"),
  online: () => t("env.map.relayOnline"),
  offline: () => t("env.map.relayOffline"),
  error: () => t("env.map.relayError"),
};

export function relayStatus(availability: RelayAvailability = checking, named = false) {
  const reason = "code" in availability ? failureText(availability.code) : null;
  const state = named ? t("connect.notAdded") : t("env.map.offered");
  const text = t("env.map.accountStatus", { state, relay: labels[availability.kind]() });
  return { text, glyph: glyphs[availability.kind], reason };
}

export function useRelayAvailability(
  list: () => ConnectListView | undefined,
  notAdded: () => ConnectEnvironmentView[],
) {
  const results = signal(new Map<string, RelayAvailability>());
  const newest = latest();
  cleanup(() => { newest(); });
  watch(list, (loaded) => {
    const current = newest();
    results.set(new Map());
    if (!loaded) return;
    for (const env of notAdded()) {
      const settle = (availability: RelayAvailability) => {
        if (current()) results.update((previous) => new Map(previous).set(env.envId, availability));
      };
      void checkConnectEnvironment(env.envId).then(({ ok, code }) => {
        if (ok) settle({ kind: "online" });
        else settle({ kind: code && offlineCodes.has(code) ? "offline" : "error", code: code ?? null });
      }, () => settle({ kind: "error", code: null }));
    }
  });
  return results;
}
