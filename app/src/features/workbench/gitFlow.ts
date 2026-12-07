import { resource, signal } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { rootOf } from "../../store/session";
import type { ThreadView, GitActionInfoView, GitActionProgressView, GitActionView, GitDiffFileView, GitQuickAction } from "../../store/types";
import { gitActionInfo, gitCommit, gitCommitMessage, gitDiff, gitProgress, gitPull, gitPush, newGitActionId, onGitProgress } from "../../store/workbench";
import type { IconName } from "../../ui/icons";
import { showToast } from "../../ui/Toast";
import { askConfirm } from "../../shared/confirm";
import { failureText } from "../../shared/failures";
import { shortPath, shortRef } from "../../shared/names";
import { gitInfoRevision, refreshGit } from "./git";

type QuickLook = { icon: IconName; label: () => string; hint?: () => string; pushHint: () => string };

export const quickActions: Record<GitQuickAction, QuickLook> = {
  unavailable: { icon: "commit", label: () => t("git.action.commit"), hint: () => t("git.action.unavailable"), pushHint: () => t("git.action.unavailable") },
  busy: { icon: "commit", label: () => t("git.action.commit"), hint: () => t("git.action.busy"), pushHint: () => t("git.action.busy") },
  detached: { icon: "commit", label: () => t("git.action.commit"), hint: () => t("git.action.detached"), pushHint: () => t("git.menu.detached") },
  commit: { icon: "commit", label: () => t("git.action.commit"), pushHint: () => t("git.action.noCommitsToPush") },
  commitPush: { icon: "commit", label: () => t("git.action.commitPush"), pushHint: () => t("git.action.noCommitsToPush") },
  push: { icon: "push", label: () => t("git.action.push"), pushHint: () => t("git.action.noCommitsToPush") },
  pull: { icon: "pull", label: () => t("git.action.pull"), pushHint: () => t("git.menu.behind") },
  diverged: { icon: "commit", label: () => t("git.action.syncRef"), hint: () => t("git.action.diverged"), pushHint: () => t("git.menu.behind") },
  noRemote: { icon: "push", label: () => t("git.action.commit"), hint: () => t("git.action.noRemote"), pushHint: () => t("git.action.noRemote") },
  noCommitsToPush: { icon: "push", label: () => t("git.action.push"), hint: () => t("git.action.noCommitsToPush"), pushHint: () => t("git.action.noCommitsToPush") },
  upToDate: { icon: "commit", label: () => t("git.action.commit"), hint: () => t("git.action.upToDate"), pushHint: () => t("git.action.noCommitsToPush") },
};

const reasonTexts = new Map<string, (result: GitActionView) => string>([
  ["no_remote", () => t("git.action.error.noRemote")],
  ["push_rejected_by_remote", () => t("git.action.error.pushRejected")],
  ["push_rejected_non_fast_forward", () => t("git.action.error.nonFastForward")],
  ["authentication_failed", () => t("git.action.error.authentication")],
  ["host_key_unverified", () => t("git.action.error.hostKey")],
  ["remote_unreachable", () => t("git.action.error.remote")],
  ["index_locked", () => t("git.action.error.indexLocked")],
  ["nothing_to_commit", () => t("git.action.error.noChanges")],
  ["branch_changed", () => t("git.action.error.branchChanged")],
  ["default_branch_unknown", () => t("git.action.error.defaultBranchUnknown")],
  ["push_destination_differs", (result) => t("git.action.pushDestinationBody", { ref: result.remoteRef ?? "" })],
  ["default_branch_confirmation", () => t("git.action.error.defaultBranchConfirmation")],
  ["invalid_commit_message", () => t("git.action.error.message")],
  ["invalid_file_selection", () => t("git.action.error.selection")],
  ["generation_failed", () => t("git.action.error.generation")],
  ["generation_unavailable", () => t("git.action.error.generation")],
  ["unresolved_conflicts", () => t("git.action.error.unresolvedConflicts")],
  ["merge_requires_full_index", () => t("git.action.mergeFullIndex")],
  ["index_unavailable", () => t("git.action.error.indexUnavailable")],
  ["index_sync_failed", (result) => t("git.action.error.indexSyncFailed", { commit: result.commitSha ?? "", branch: result.branch ?? "" })],
  ["commit_result_unknown", (result) => t("git.action.error.commitResultUnknown", { branch: result.branch ?? "" })],
  ["feature_branch_retained", (result) => t("git.action.error.featureBranchRetained", { branch: result.branch ?? "" })],
  ["feature_branch_rollback_failed", (result) => t("git.action.error.featureBranchRollbackFailed", { branch: result.branch ?? "" })],
  ["operation_in_progress", () => t("git.action.error.operation")],
]);

