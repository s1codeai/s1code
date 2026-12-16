import { signal } from "nsh";
import { clearDraftAgent, clearDraftIssue, clearDraftWorkspaceSeed, newDraftRevision, seedNewThread } from "../../store/selection";
import type { LaunchChoice, LaunchProblem } from "../../store/launches";
import { NO_WORKSPACE, projectKey } from "../../store/session";
import type { ModelSelectionView, PermissionMode, WorkspaceRequest } from "../../store/types";

export const modeChoice = signal<{ target: string; mode: PermissionMode } | null>(null);
export const modelChoice = signal<{ target: string; revision: number; selection: ModelSelectionView } | null>(null);
export const planChoice = signal(false);
export const workspaceChoice = signal<{ target: string; request: WorkspaceRequest } | null>(null);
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
  const { envId, projectId, selection, permission, plan, workspace, issueUrl } = choice;
  const target = projectId ? projectKey({ envId, projectId }) : envId;
  seedNewThread({ envId, projectId: projectId ?? NO_WORKSPACE }, workspace, issueUrl);
  clearDraftAgent();
  modelChoice.set({ target, revision: newDraftRevision(), selection });
  modeChoice.set({ target, mode: permission });
  planChoice.set(plan);
  workspaceChoice.set(workspace.pullRequestCheckout ? null : { target, request: workspace });
}
