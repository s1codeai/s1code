import { t } from "nsh/i18n";
import type { FailureCode } from "../store/types";

const generic = () => t("failure.generic");
const permissionNotPending = () => t("failure.permissionNotPending");
const unknownThread = () => t("failure.unknownThread");
const agentStartFailed = () => t("failure.agentStartFailed");

const refusals = {
  brief_too_long: () => t("failure.workstream.briefTooLong"),
  file_exists: () => t("failure.workstream.fileExists"),
  file_missing: () => t("failure.workstream.fileMissing"),
  file_name: () => t("failure.workstream.fileName"),
  file_too_large: () => t("failure.workstream.fileTooLarge"),
  memory_text: () => t("failure.workstream.memoryText"),
  goal_too_long: () => t("failure.workstream.goalTooLong"),
  memory_too_long: () => t("failure.workstream.memoryTooLong"),
  memory_topic: () => t("failure.workstream.fileName"),
  memory_full: () => t("failure.workstream.memoryFull"),
  memory_missing: () => t("failure.workstream.memoryChanged"),
  memory_ambiguous: () => t("failure.workstream.memoryChanged"),
  memory_changed: () => t("failure.workstream.memoryChanged"),
  not_a_file: () => t("failure.workstream.notAFile"),
  post_body: generic,
  post_files: generic,
  post_options: generic,
  post_owner: generic,
  post_title: generic,
  routine_name: () => t("failure.workstream.routineName"),
  routine_prompt: () => t("failure.workstream.routinePrompt"),
  routine_schedule: () => t("failure.workstream.routineSchedule"),
  routines_full: () => t("failure.workstream.routinesFull"),
  folder_branch: () => t("failure.workstream.folderBranch"),
  folder_changes: () => t("failure.workstream.folderChanges"),
  task_body: () => t("failure.workstream.taskBody"),
  task_changed: () => t("failure.workstream.taskChanged"),
  task_missing: () => t("failure.workstream.taskMissing"),
  task_stage: () => t("failure.workstream.taskStage"),
  task_title: () => t("failure.workstream.taskTitle"),
  tasks_full: () => t("failure.workstream.tasksFull"),
};

const isRefusal = (reason: string | null | undefined): reason is keyof typeof refusals => typeof reason === "string" && Object.hasOwn(refusals, reason);

