import { signal } from "nsh";
import { clearDraftAgent, clearDraftIssue, clearDraftWorkspaceSeed, draftSession, newDraftRevision, seedNewThread, type ProjectTarget } from "../../store/selection";
import type { LaunchChoice, LaunchProblem } from "../../store/launches";
import { NO_WORKSPACE, projectKey } from "../../store/session";
import type { ModelSelectionView, PermissionMode, WorkspaceRequest } from "../../store/types";

function perDraft<T>(initial: T, key: () => string | number | null = draftSession) {
  const held = signal({ key: key(), value: initial });
  return Object.assign(() => (held().key === key() ? held().value : initial), {
    set: (value: T) => held.set({ key: key(), value }),
  });
}

export const choiceTarget = ({ envId, projectId }: ProjectTarget) => projectId ? projectKey({ envId, projectId }) : envId;
export const modeChoice = perDraft<{ target: string; mode: PermissionMode } | null>(null);
const models = perDraft(new Map<string, ModelSelectionView>(), newDraftRevision);
export const modelChoice = (target: string) => models().get(target);
export const selectDraftModel = (target: string, selection: ModelSelectionView) => models.set(new Map(models()).set(target, selection));
export const planChoice = perDraft(false);
export const workspaceChoice = perDraft<{ target: string; request: WorkspaceRequest } | null>(null);
export const launchError = signal<(LaunchProblem & { key: string; revision: number }) | null>(null);

export function clearChoices() {
  models.set(new Map());
  modeChoice.set(null);
  planChoice.set(false);
  workspaceChoice.set(null);
  launchError.set(null);
  clearDraftWorkspaceSeed();
  clearDraftIssue();
}

export function restoreChoices(choice: LaunchChoice) {
  const { envId, projectId, selection, permission, plan, workspace, issueUrl, session } = choice;
  const target = choiceTarget(choice);
  seedNewThread({ envId, projectId: projectId ?? NO_WORKSPACE }, session, workspace, issueUrl);
  clearDraftAgent();
  models.set(new Map([[target, selection]]));
  modeChoice.set({ target, mode: permission });
  planChoice.set(plan);
  workspaceChoice.set(workspace.pullRequestCheckout ? null : { target, request: workspace });
}
