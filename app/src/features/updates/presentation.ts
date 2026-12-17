import { t } from "nsh/i18n";
import { displayAppVersion } from "../../store/updates";
import { environmentOf, LOCAL } from "../../store/session";
import { environmentName } from "../../shared/names";
import { failureText } from "../../shared/failures";
import type {
  AgentMaintenanceStatus, UpdateChannel, UpdateFailureKind, UpdateFailureView,
  UpdateMachineView, UpdateProgress, UpdateRollbackKind, UpdateSkip, UpdatesView,
} from "../../store/types";

export function updateMachineName(id: string, label: string): string {
  const env = environmentOf(id);
  return id === LOCAL && env ? environmentName(env) : label;
}

const channels: Record<UpdateChannel, () => string> = { stable: () => t("updates.stable"), nightly: () => t("updates.nightly") };
export function desktopTarget(machine: UpdateMachineView) {
  return machine.action === "updateDesktop" || machine.skip === "updateOnThatMachine" || machine.skip === "desktopUpdatesDisabled";
}

export function updateTargetName(machine: UpdateMachineView): string {
  const name = updateMachineName(machine.envId, machine.label);
  return desktopTarget(machine) ? t("updates.desktopOnMachine", { machine: name }) : name;
}

export function planItems(rows: UpdateMachineView[]) {
  return rows.flatMap((machine) => {
    const name = updateMachineName(machine.envId, machine.label);
    const agents = machine.agents.filter((agent) => agent.oneClick).map((agent) => ({
      id: JSON.stringify([machine.envId, agent.agentId]),
      icon: "agent" as const,
      name: machine.envId === LOCAL ? agent.name : t("updates.agentMachine", { name: agent.name, machine: name }),
      versions: t("updates.versions", { current: agent.current ?? "—", target: agent.latest ?? "—" }),
      machine,
    }));
    if (!machine.action && machine.progress !== "ready") return agents;
    return [{
      id: JSON.stringify([machine.envId]),
      icon: "laptop" as const,
      name: updateTargetName(machine),
      versions: t("updates.versions", { current: machine.current ?? "—", target: machine.target ?? "—" }),
      machine,
    }, ...agents];
  });
}

export const updateChannel = (channel: UpdateChannel) => channels[channel]();

const skips: Record<UpdateSkip, (channel: string) => string> = {
  turnedOff: () => t("updates.skip.turnedOff"),
  connectionError: () => t("updates.skip.connectionError"),
  notConnected: () => t("updates.skip.notConnected"),
  loading: () => t("updates.skip.loading"),
  noPermission: () => t("updates.skip.noPermission"),
  alreadyUpdating: () => t("updates.skip.alreadyUpdating"),
  manualUpdate: () => t("updates.skip.manualUpdate"),
  updateOnThatMachine: () => t("updates.skip.updateOnThatMachine"),
  desktopUpdatesDisabled: () => t("updates.skip.desktopUpdatesDisabled"),
  otherChannel: (channel) => t("updates.skip.otherChannel", { channel }),
  clientUpdateRequired: () => t("connection.clientUpdateRequired"),
};

export function skipText(machine: UpdateMachineView): string {
  if (machine.skip === "connectionError" && machine.connectionError) return failureText(machine.connectionError);
  return machine.skip ? skips[machine.skip](machine.channel ? updateChannel(machine.channel) : "") : "";
}

const progress: Record<UpdateProgress, () => string> = {
  agents: () => t("updates.progress.agents"),
  waiting: () => t("updates.progress.waiting"),
  ready: () => t("updates.progress.ready"),
  downloading: () => t("updates.progress.downloading"),
  restarting: () => t("updates.progress.restarting"),
  done: () => t("updates.progress.done"),
  failed: () => t("updates.progress.failed"),
};

export const progressText = (value: UpdateProgress) => progress[value]();

const agentStatus: Record<AgentMaintenanceStatus, UpdateProgress | null> = {
  idle: null,
  queued: "waiting",
  running: "agents",
  succeeded: null,
  failed: "failed",
  unchanged: null,
};