const texts: Record<FailureCode, (detail?: string | null) => string> = {
  terminalStartFailed: () => t("failure.terminalStart"),
  permissionNotPending,
  alreadyResolved: permissionNotPending,
  permissionExpired: permissionNotPending,
  browserUnavailable: () => t("browser.unavailable"),
  browserInstallFailed: () => t("browser.installFailed"),
  browserClosed: () => t("browser.closed"),
  browserStale: () => t("browser.stale"),
  browserTimeout: () => t("browser.timeout"),
  browserFailed: () => t("browser.failed"),
  browserBlocked: () => t("browser.blocked"),
  browserProfileInUse: () => t("browser.profileInUse"),
  resultContextUnsupported: () => t("result.unsupported"),
  emptyMessage: () => t("failure.emptyMessage"),
  draftOccupied: () => t("failure.draftOccupied"),
  unknownThread,
  notFound: unknownThread,
  disconnected: () => t("failure.disconnected"),
  requestTimeout: () => t("failure.requestTimeout"),
  worktreeFetchFailed: () => t("new.worktree.fetchFailed"),
  worktreeCreateFailed: () => t("new.worktree.createFailed"),
  worktreeSparsePatternsUnavailable: () => t("worktree.setup.sparsePatternsUnavailable"),
  worktreeNoCommits: () => t("new.worktree.noCommits"),
  scratchInsideCheckout: (repository) => t("failure.scratchInsideCheckout", { repository: repository ?? "~" }),
  worktreeUnavailable: () => t("thread.worktreeUnavailable"),
  checkoutBusy: () => t("failure.checkoutBusy"),
  gitCommitHookFailed: () => t("failure.gitCommitHookFailed"),
  gitInitFailed: () => t("failure.gitInitFailed"),
  serverBusy: () => t("failure.serverBusy"),
  threadBusy: () => t("failure.threadBusy"),
  threadChanged: (reason) => reason === "settings" ? t("failure.settingsUnapplied") : t("failure.threadChanged"),
  agentNotFound: () => t("failure.agentNotFound"),
  agentStartFailed,
  agentAuthRequired: () => t("failure.agentAuthRequired"),
  notARepository: () => t("failure.notARepository"),
  agentDisabled: () => t("failure.agentDisabled"),
  restartUnsupported: () => t("failure.restartUnsupported"),
  updateUnsupported: () => t("failure.updateUnsupported"),
  updateFailed: () => t("failure.updateFailed"),
  rollbackFailed: () => t("rewind.failure.unexpected"),
  contextTransferPending: () => t("failure.contextTransferPending"),
  attachmentRejected: (reason) => {
    if (reason === "unsupported_by_agent") return t("attachment.rejected.unsupportedByAgent");
    if (reason === "unavailable") return t("attachment.rejected.unavailable");
    if (reason === "limit") return t("attachment.rejected.limit");
    if (reason === "disk_full") return t("attachment.rejected.diskFull");
    if (reason === "quota") return t("attachment.rejected.quota");
    return t("failure.attachmentRejected");
  },
  hasRunningChildren: () => t("failure.hasRunningChildren"),
  doneBlocked: (reason) => {
    if (reason === "running") return t("failure.done.running");
    if (reason === "pending_request") return t("failure.done.pendingRequest");
    if (reason === "queued_message") return t("failure.done.queuedMessage");
    if (reason === "background_work") return t("failure.done.backgroundWork");
    return generic();
  },
  workstreamRefused: (reason) => (isRefusal(reason) ? refusals[reason]() : generic()),
  childStopFailed: () => t("failure.childStopFailed"),
  agentStopped: () => t("failure.agentStopped"),
  invalidParams: generic,
  handshakeRequired: generic,
  unknownOp: generic,
  alreadyExists: generic,
  internal: generic,
  homeUnknown: generic,
  liveUnavailable: generic,
  sessionStartFailed: generic,
  unknownEnvironment: () => t("failure.unknownEnvironment"),
  protocolMismatch: () => t("connection.protocolMismatch"),
  daemonUpdateRequired: () => t("connection.daemonUpdateRequired"),
  clientUpdateRequired: () => t("connection.clientUpdateRequired"),
  learnedEnvironmentRoute: () => t("failure.learnedEnvironmentRoute"),
  lastEnvironmentRoute: () => t("failure.lastEnvironmentRoute"),
  pairingExpired: () => t("failure.pairingExpired"),
  invalidPairingLink: () => t("failure.invalidPairingLink"),
  remoteClockSkew: () => t("remote.failure.clockSkew"),
  remoteDns: () => t("remote.failure.dns"),
  remoteTls: () => t("remote.failure.tls"),
  remoteRefused: () => t("remote.failure.refused"),
  remoteTimeout: () => t("remote.failure.timeout"),
  remoteInvalidResponse: () => t("remote.failure.invalidResponse"),
  relayError: () => t("remote.failure.relay"),
  approvalPending: () => t("remote.failure.approvalPending"),
  requestDenied: () => t("remote.failure.requestDenied"),
  deviceRemoved: () => t("remote.failure.deviceRemoved"),
  sharingOff: () => t("remote.failure.sharingOff"),
  tunnelDown: () => t("remote.failure.tunnelDown"),
  originUnreachable: () => t("remote.failure.originUnreachable"),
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
  sshReleaseUnconfirmed: () => t("remote.failure.sshRelease"),
  relayChanged: () => t("failure.relayChanged"),
  stopUnsupported: () => t("failure.stopUnsupported"),
  unsupported: () => t("failure.unsupported"),
  remoteEndpointUnavailable: () => t("remote.failure.unreachable"),
  remoteAuthentication: () => t("failure.remoteAuthentication"),
  connectSignedOut: () => t("failure.connectSignedOut"),
  environmentMismatch: () => t("failure.environmentMismatch"),
  environmentStorage: () => t("failure.environmentStorage"),
  insufficientScope: () => t("failure.insufficientScope"),
  localOwnerRequired: () => t("failure.localOwnerRequired"),
  tailnetUnavailable: () => t("failure.tailnetUnavailable"),
};

export function failureText(code: FailureCode | null | undefined, detail?: string | null): string {
  return code ? texts[code](detail) : generic();
}
