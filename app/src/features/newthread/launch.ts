import { batch, signal } from "nsh";
import { t } from "nsh/i18n";
import { addLaunch, claimThread, launches, launchOf, removeLaunch, updateLaunch, type Launch, type LaunchChoice, type LaunchProblem } from "../../store/launches";
import { newDraftRevision, openThread, selectedLaunch, setPreferredProject, showLaunch } from "../../store/selection";
import { allThreads, eachEnvironment, isOnline, onConnectionChanged, threadKey } from "../../store/session";
import { composerDrafts, createThreadFromDraft, ensureScratchProject, launchKey, linkIssue, projectWorktreeOptions, stageInitialMessage, titleFrom, updatePermission } from "../../store/threads";
import { forkThread } from "../../store/workbench";
import type { ActionResult, ThreadRef } from "../../store/types";
import { searchOpen } from "../../shared/dialogs";
import { draftAttachments, draftsChanged, requestDraftFocus } from "../../shared/drafts";
import { failureText } from "../../shared/failures";
import { report } from "../../shared/feedback";
import { renamingId } from "../../shared/rename";
import { dialogShown } from "../../ui/Dialog";
import { isNarrow } from "../../ui/layout";
import { issueError } from "../thread/Issues";
import { clearChoices, launchError, restoreChoices } from "./choices";

let sequence = 0;

function failure({ code, detail }: ActionResult): LaunchProblem {
  return { text: failureText(code, detail), detail, localFallback: code === "worktreeFetchFailed", interrupted: code === "disconnected" };
}

export function launchStage({ choice }: Launch): string {
  if (!isOnline(choice.envId)) return t("delivery.offline");
  return choice.workspace.mode === "worktree" ? t("new.worktree.creating") : t("new.worktree.creatingThread");
}

export function startLaunch(draft: Pick<Launch, "choice" | "target" | "text" | "files" | "claimed" | "side">): string | undefined {
  const { choice: { envId, key }, text, files } = draft;
  const id = composerDrafts.key(envId, `launch-${++sequence}`);
  const launch: Launch = {
    ...draft,
    id,
    draftKey: signal<string | null>(id),
    queued: [],
    title: titleFrom(text, envId) || (files[0]?.name ?? ""),
    ...composerDrafts.message(key),
    startedAt: Date.now(),
    known: new Set(allThreads().map(threadKey)),
  };
  const held = composerDrafts.launch(envId, key, launch.id);
  if (!held.ok) {
    report(held);
    return undefined;
  }
  batch(() => {
    addLaunch(launch);
    if (!launch.claimed && !launch.side) {
      showLaunch(launch.id);
      clearChoices();
    }
    draftsChanged();
  });
  void advanceLaunch(launch.id);
  return launch.id;
}

export async function advanceLaunch(id: string, change?: Partial<LaunchChoice>) {
  const launch = launchOf(id);
  if (!launch) return;
  const { envId } = launch.choice;
  const waiting = !isOnline(envId);
  updateLaunch(id, { problem: undefined, waiting, choice: { ...launch.choice, ...change }, commandId: change ? undefined : launch.commandId });
  if (waiting) return;
  const problem = await attempt(id).catch((): LaunchProblem => ({ text: failureText(undefined) }));
  if (!launchOf(id)) return;
  if (!problem) return finish(id);
  if (problem.interrupted && !isOnline(envId)) return updateLaunch(id, { waiting: true });
  updateLaunch(id, { problem });
  if (launch.side ? !launch.side.present() : selectedLaunch()?.id === id) reopenLaunch(id);
}

eachEnvironment((envId) => {
  const here = () => launches().filter(({ choice }) => choice.envId === envId);
  const stop = onConnectionChanged(envId, (connection) => {
    if (connection === "online") for (const { id, waiting } of here()) if (waiting) void advanceLaunch(id);
  });
  return () => {
    stop();
    for (const { id } of here()) {
      composerDrafts.finishLaunch(id);
      removeLaunch(id);
    }
  };
});

async function launchProject({ envId, projectId }: LaunchChoice): Promise<ActionResult> {
  return projectId ? { ok: true, id: projectId } : ensureScratchProject(envId);
}

async function launchWorkspace({ envId, workspace }: LaunchChoice, projectId: string): Promise<LaunchChoice["workspace"] | LaunchProblem> {
  if (workspace.mode !== "worktree" || workspace.baseRef) return workspace;
  const options = await projectWorktreeOptions({ envId, projectId });
  if (!options) return { text: t("new.worktree.optionsFailed"), interrupted: true };
  if (options.branches.length === 0) return { mode: "root" };
  if (!options.baseRef) return { text: t("new.worktree.chooseBase") };
  return { ...workspace, baseRef: options.baseRef, startFromOrigin: workspace.startFromOrigin ?? options.startFromOrigin };
}

