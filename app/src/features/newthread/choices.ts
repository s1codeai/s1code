import { signal } from "nsh";
import { clearDraftAgent, clearDraftIssue, clearDraftWorkspaceSeed, draftSession, newDraftRevision, seedNewThread } from "../../store/selection";
import type { LaunchChoice, LaunchProblem } from "../../store/launches";
import { NO_WORKSPACE, projectKey } from "../../store/session";
import type { ModelSelectionView, PermissionMode, WorkspaceRequest } from "../../store/types";

function perDraft<T>(initial: T) {
  const held = signal({ session: draftSession(), value: initial });
  return Object.assign(() => (held().session === draftSession() ? held().value : initial), {
    set: (value: T) => held.set({ session: draftSession(), value }),
  });
}

export const modeChoice = perDraft<{ target: string; mode: PermissionMode } | null>(null);
export const modelChoice = perDraft<{ target: string; revision: number; selection: ModelSelectionView } | null>(null);
export const planChoice = perDraft(false);
export const workspaceChoice = perDraft<{ target: string; request: WorkspaceRequest } | null>(null);
export const launchError = signal<(LaunchProblem & { key: string; revision: number }) | null>(null);

export function clearChoices() {
  modelChoice.set(null);
  modeChoice.set(null);
  planChoice.set(false);
  workspaceChoice.set(null);
  launchError.set(null);
  clearDraftWorkspaceSeed();
  clearDraftIssue();
}

export function restoreChoices(choice: LaunchChoice) {
  const { envId, projectId, selection, permission, plan, workspace, issueUrl, session } = choice;
  const target = projectId ? projectKey({ envId, projectId }) : envId;
  seedNewThread({ envId, projectId: projectId ?? NO_WORKSPACE }, session, workspace, issueUrl);
  clearDraftAgent();
  modelChoice.set({ target, revision: newDraftRevision(), selection });
  modeChoice.set({ target, mode: permission });
  planChoice.set(plan);
  workspaceChoice.set(workspace.pullRequestCheckout ? null : { target, request: workspace });
}
