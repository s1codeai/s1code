import { platform, signal, UrlScheme } from "nsh";
import { t } from "nsh/i18n";
import { joinSentences } from "../../i18n/format";
import { watch } from "../../lib/reactive";
import { isUnlinked, needsReconnect } from "../../shared/connection";
import { confirmAndRun } from "../../shared/confirm";
import { copyText, report, reportAsync } from "../../shared/feedback";
import { environmentName } from "../../shared/names";
import {
  forgetEnvironment,
  introduceDevice,
  openPairingUrl,
  previewPairing,
  removeEnvironmentRoute,
  requestAccess,
  reorderEnvironmentRoutes,
  retryEnvironment,
  setEnvironmentEnabled,
  setEnvironmentPinned,
  setEnvironmentSshAlias,
  stopEnvironmentRoutes,
} from "../../store/environments";
import type { ActionResult, ConnectEnvironmentView, EnvironmentView, PairingPreview, RouteView } from "../../store/types";
import { connectHosts, leaveConnectRoute } from "../../store/connect";
import { environmentOf, environments, LOCAL, localEnvironment } from "../../store/session";
import { signedIn } from "./accountState";
import { isListed, leaveConnect } from "./connectHost";
import { wayName } from "./presentation";
import { routeOrder, type Way, works } from "./ways";

export type AddWay = "ssh" | "connect" | "link";

export type AddRequest = {
  way?: AddWay;
  host?: string;
  address?: string;
  to?: { envId: string; again?: boolean };
  incoming?: Promise<PairingPreview>;
};

export const addRequest = signal<AddRequest | null>(null);

export const openAddMachine = () => addRequest.set({});
export const openAddMachineBy = (way: AddWay) => addRequest.set({ way });
export const openAddWay = (envId: string, way: AddWay) => addRequest.set({ way, to: { envId } });
export const openSignInAgain = (envId: string, options: { way?: AddWay; host?: string; address?: string } = {}) =>
  addRequest.set({ ...options, to: { envId, again: true } });

export function includesPairingCode(value: string) {
  const address = value.trim();
  return /^s1code:\/\/pair\?/i.test(address) || (/^[a-z][a-z0-9+.-]*:\/\//i.test(address) && address.includes("#"));
}

const LOOPBACK = /(?:^|:\/\/)(?:localhost|127(?:\.\d{1,3}){3}|\[::1\])(?=[:/?#&]|$)/i;

export const worksOnlyThere = (link: string) => LOOPBACK.test(link.trim().replaceAll("%3A", ":").replaceAll("%2F", "/"));

export const defaultDeviceName = () => (platform.os === "web" ? t("remote.pair.webDevice") : t("remote.pair.appDevice"));

export const ownDeviceName = () => (platform.os === "web" ? undefined : localEnvironment()?.advertisedLabel) || defaultDeviceName();

export const trackDeviceName = () => watch(() => platform.os === "web" ? undefined : localEnvironment()?.advertisedLabel, (name) => {
  if (name) introduceDevice(name);
});

export const sshAvailable = () => platform.os !== "web";

function receivePairingUrl(raw: string) {
  const incoming = openPairingUrl(raw);
  if (!incoming) return;
  if (incoming.cleanUrl) UrlScheme.setUrl(incoming.cleanUrl);
  addRequest.set({ incoming: previewPairing(incoming.link) });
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

export const askAgain = (env: EnvironmentView) => report(requestAccess(env.envId));

export function toggleEnabled(env: EnvironmentView) {
  reportAsync(disconnectResult(setEnvironmentEnabled(env.envId, !env.enabled)));
}

export function saveSshAlias(env: EnvironmentView, alias: string) {
  reportAsync(setEnvironmentSshAlias(env.envId, alias));
}

export const orderWays = (env: EnvironmentView, keys: readonly string[]) =>
  reportAsync(reorderEnvironmentRoutes(env.envId, routeOrder(env.routes, keys)));

export const stopWays = (env: EnvironmentView, ways: readonly Way[]) =>
  reportAsync(stopEnvironmentRoutes(env.envId, ways.flatMap((way) => way.routes.map((route) => route.id))));

export const preferWay = (env: EnvironmentView, way: Way) => orderWays(env, [way.key]);

export function withoutWay(env: EnvironmentView, way: Way) {
  const spare = env.routes.some((route) => !way.routes.some((own) => own.id === route.id) && !route.stopped && works(route));
  return { body: spare ? t("ways.switches") : t("ways.strands"), destructive: !spare };
}

async function dropRoutes(envId: string, routes: RouteView[]): Promise<ActionResult> {
  for (const route of routes) {
    const result = await disconnectResult(removeEnvironmentRoute(envId, route.id));
    if (!result.ok) return result;
  }
  return { ok: true };
}

export async function removeWay(env: EnvironmentView, way: Way) {
  await confirmAndRun({
    title: t("ways.removeTitle", { way: wayName(way.kind) }),
    target: { icon: "cloud", name: environmentName(env) },
    body: way.routes.some((route) => route.inUse) ? withoutWay(env, way).body : t("ways.removeBody"),
    action: t("ways.remove"),
    destructive: true,
  }, () => dropRoutes(env.envId, way.routes));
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

const removals = new Map<string, (result: ActionResult) => void>();

export function trackRemovals() {
  watch(environments, () => {
    for (const [envId, done] of removals) if (!environmentOf(envId)) done({ ok: true });
  });
}

async function remove(envId: string): Promise<ActionResult> {
  const released = disconnectResult(forgetEnvironment(envId));
  const gone = new Promise<ActionResult>((resolve) => removals.set(envId, resolve));
  try {
    return await Promise.race([released, gone]);
  } finally {
    removals.delete(envId);
  }
}

export async function forget(env: EnvironmentView) {
  const name = environmentName(env);
  const managed = env.routes.some((route) => route.network === "ssh");
  const listed = env.routes.some((route) => route.connect) && !isUnlinked(env);
  const host = env.connection === "online" ? connectHosts()[env.envId] : undefined;
  const unlinks = listed && signedIn() && (!host || (host.canLink && isListed(host)));
  const devices = host?.devices.filter((device) => device.state === "approved").length ?? 0;
  await confirmAndRun({
    title: t("remote.forget.title", { name }),
    body: joinSentences([
      t("remote.forget.body", { name }),
      managed ? t("remote.forget.sshBody") : "",
      listed && !unlinks ? t("remote.forget.relayBody") : "",
    ]),
    option: unlinks ? { label: t("remote.forget.relayOption"), checked: devices <= 1 } : undefined,
    action: t("remote.forget.action"),
    destructive: true,
  }, (_, unlink) => unlink ? leaveConnect(env.envId, { envId: env.envId, name }, () => remove(env.envId)) : remove(env.envId));
}

function dropConnect(envId: string): Promise<ActionResult> {
  const routes = environmentOf(envId)?.routes ?? [];
  if (!routes.some((route) => route.connect)) return Promise.resolve({ ok: true });
  return routes.every((route) => route.connect) ? remove(envId) : leaveConnectRoute(envId);
}

export function deregister(listed: ConnectEnvironmentView) {
  const envId = listed.currentHost ? LOCAL : listed.envId;
  return confirmAndRun({
    title: t("connect.deregisterTitle", { name: listed.label }),
    body: t("connect.deregisterBody"),
    action: t("connect.deregister"),
    destructive: true,
  }, () => leaveConnect(envId, { envId: listed.envId, name: listed.label }, () => dropConnect(envId)));
}
