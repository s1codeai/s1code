import { t } from "nsh/i18n";
import type { FailureCode } from "../store/types";

const generic = () => t("failure.generic");
const permissionNotPending = () => t("failure.permissionNotPending");
const unknownThread = () => t("failure.unknownThread");
const agentStartFailed = () => t("failure.agentStartFailed");

const texts: Record<FailureCode, () => string> = {
  permissionNotPending,
  alreadyResolved: permissionNotPending,
  permissionExpired: permissionNotPending,
  emptyMessage: () => t("failure.emptyMessage"),
  unknownThread,
  notFound: unknownThread,
  disconnected: () => t("failure.disconnected"),
  worktreeFetchFailed: () => t("new.worktree.fetchFailed"),
  worktreeCreateFailed: () => t("new.worktree.createFailed"),
  worktreeSparsePatternsUnavailable: () => t("worktree.setup.sparsePatternsUnavailable"),
  worktreeNoCommits: () => t("new.worktree.noCommits"),
  worktreeUnavailable: () => t("thread.worktreeUnavailable"),
  checkoutBusy: () => t("failure.checkoutBusy"),
  gitCommitHookFailed: () => t("failure.gitCommitHookFailed"),
  gitInitFailed: () => t("failure.gitInitFailed"),
  threadBusy: () => t("failure.threadBusy"),
  agentNotFound: () => t("failure.agentNotFound"),
  agentStartFailed,
  agentAuthRequired: () => t("failure.agentAuthRequired"),
  notARepository: () => t("failure.notARepository"),
  agentDisabled: () => t("failure.agentDisabled"),
  restartUnsupported: () => t("failure.restartUnsupported"),
  rollbackFailed: () => t("rewind.failure.unexpected"),
  contextTransferPending: () => t("failure.contextTransferPending"),
  hasRunningChildren: () => t("failure.hasRunningChildren"),
  childStopFailed: () => t("failure.childStopFailed"),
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
  tunnelDown: () => t("remote.failure.tunnelDown"),
  originUnreachable: () => t("remote.failure.originUnreachable"),
  notLinked: () => t("remote.failure.notLinked"),
  tunnelPending: () => t("remote.failure.tunnelPending"),
  tunnelNotEnabled: () => t("remote.failure.tunnelNotEnabled"),
  remoteEndpointUnavailable: () => t("remote.failure.unreachable"),
  remoteAuthentication: () => t("failure.remoteAuthentication"),
  environmentMismatch: () => t("failure.environmentMismatch"),
  environmentStorage: () => t("failure.environmentStorage"),
  insufficientScope: () => t("failure.insufficientScope"),
  localOwnerRequired: () => t("failure.localOwnerRequired"),
  tailnetUnavailable: () => t("failure.tailnetUnavailable"),
};

export function failureText(code: FailureCode | null | undefined): string {
  return code ? texts[code]() : generic();
}