export function errorText(result: GitActionView): string {
  const text = result.reason ? reasonTexts.get(result.reason) : undefined;
  return text ? text(result) : failureText(result.code);
}

type CommitTarget = { thread: ThreadView; info: GitActionInfoView; push: boolean };

export function createGitActions(thread: () => ThreadView) {
  const infoLoad = resource(() => ({ thread: thread(), revision: gitInfoRevision() }), (source) => gitActionInfo(source.thread));
  const info = (): GitActionInfoView | null => infoLoad() ?? null;
  const target = signal<CommitTarget | null>(null);
  const dialogInfo = () => target()?.info;
  const files = signal<GitDiffFileView[]>([]);
  const selected = signal<string[]>([]);
  const message = signal("");
  const result = signal<GitActionView | null>(null);
  const confirmation = signal(false);
  const retryBranch = signal<string | null>(null);
  const lastPush = signal<{ threadId: string; output: GitActionView } | null>(null);
  const output = () => (lastPush()?.threadId === thread().threadId ? lastPush()?.output : undefined);
  const actionIds = signal<string[]>([]);
  const progressRows = signal<GitActionProgressView[]>([]);
  const progressThread = () => target()?.thread ?? thread();
  watch(() => [progressThread().envId, progressThread().threadId] as const, ([envId, threadId]) => {
    const ref = { envId, threadId };
    const stop = onGitProgress(ref, (next) => progressRows.set(next));
    progressRows.set(gitProgress(ref));
    return stop;
  });
  const progress = () => progressRows().filter((entry) => actionIds().includes(entry.actionId));

  function startProgress() {
    const id = newGitActionId();
    if (id) actionIds.update((ids) => [...ids, id]);
    return id ?? undefined;
  }

  const work = task(async (action: () => Promise<unknown>) => {
    result.set(null);
    actionIds.set([]);
    await action();
  });
  const busy = work.busy;

  const choice = () => info()?.action ?? "unavailable";
  const canCommit = () => choice() === "commit" || choice() === "commitPush";
  const allSelected = () => files().length > 0 && selected().length === files().length;
  const canSubmit = () => !dialogInfo()?.unresolvedConflicts
    && result()?.reason !== "index_sync_failed" && result()?.reason !== "commit_result_unknown"
    && (selected().length > 0 || dialogInfo()?.merging === true)
    && !busy() && (message().trim().length > 0 || dialogInfo()?.canGenerate === true);

  const loadFiles = async (push: boolean) => {
    const current = thread();
    const options = info();
    if (!options) return;
    const diff = options.merging ? null : await gitDiff(current, { scope: "uncommitted", ignoreWhitespace: false });
    if (diff?.error) {
      showToast(() => failureText(diff.error));
      return;
    }
    if (thread().threadId !== current.threadId) return;
    files.set(diff?.files ?? []);
    selected.set(diff?.files.map((file) => file.path) ?? []);
    result.set(null);
    message.set("");
    confirmation.set(false);
    retryBranch.set(null);
    target.set({ thread: current, info: options, push });
  };

  const generate = async () => {
    const dialog = target();
    if (!dialog) return undefined;
    const generated = await gitCommitMessage(dialog.thread, selected());
    if (!generated.ok || !generated.message) {
      result.set(generated);
      return undefined;
    }
    message.set(generated.message);
    return generated.message;
  };

  const refreshAfterMutation = (changed: ThreadView) => {
    if (thread().threadId === changed.threadId) infoLoad.refetch();
    refreshGit(changed);
  };

  const push = async (changed: ThreadView, branch: string | null | undefined, confirmed: boolean, destination?: string) => {
    const outcome = await gitPush(changed, branch, confirmed, destination, startProgress());
    lastPush.set({ threadId: changed.threadId, output: outcome });
    refreshAfterMutation(changed);
    return outcome;
  };

  const confirmPush = (changed: ThreadView, branch: string) => askConfirm({
    title: t("git.action.confirmPush"),
    target: { icon: "folder", name: shortPath(rootOf(changed) ?? "") },
    body: t("git.action.confirmPushBody", { branch }),
    action: t("git.action.pushTo", { branch }),
  });

  const confirmDestination = (branch: string | null | undefined, ref: string) => askConfirm({
    title: t("git.action.pushDestinationTitle"),
    target: { icon: "branch", name: branch ? `${branch} → ${shortRef(ref)}` : shortRef(ref) },
    body: t("git.action.pushDestinationBody", { ref: shortRef(ref) }),
    action: t("git.action.pushDestinationAction"),
  });

  const pushWithConfirmation = async (changed: ThreadView, branch: string | null | undefined, confirmed: boolean) => {
    const outcome = await push(changed, branch, confirmed);
    if (outcome.reason === "push_destination_differs" && outcome.remoteRef) {
      if (!await confirmDestination(branch, outcome.remoteRef)) return outcome;
      return push(changed, branch, confirmed, outcome.remoteRef);
    }
    return outcome;
  };

  const pushOnly = async () => {
    const current = info();
    const pushed = thread();
    if (!current) return;
    if (current.isDefaultBranch && !await confirmPush(pushed, current.branch ?? "")) return;
    let outcome = await pushWithConfirmation(pushed, current.branch, current.isDefaultBranch);
    if (!current.isDefaultBranch && outcome.reason === "default_branch_confirmation" && outcome.branch) {
      if (!await confirmPush(pushed, outcome.branch)) return;
      outcome = await pushWithConfirmation(pushed, current.branch, true);
    }
    if (!outcome.ok) showToast(() => errorText(outcome));
  };

  const commit = (featureBranch: boolean) => work(async () => {
    const dialog = target();
    if (!dialog) return;
    const { thread: committed, info: prepared } = dialog;
    if (prepared.isDefaultBranch && !featureBranch && !confirmation()) {
      confirmation.set(true);
      return;
    }
    const subject = message().trim() || await generate();
    if (!subject) return;
    const outcome = await gitCommit(committed, {
      actionId: startProgress(),
      message: subject,
      filePaths: selected(),
      expectedBranch: prepared.branch,
      confirmDefault: confirmation(),
      featureBranch,
    });
    refreshAfterMutation(committed);
    if (!outcome.ok) {
      result.set(outcome);
      return;
    }
    if (dialog.push && outcome.branch) {
      const pushed = await pushWithConfirmation(committed, outcome.branch, confirmation());
      if (!pushed.ok) {
        retryBranch.set(outcome.branch);
        result.set(pushed);
        return;
      }
    }
    target.set(null);
  });

  const retry = () => work(async () => {
    const dialog = target();
    const branch = retryBranch();
    if (!dialog || !branch) return;
    const failedPush = output();
    const destination = failedPush?.reason === "default_branch_confirmation" ? failedPush.branch : null;
    if (destination && !await confirmPush(dialog.thread, destination)) return;
    const outcome = await pushWithConfirmation(dialog.thread, branch, confirmation() || destination != null);
    if (outcome.ok) target.set(null);
    else result.set(outcome);
  });

  const primary = () => work(async () => {
    if (canCommit()) return loadFiles(choice() === "commitPush");
    if (choice() === "push") return pushOnly();
    if (choice() === "pull") {
      const pulled = thread();
      const outcome = await gitPull(pulled);
      refreshAfterMutation(pulled);
      if (!outcome.ok) showToast(() => errorText(outcome));
    }
  });

  const toggle = (path: string, checked: boolean) => {
    selected.update((current) => (checked ? [...current, path] : current.filter((file) => file !== path)));
  };

  return {
    info,
    target,
    dialogInfo,
    files,
    selected,
    message,
    result,
    confirmation,
    retryBranch,
    output,
    progress,
    busy,
    choice,
    canCommit,
    allSelected,
    canSubmit,
    commitOnly: () => work(() => loadFiles(false)),
    pushOnly: () => work(pushOnly),
    generate: () => work(generate),
    commit,
    retry,
    primary,
    toggle,
  };
}

export type GitActionsState = ReturnType<typeof createGitActions>;
