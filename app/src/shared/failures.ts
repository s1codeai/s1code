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
  worktreeNoCommits: () => t("new.worktree.noCommits"),
  worktreeUnavailable: () => t("thread.worktreeUnavailable"),
  checkoutBusy: () => t("failure.checkoutBusy"),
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
  pairingExpired: () => t("failure.pairingExpired"),
  invalidPairingLink: () => t("failure.invalidPairingLink"),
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
