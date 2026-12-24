import { platform, signal, UrlScheme } from "nsh";
import { t } from "nsh/i18n";
import { needsReconnect } from "../../shared/connection";
import { confirmAndRun } from "../../shared/confirm";
import { copyText, report, reportAsync } from "../../shared/feedback";
import { environmentName } from "../../shared/names";
import {
  forgetEnvironment,
  openPairingUrl,
  previewPairing,
  removeEnvironmentRoute,
  reorderEnvironmentRoutes,
  retryEnvironment,
  setEnvironmentEnabled,
  setEnvironmentPinned,
  setEnvironmentSshAlias,
} from "../../store/environments";
import type { ActionResult, EnvironmentView, PairingPreview, RouteView } from "../../store/types";
import { isUnlinked } from "./presentation";

export type PairRequest = {
  address?: string;
  expected?: string;
  route?: { envId: string; name: string };
  incoming?: Promise<PairingPreview>;
  ssh?: boolean;
};

export const pairRequest = signal<PairRequest | null>(null);

export function includesPairingCode(value: string) {
  const address = value.trim();
  return /^s1code:\/\/pair\?/i.test(address) || (/^[a-z][a-z0-9+.-]*:\/\//i.test(address) && address.includes("#"));
}

export const defaultDeviceName = () => (platform.os === "web" ? t("remote.pair.webDevice") : t("remote.pair.appDevice"));

export function openPairDialog() {
  pairRequest.set({});
}

export const sshAvailable = () => platform.os !== "web";

export function openSshDialog() {
  pairRequest.set({ ssh: true });
}

export function openAddRoute(env: EnvironmentView) {
  pairRequest.set({ route: { envId: env.envId, name: environmentName(env) } });
}

function receivePairingUrl(raw: string) {
  const incoming = openPairingUrl(raw);
  if (!incoming) return;
  if (incoming.cleanUrl) UrlScheme.setUrl(incoming.cleanUrl);
  pairRequest.set({ incoming: previewPairing(incoming.link) });
}

export function receivePairingLinks(): () => void {
  const page = platform.os === "web" ? UrlScheme.url() : null;
  if (page) receivePairingUrl(page);
  return UrlScheme.on("open", (open) => receivePairingUrl(open.url));
}

export const canRetry = (env: EnvironmentView) =>
  env.kind === "remote" || (platform.os !== "web" && needsReconnect(env));

export function retry(env: EnvironmentView) {
  report(retryEnvironment(env.envId));
}

async function disconnectResult(action: Promise<ActionResult>): Promise<ActionResult> {
  const result = await action;
  if (result.code !== "sshReleaseUnconfirmed") return result;
  report(result, undefined, null);
  return { ok: true };
}

export function toggleEnabled(env: EnvironmentView) {
  reportAsync(disconnectResult(setEnvironmentEnabled(env.envId, !env.enabled)));
}

export function saveSshAlias(env: EnvironmentView, alias: string) {
  reportAsync(setEnvironmentSshAlias(env.envId, alias));
}

export function moveRoute(env: EnvironmentView, route: RouteView, offset: -1 | 1) {
  const ids = env.routes.map((entry) => entry.id);
  const from = ids.indexOf(route.id);
  const to = from + offset;
  if (from < 0 || to < 0 || to >= ids.length) return;
  ids.splice(from, 1);
  ids.splice(to, 0, route.id);
  reportAsync(reorderEnvironmentRoutes(env.envId, ids));
}

export async function removeRoute(env: EnvironmentView, route: RouteView) {
  await confirmAndRun({
    title: t("remote.route.removeTitle"),
    target: { icon: "cloud", name: route.origin },
    body: t("remote.route.removeBody", { name: environmentName(env) }),
    action: t("remote.route.remove"),
    destructive: true,
  }, () => disconnectResult(removeEnvironmentRoute(env.envId, route.id)));
}

export function copyDiagnostics(env: EnvironmentView) {
  copyText(JSON.stringify({
    environment: env.envId,
    name: environmentName(env),
    serverVersion: env.serverVersion ?? null,
    enabled: env.enabled,
    connection: env.connection,
    phase: env.phase,
    attempt: env.attempt,
    failure: env.failure ?? null,
    error: env.error ?? null,
    rejection: env.rejection ?? null,
    restoreError: env.restoreError ?? null,
    diagnosis: env.diagnosis ?? null,
    routes: env.routes.map((route) => ({
      origin: route.origin,
      network: route.network,
      inUse: route.inUse,
      learned: route.learned,
      signInRefused: route.signInRefused,
      lastOutcome: route.lastOutcome ?? null,
    })),
  }, null, 2), "diagnostics");
}

export function togglePinned(env: EnvironmentView) {
  reportAsync(setEnvironmentPinned(env.envId, !env.pinned));
}

export async function forget(env: EnvironmentView) {
  const name = environmentName(env);
  const relay = env.routes.some((route) => route.connect);
  const unlinked = isUnlinked(env) && relay && env.routes.every((route) => route.connect);
  const account = unlinked ? t("remote.forget.unlinkedBody") : t("remote.forget.relayBody");
  await confirmAndRun({
    title: t("remote.forget.title", { name }),
    target: { icon: "cloud", name },
    body: [t("remote.forget.body"), relay ? account : "", t("remote.forget.separate")].filter(Boolean).join(" "),
    action: t("remote.forget.action"),
    destructive: true,
  }, () => disconnectResult(forgetEnvironment(env.envId)));
}
