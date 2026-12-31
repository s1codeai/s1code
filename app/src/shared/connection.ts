import { t } from "nsh/i18n";
import { failureText } from "./failures";
import type { Connection, EnvironmentView, OfflineReason, RemoteFailure, RouteNetwork, RouteView, Transport } from "../store/types";

export const networkNames: Record<RouteNetwork, () => string> = {
  loopback: () => t("route.loopback"),
  lan: () => t("route.lan"),
  tailnet: () => t("route.tailnet"),
  vpn: () => t("route.vpn"),
  public: () => t("route.public"),
  ssh: () => t("route.ssh"),
};

export const activeRoute = (env: EnvironmentView): RouteView | undefined =>
  env.routes.find((route) => route.id === env.activeRoute);

const transportNames: Record<Transport, (env: EnvironmentView) => string> = {
  local: () => t("transport.local"),
  connect: () => t("route.via", { network: t("route.connect") }),
  webSocket: (env) => {
    const route = activeRoute(env);
    return route ? t("route.via", { network: networkNames[route.network]() }) : t("transport.remote");
  },
};

const offlineTexts: Record<OfflineReason, (env: EnvironmentView) => string> = {
  daemonMissing: () => t("connection.daemonMissing"),
  daemonStartFailed: () => t("connection.daemonStartFailed"),
  daemonStartTimeout: () => t("connection.daemonStartTimeout"),
  daemonBusy: () => t("connection.daemonBusy"),
  rejected: (env) => (env.rejection === "protocolMismatch" ? t("connection.protocolMismatch") : t("connection.offline")),
  daemonUnreachable: () => t("connection.daemonUnreachable"),
  disconnected: () => t("connection.offline"),
};

const unreachable = () => t("remote.failure.unreachable");
const relay = () => t("remote.failure.relay");

const remoteFailureTexts: Record<RemoteFailure, () => string> = {
  permission: () => t("remote.failure.permission"),
  invalidLink: () => t("failure.invalidPairingLink"),
  authentication: () => t("remote.route.signInRefused"),
  unsupported: () => t("connection.protocolMismatch"),
  daemonUpdateRequired: () => t("connection.daemonUpdateRequired"),
  clientUpdateRequired: () => t("connection.clientUpdateRequired"),
  identityMismatch: () => t("failure.environmentMismatch"),
  endpointUnavailable: unreachable,
  originUnreachable: () => t("remote.failure.originUnreachable"),
  refused: unreachable,
  dns: () => t("remote.failure.dns"),
  tls: () => t("remote.failure.tls"),
  timeout: () => t("remote.failure.timeout"),
  storage: () => t("failure.environmentStorage"),
  clockSkew: () => t("remote.failure.clockSkew"),
  approvalPending: () => t("remote.failure.approvalPending"),
  requestDenied: () => t("remote.failure.requestDenied"),
  deviceRemoved: () => t("remote.failure.deviceRemoved"),
  sharingOff: () => t("remote.failure.sharingOff"),
  invalidResponse: () => t("remote.failure.invalidResponse"),
  relayError: relay,
  tunnelDown: () => t("remote.failure.tunnelDown"),
  notLinked: () => t("remote.failure.notLinked"),
  tunnelPending: () => t("remote.failure.tunnelPending"),
  tunnelNotEnabled: () => t("remote.failure.tunnelNotEnabled"),
  tunnelLimit: () => t("remote.failure.tunnelLimit"),
  sshTarget: () => t("remote.failure.sshTarget"),
  sshMissing: () => t("remote.failure.sshMissing"),
  sshAuthentication: () => t("remote.failure.sshAuthentication"),
  sshHostUnknown: () => t("remote.failure.sshHostUnknown"),
  sshHostChanged: () => t("remote.failure.sshHostChanged"),
  sshPlatform: () => t("remote.failure.sshPlatform"),
  sshDownload: () => t("remote.failure.sshDownload"),
  sshSetup: () => t("remote.failure.sshSetup"),
  unknown: () => t("connection.offline"),
};

export const failureDetail = (cause: RemoteFailure) => remoteFailureTexts[cause]();

const failureLine = (env: EnvironmentView) => {
  if (env.failure) return remoteFailureTexts[env.failure]();
  return env.error ? offlineTexts[env.error](env) : t("connection.offline");
};

const connectionDetails: Record<Connection, (env: EnvironmentView) => string> = {
  available: () => t("connection.available"),
  connecting: () => t("connection.connecting"),
  reconnecting: (env) => (env.failure ? t("connection.reconnectingAfter", { reason: failureLine(env) }) : t("connection.reconnecting")),
  blocked: failureLine,
  offline: failureLine,
  online: (env) => transportNames[env.transport](env),
};

const connectionStates: Record<Connection, () => string> = {
  available: () => t("connection.available"),
  connecting: () => t("connection.connecting"),
  reconnecting: () => t("connection.reconnecting"),
  blocked: () => t("connection.blocked"),
  offline: () => t("connection.offlineShort"),
  online: () => t("connection.online"),
};

export const needsReconnect = (env: EnvironmentView | undefined) =>
  env?.connection === "offline" || env?.connection === "reconnecting";

const answers = new Set<RemoteFailure>(["approvalPending", "requestDenied", "deviceRemoved", "sharingOff", "notLinked"]);

export const isAnswer = (cause: RemoteFailure) => answers.has(cause);

export const answered = (env: EnvironmentView): RemoteFailure | undefined =>
  env.kind === "remote" && env.enabled && env.connection !== "online" && env.failure && answers.has(env.failure) ? env.failure : undefined;

export const isUnlinked = (env: EnvironmentView) => answered(env) === "notLinked";

export function connectionState(env: EnvironmentView | undefined): string {
  if (!env) return t("connection.offlineShort");
  if (env.kind === "remote" && !env.enabled) return t("remote.off");
  const answer = answered(env);
  if (answer) return failureDetail(answer);
  return connectionStates[env.connection]();
}

export function connectionDetail(env: EnvironmentView | undefined): string {
  if (!env) return t("transport.local");
  if (env.kind === "remote" && !env.enabled) return t("remote.off");
  if (env.restoreError && env.connection !== "online") return failureText(env.restoreError);
  const answer = answered(env);
  if (answer) return failureDetail(answer);
  return connectionDetails[env.connection](env);
}
