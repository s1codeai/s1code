import { t } from "nsh/i18n";
import type { FailureCode } from "../../store/client";

const generic = () => t("failure.generic");
const permissionNotPending = () => t("failure.permissionNotPending");
const unknownThread = () => t("failure.unknownThread");
const agentStartFailed = () => t("failure.agentStartFailed");

const texts: Record<FailureCode, () => string> = {
  sceneReadOnly: () => t("failure.sceneReadOnly"),
  sceneRecordsApproval: () => t("failure.sceneRecordsApproval"),
  permissionNotPending,
  alreadyResolved: permissionNotPending,
  permissionExpired: permissionNotPending,
  emptyMessage: () => t("failure.emptyMessage"),
  unknownThread,
  notFound: unknownThread,
  disconnected: () => t("failure.disconnected"),
  threadBusy: () => t("failure.threadBusy"),
  agentNotFound: () => t("failure.agentNotFound"),
  agentStartFailed,
  agentCrashed: agentStartFailed,
  agentAuthRequired: () => t("failure.agentAuthRequired"),
  agentDisabled: () => t("failure.agentDisabled"),
  restartFailed: () => t("failure.restartFailed"),
  invalidParams: () => t("failure.invalidFolder"),
  protocolMismatch: generic,
  handshakeRequired: generic,
  invalidRequest: generic,
  unknownOp: generic,
  alreadyExists: generic,
  threadReadOnly: generic,
  unauthorized: generic,
  agentError: generic,
  limitExceeded: generic,
  cancelled: generic,
  internal: generic,
  homeUnknown: generic,
  liveUnavailable: generic,
  sceneUnreadable: generic,
  sessionStartFailed: generic,
  unknownDecision: generic,
  unknownEnvironment: generic,
  unknownPermissionMode: generic,
  unknownScene: generic,
};

export function failureText(code: FailureCode | null | undefined): string {
  return code ? texts[code]() : generic();
}
