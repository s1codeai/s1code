import { signal } from "nsh";
import { t } from "nsh/i18n";
import { environmentOf, hasPermission, isLive } from "../../store/session";
import { failureText } from "../../shared/failures";
import type { HandoffProblem, MoveResult, MoveTarget, ThreadRef, ThreadView } from "../../store/types";

type MoveChoice = { card?: string; preferred?: string; instructions?: string };
export type MoveRequest = ThreadRef & MoveChoice;

export const moveRequest = signal<MoveRequest | null>(null);

export const permitted = (envId: string) => hasPermission(envId, "accessWrite") && hasPermission(envId, "operate");
export function offersMove(thread: ThreadView) {
  return isLive() && !thread.cloud && !thread.archived && !thread.handoff?.active && !thread.handoff?.fenced && !thread.handoff?.frozen &&
    environmentOf(thread.envId)?.threadHandoff && permitted(thread.envId);
}
export const canMove = (thread: ThreadView) => !thread.busy && !thread.worktreeRemoved && !thread.worktreeSetup && !thread.background.some((work) => work.kind === "subagent");

export function showMove(thread: ThreadRef, choice: MoveChoice = {}) {
  moveRequest.set({ threadId: thread.threadId, envId: thread.envId, ...choice });
}

export function chosenTarget(targets: MoveTarget[], preferred: string | undefined, requested: boolean): MoveTarget | undefined {
  const allowed = targets.filter(item => !item.reason || item.reason === "project");
  return allowed.find(item => item.envId === preferred) ?? (!requested && allowed.length === 1 ? allowed[0] : undefined);
}

export const moveProblem: Record<HandoffProblem, () => string> = {
  busy: () => t("move.busy"),
  children: () => t("move.children"),
  readOnly: () => t("move.readOnly"),
  cloudWorkspace: () => t("move.cloudWorkspace"),
  workstream: () => t("move.workstream"),
  fenced: () => t("move.fenced"),
  invalid: () => t("move.invalid"),
  changed: () => t("move.changed"),
  project: () => t("move.projectMissing"),
  unavailable: () => t("peer.offline"),
  incompatible: () => t("move.incompatible"),
  access: () => t("move.noAccess"),
  git: () => t("move.gitError"),
  notRepository: () => t("move.notRepository"),
  conflict: () => t("move.conflict"),
  diverged: () => t("move.diverged"),
  missingBase: () => t("move.base"),
  submodule: () => t("move.submodule"),
  lfs: () => t("move.lfs"),
  trackedFolders: () => t("move.tracked"),
  unsafeFolder: () => t("move.unsafe"),
  tooLarge: () => t("move.large"),
  storage: () => t("move.storage"),
  agent: () => t("move.agent"),
  interrupted: () => t("move.interrupted"),
};

export function moveError(outcome: MoveResult | undefined): string | null {
  if (outcome?.problem) return moveProblem[outcome.problem]();
  return outcome?.error ? failureText(outcome.error) : null;
}
