import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import type { Connection, EnvironmentView, OfflineReason, ThreadView, Transport } from "../../store/client";

const transportNames: Record<Transport, () => string> = {
  local: () => t("transport.local"),
};

const offlineTexts: Record<OfflineReason, (env: EnvironmentView) => string> = {
  daemonMissing: () => t("connection.daemonMissing"),
  daemonStartFailed: () => t("connection.daemonStartFailed"),
  daemonStartTimeout: () => t("connection.daemonStartFailed"),
  rejected: (env) => (env.rejection === "protocolMismatch" ? t("connection.protocolMismatch") : t("connection.offline")),
  daemonUnreachable: () => t("connection.offline"),
  disconnected: () => t("connection.offline"),
};

const connectionDetails: Record<Connection, (env: EnvironmentView) => string> = {
  connecting: () => t("connection.connecting"),
  offline: (env) => (env.error ? offlineTexts[env.error](env) : t("connection.offline")),
  online: (env) => transportNames[env.transport](),
};

export function connectionDetail(env: EnvironmentView | undefined): string {
  return env ? connectionDetails[env.connection](env) : t("transport.local");
}

export function gitStatusDetail(git: NonNullable<ThreadView["gitStatus"]>): string {
  const parts = [];
  if (git.ahead > 0) parts.push(t("envbar.gitAhead", { count: git.ahead }));
  if (git.behind > 0) parts.push(t("envbar.gitBehind", { count: git.behind }));
  parts.push(git.dirtyFiles === 0 ? t("envbar.gitClean") : tn("envbar.gitDirty", git.dirtyFiles));
  return parts.join(" · ");
}