async function createThread(launch: Launch): Promise<LaunchProblem | { threadId: string; accepted: boolean }> {
  const { id, choice, title, text, files } = launch;
  const { envId, agentId, permission, plan, issueUrl } = choice;
  const project = await launchProject(choice);
  if (!project.ok || !project.id) return failure(project);
  const workspace = await launchWorkspace(choice, project.id);
  if ("text" in workspace) return workspace;
  const { modelId: model, effort, serviceTier } = choice.selection;
  const commandId = launch.commandId ?? launchKey(envId);
  updateLaunch(id, { commandId });
  const result = await createThreadFromDraft({
    title, envId, projectId: project.id, agentId, mode: permission, model, effort, serviceTier, plan, workspace, commandId,
    hasAttachments: files.length > 0,
    deferInitial: choice.projectId === null || !!issueUrl || !!workspace.pullRequestCheckout,
  }, text);
  if (result.ok && result.id) {
    claimThread(id, project.id, result.id);
    return { threadId: result.id, accepted: result.initialAccepted === true };
  }
  if (result.code === "disconnected" || (launch.commandId && result.code === "serverBusy")) {
    return commandId ? { text: t("delivery.unconfirmed"), interrupted: true } : { text: t("new.unknown"), uncertain: true };
  }
  updateLaunch(id, { commandId: undefined });
  return failure(result);
}

async function forkSide(launch: Launch, parent: ThreadRef): Promise<LaunchProblem | { threadId: string; accepted: boolean }> {
  const result = await forkThread(parent);
  if (!result.ok || !result.id) return failure(result);
  updateLaunch(launch.id, { threadId: result.id });
  return { threadId: result.id, accepted: false };
}

async function attempt(id: string): Promise<LaunchProblem | null> {
  const launch = launchOf(id);
  if (!launch) return null;
  const { side } = launch;
  const { envId, issueUrl, permission, selection } = launch.choice;
  let threadId = launch.threadId;
  if (!threadId) {
    const created = await (side ? forkSide(launch, side.parent) : createThread(launch));
    if (!("threadId" in created)) return created;
    if (created.accepted) {
      composerDrafts.started({ envId, threadId: created.threadId }, id);
      return null;
    }
    threadId = created.threadId;
  }
  if (issueUrl) {
    const linked = await linkIssue({ envId, threadId }, issueUrl);
    if (linked.error) return { text: issueError(linked.error), interrupted: linked.error === "disconnected" };
    updateLaunch(id, { choice: { ...launch.choice, issueUrl: undefined } });
  }
  if (side && permission !== side.parent.permissionMode) {
    const permitted = await updatePermission(envId, threadId, permission);
    if (!permitted.ok) return failure(permitted);
  }
  const staged = stageInitialMessage({ envId, threadId }, id, launch.text, launch.title, side?.changed ? selection : undefined);
  return staged.ok ? null : { text: t("new.worktree.firstMessageFailed"), detail: failureText(staged.code, staged.detail) };
}

export function queueLaunch(id: string) {
  const launch = launchOf(id);
  if (!launch) return;
  const next = { ...composerDrafts.message(id), files: draftAttachments(id) };
  const result = composerDrafts.queueLaunch(launch.choice.envId, id);
  if (!result.ok) return report(result);
  batch(() => {
    updateLaunch(id, { queued: [...launch.queued, next] });
    draftsChanged();
  });
}

export const typingElsewhere = () => isNarrow() || searchOpen() || dialogShown() || renamingId("row") !== undefined;

function finish(id: string) {
  const launch = launchOf(id);
  if (!launch) return;
  const { projectId, threadId, choice, side } = launch;
  batch(() => {
    draftsChanged();
    const viewed = selectedLaunch()?.id === id;
    removeLaunch(id, threadId ? composerDrafts.key(choice.envId, threadId) : null);
    if (side && threadId) side.landed({ envId: choice.envId, threadId });
    if (!viewed || !threadId) return;
    if (projectId) setPreferredProject(projectId);
    if (!typingElsewhere()) requestDraftFocus({ envId: choice.envId, threadId });
    openThread(threadId, choice.envId);
  });
}

export const isReturnable = ({ commandId, threadId, waiting, problem }: Launch) =>
  !commandId && !threadId && (waiting === true || problem !== undefined);

export function reopenLaunch(id: string): boolean {
  const launch = launchOf(id);
  if (!launch || !isReturnable(launch) || !composerDrafts.returnLaunch(id)) return false;
  const { problem, choice } = launch;
  if (launch.claimed || launch.side) {
    batch(() => {
      removeLaunch(id, choice.key);
      draftsChanged();
    });
    return true;
  }
  batch(() => {
    removeLaunch(id, choice.key);
    restoreChoices(choice);
    showLaunch(null);
    launchError.set(problem ? { ...problem, key: choice.key, revision: newDraftRevision() } : null);
    draftsChanged();
  });
  return true;
}