export const agentProgress = (status?: AgentMaintenanceStatus | null) => status ? agentStatus[status] : null;

const failures: Record<UpdateFailureKind, () => string> = {
  rpc: () => t("updates.failure.generic"),
  agentNotUpdatable: () => t("updates.failure.agentNotUpdatable"),
  installationChanged: () => t("updates.failure.installationChanged"),
  commandFailed: () => t("updates.failure.commandFailed"),
  stillOutdated: () => t("updates.failure.stillOutdated"),
  interrupted: () => t("updates.failure.interrupted"),
  desktopInterrupted: () => t("updates.failure.desktopInterrupted"),
  desktopWrongVersion: () => t("updates.failure.desktopWrongVersion"),
  desktopNotApplied: () => t("updates.failure.desktopNotApplied"),
  desktopUpdatesDisabled: () => t("updates.skip.desktopUpdatesDisabled"),
  notSupported: () => t("updates.skip.manualUpdate"),
  notNewer: () => t("updates.failure.notNewer"),
  releaseNotFound: () => t("updates.failure.releaseNotFound"),
  downloadFailed: () => t("updates.failure.downloadFailed"),
  checksumMismatch: () => t("updates.failure.checksumMismatch"),
  signatureInvalid: () => t("updates.failure.signatureInvalid"),
  preflightFailed: () => t("updates.failure.preflightFailed"),
  databaseAhead: () => t("updates.failure.databaseAhead"),
  insufficientDisk: () => t("updates.failure.insufficientDisk"),
  alreadyUpdating: () => t("updates.skip.alreadyUpdating"),
  launcherRejected: () => t("updates.failure.launcherRejected"),
  rolledBack: () => t("updates.failure.rolledBack"),
  outcomeFailed: () => t("updates.failure.generic"),
  invalidReply: () => t("updates.failure.invalidReply"),
  wrongVersion: () => t("updates.failure.wrongVersion"),
  timeout: () => t("updates.failure.timeout"),
  checkFailed: () => t("updates.failure.checkFailed"),
  installFailed: () => t("updates.failure.installFailed"),
};

const rollbacks: Record<UpdateRollbackKind, () => string> = {
  candidateExited: () => t("updates.rollback.candidateExited"),
  preparedTimeout: () => t("updates.rollback.preparedTimeout"),
  invalidPrepared: () => t("updates.rollback.invalidPrepared"),
  databaseBackupFailed: () => t("updates.rollback.databaseBackupFailed"),
  candidateStartFailed: () => t("updates.rollback.candidateStartFailed"),
  targetRuntimeMissing: () => t("updates.rollback.targetRuntimeMissing"),
  rollbackInterrupted: () => t("updates.rollback.rollbackInterrupted"),
};

export function updateFailure(failure: UpdateFailureView): string {
  if (failure.rpc) return failureText(failure.rpc);
  const message = failure.kind === "commandFailed" && failure.exitCode != null
    ? t("updates.failure.commandExit", { code: failure.exitCode })
    : failures[failure.kind]();
  return failure.rollback ? t("updates.failure.detail", { message, detail: rollbacks[failure.rollback]() }) : message;
}

export function checkFailures(view: UpdatesView): string[] {
  return [
    view.appFailure && t("updates.appCheckFailed", { reason: updateFailure(view.appFailure) }),
    view.agentFailure && t("updates.providerCheckFailed", { reason: updateFailure(view.agentFailure) }),
  ].filter((text): text is string => Boolean(text));
}

export function appUpdateLabel(view: UpdatesView): string {
  if (view.appKind === "package") return t("updates.package");
  return view.appShell ? t("updates.shell") : t("updates.software");
}

export function appVersions(view: UpdatesView): string {
  const current = view.appKind === "package" ? displayAppVersion() : view.shellVersion;
  const version = view.appTarget ?? "—";
  const target = view.appBuild != null ? t("updates.build", { version, build: view.appBuild }) : version;
  return current === version ? target : t("updates.versions", { current, target });
}
