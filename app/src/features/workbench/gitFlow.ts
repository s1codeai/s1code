import { computed, resource, signal } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { visibleTimer } from "../../lib/windowFocus";
import { canWriteSourceControl, isLive, isOnline, rootOf } from "../../store/session";
import { currentThread } from "../../store/selection";
import type { ThreadView, GitActionInfoView, GitActionProgressView, GitActionView, GitPullResultView, GitPullStatus, GitQuickAction, GitStackedActionOptions } from "../../store/types";
import { gitActionInfo, gitCommitMessage, gitDiff, gitProgress, gitPull, gitRunStackedAction, newGitActionId, onGitAutoPull, onGitProgress } from "../../store/workbench";
import type { IconName } from "../../ui/icons";
import { askChoice, askConfirm } from "../../shared/confirm";
import { openPullRequest, openWorkbench } from "../../shared/panes";
import { failureText } from "../../shared/failures";
import { shortPath, shortRef } from "../../shared/names";
import { availableCheckout, gitInfoRevision, refreshGit, refreshGitState } from "./git";
import { canOpenBranchPicker, openBranchPicker } from "./BranchPicker";
import { requestDiffScope } from "./diff";
import { askInComposer } from "../forge/handoff";

type QuickLook = { icon: IconName; label: () => string; hint?: () => string; tip?: () => string; pushHint: () => string };

export const quickActions: Record<GitQuickAction, QuickLook> = {
  unavailable: { icon: "refresh", label: () => t("diff.refresh"), hint: () => t("git.action.unavailable"), pushHint: () => t("git.action.unavailable") },
  initialize: { icon: "branch", label: () => t("git.action.initialize"), pushHint: () => t("git.action.unavailable") },
  detached: { icon: "branch", label: () => t("branchPicker.switch"), hint: () => t("git.action.detached"), pushHint: () => t("git.menu.detached") },
  conflicts: { icon: "alert-circle", label: () => t("git.action.reviewConflicts"), hint: () => t("git.action.error.unresolvedConflicts"), pushHint: () => t("git.action.error.unresolvedConflicts") },
  commit: { icon: "commit", label: () => t("git.action.commit"), tip: () => t("git.tip.commit"), pushHint: () => t("git.action.noCommitsToPush") },
  commitPush: { icon: "commit", label: () => t("git.action.commitPush"), tip: () => t("git.tip.commitPush"), pushHint: () => t("git.action.noCommitsToPush") },
  commitPushPr: { icon: "pull-request", label: () => t("git.action.commitPushPr"), tip: () => t("git.tip.commitPushPr"), pushHint: () => t("git.action.noCommitsToPush") },
  pushCreatePr: { icon: "pull-request", label: () => t("git.action.pushCreatePr"), tip: () => t("git.tip.pushCreatePr"), pushHint: () => t("git.action.noCommitsToPush") },
  createPr: { icon: "pull-request", label: () => t("git.action.createPr"), tip: () => t("git.tip.createPr"), pushHint: () => t("git.action.noCommitsToPush") },
  push: { icon: "push", label: () => t("git.action.push"), tip: () => t("git.tip.push"), pushHint: () => t("git.action.noCommitsToPush") },
  pull: { icon: "pull", label: () => t("git.action.pull"), tip: () => t("git.tip.pull"), pushHint: () => t("git.menu.behind") },
  diverged: { icon: "reply", label: () => t("git.action.sync"), tip: () => t("git.tip.sync"), pushHint: () => t("git.menu.behind") },
  noRemote: { icon: "push", label: () => t("repository.publish"), tip: () => t("git.tip.publish"), pushHint: () => t("git.action.noRemote") },
  noCommitsToPush: { icon: "push", label: () => t("git.action.push"), hint: () => t("git.action.noCommitsToPush"), pushHint: () => t("git.action.noCommitsToPush") },
  merged: { icon: "merged", label: () => t("git.action.merged"), hint: () => t("git.action.mergedHint"), pushHint: () => t("git.action.noCommitsToPush") },
  upToDate: { icon: "check", label: () => t("git.action.inSync"), hint: () => t("git.action.upToDate"), pushHint: () => t("git.action.noCommitsToPush") },
};

const noResults = () => [];
const prResults = () => [t("git.action.prCreated"), t("git.action.prExisting")];

export const quickResults: Record<GitQuickAction, () => string[]> = {
  unavailable: noResults,
  initialize: noResults,
  detached: noResults,
  conflicts: noResults,
  commit: () => [t("git.action.committed")],
  commitPush: () => [t("git.action.committedAndPushed"), t("git.action.pushed")],
  commitPushPr: () => [...prResults(), t("git.action.committedAndPushed"), t("git.action.pushed")],
  pushCreatePr: () => [...prResults(), t("git.action.pushed")],
  createPr: () => [...prResults(), t("git.action.pushed")],
  push: () => [t("git.action.pushed")],
  pull: () => [t("git.action.pulled"), t("git.action.pullUpToDate")],
  diverged: noResults,
  noRemote: noResults,
  noCommitsToPush: noResults,
  merged: noResults,
  upToDate: noResults,
};

const reasonTexts = new Map<string, (result: GitActionView) => string>([
  ["no_remote", () => t("git.action.error.noRemote")],
  ["push_rejected_by_remote", () => t("git.action.error.pushRejected")],
  ["push_rejected_non_fast_forward", () => t("git.action.error.nonFastForward")],
  ["authentication_failed", () => t("git.action.error.authentication")],
  ["host_key_unverified", () => t("git.action.error.hostKey")],
  ["remote_unreachable", () => t("git.action.error.remote")],
  ["index_locked", () => t("git.action.error.indexLocked")],
  ["identity_missing", () => t("git.action.error.identity")],
  ["nothing_to_commit", () => t("git.action.error.noChanges")],
  ["branch_changed", () => t("git.action.error.branchChanged")],
  ["default_branch_unknown", () => t("git.action.error.defaultBranchUnknown")],
  ["push_destination_differs", (result) => t("git.action.pushDestinationBody", { ref: result.remoteRef ?? "" })],
  ["default_branch_confirmation", () => t("git.action.error.defaultBranchConfirmation")],
  ["invalid_commit_message", () => t("git.action.error.message")],
  ["invalid_file_selection", () => t("git.action.error.selection")],
  ["generation_failed", () => t("git.action.error.generation")],
  ["generation_unavailable", () => t("git.action.error.generation")],
  ["pull_request_generation_failed", () => t("git.action.error.prGeneration")],
  ["pull_request_unavailable", () => t("git.menu.prUnavailable")],
  ["pull_request_base_branch", () => t("git.action.error.prBaseBranch")],
  ["pull_request_push_destination_changed", () => t("git.action.error.prDestination")],
  ["unresolved_conflicts", () => t("git.action.error.unresolvedConflicts")],
  ["merge_requires_full_index", () => t("git.action.mergeFullIndex")],
  ["index_unavailable", () => t("git.action.error.indexUnavailable")],
  ["index_sync_failed", (result) => t("git.action.error.indexSyncFailed", { commit: result.commitSha ?? "", branch: result.branch ?? "" })],
  ["commit_result_unknown", (result) => t("git.action.error.commitResultUnknown", { branch: result.branch ?? "" })],
  ["feature_branch_retained", (result) => t("git.action.error.featureBranchRetained", { branch: result.branch ?? "" })],
  ["feature_branch_rollback_failed", (result) => t("git.action.error.featureBranchRollbackFailed", { branch: result.branch ?? "" })],
  ["operation_in_progress", () => t("git.action.error.operation")],
  ["command_failed", (result) => {
    const detail = gitMessage(result.stderr);
    return detail ? t("git.action.error.command", { detail }) : failureText(result.code);
  }],
]);

function gitMessage(stderr: string) {
  const line = stderr.split("\n").map((text) => text.trim()).findLast((text) => text.length > 0);
  return line?.replace(/^(fatal|error): /, "");
}

export function errorText(result: GitActionView): string {
  const text = result.reason ? reasonTexts.get(result.reason) : undefined;
  return text ? text(result) : failureText(result.code);
}

type ActionFeedback = { title: () => string; description?: () => string; pullRequest?: string };
export type FailedAction = "commit" | "push" | "createPr" | "pull";
const DONE_MS = 10_000;
const PANEL_DONE_MS = 3_000;

const pullFeedback: Record<GitPullStatus, (result: GitPullResultView) => ActionFeedback> = {
  pulled: ({ refName, upstreamRef }) => ({
    title: () => t("git.action.pulled"),
    description: () => upstreamRef
      ? t("git.action.pulledFrom", { ref: refName, upstream: upstreamRef })
      : t("git.action.pulledFromUpstream", { ref: refName }),
  }),
  skippedUpToDate: () => ({ title: () => t("git.action.pullUpToDate") }),
};

export function trackAutoPull() {
  watch(isLive, (live) => {
    if (!live) return;
    return onGitAutoPull((envId, { projectId }) => {
      const thread = currentThread();
      if (thread?.envId === envId && thread.projectId === projectId && !thread.worktreePath) refreshGitState(thread);
    });
  });
}

type CommitAction = "commit" | "commitPush" | "commitPushPr";
type PublishAction = "push" | "createPr";
type Checkout = { key: string; thread: ThreadView; cwd: string };
type CommitTarget = Checkout & { info: GitActionInfoView; action: CommitAction };
type CommitOptions = { featureBranch: boolean; confirmDefault: boolean; commitMessage?: string; filePaths?: string[] };

function keyOfCheckout(thread: ThreadView | undefined): string {
  const cwd = availableCheckout(thread);
  return thread && cwd ? JSON.stringify([thread.envId, thread.threadId, cwd]) : "";
}

export function createGitActions(thread: () => ThreadView, keepInfo = false, listsPull: () => boolean = () => false) {
  const checkoutKey = computed(() => keyOfCheckout(thread()));
  const checkout = (): Checkout => ({ key: checkoutKey(), thread: thread(), cwd: rootOf(thread()) ?? "" });
  const online = () => isOnline(thread().envId);
  const writable = () => canWriteSourceControl(thread());
  const isCurrent = (key: string) => Boolean(key) && checkoutKey() === key && keyOfCheckout(currentThread()) === key && writable();
  const stateKey = computed(() => {
    if (!checkoutKey() || !online()) return null;
    const current = thread();
    const status = current.gitStatus;
    return JSON.stringify([checkoutKey(), current.agentId, current.busy, writable(), status?.headSha,
      status?.branch, status?.dirtyFiles, status?.ahead, status?.behind, status?.hasUpstream,
      status?.workingTree, status?.pr?.state, status?.prLookupFailed]);
  });
  const infoKey = computed(() => {
    const state = stateKey();
    return state ? JSON.stringify([state, gitInfoRevision()]) : null;
  });
  const infoLoad = resource(infoKey, async (key) => ({ key, value: await gitActionInfo(thread()) }));
  const needsConnectionInfo = signal(!online());
  const settled = signal<{ checkout: string; state: string; value: GitActionInfoView } | null>(null);
  watch(infoLoad, (loaded) => {
    const state = stateKey();
    if (!loaded?.value || !state || loaded.key !== infoKey()) return;
    needsConnectionInfo.set(false);
    const current = settled();
    if (current?.state === state && JSON.stringify(current.value) === JSON.stringify(loaded.value)) return;
    settled.set({ checkout: checkoutKey(), state, value: loaded.value });
  });
  watch(online, (connected) => {
    if (!connected) {
      needsConnectionInfo.set(true);
      if (!keepInfo) settled.set(null);
    }
  });
  const shown = (): GitActionInfoView | null => {
    const current = settled();
    if ((!online() && !keepInfo) || !current || current.checkout !== checkoutKey()) return null;
    if (!keepInfo && !current.value.repo && infoLoad()?.key !== infoKey()) return null;
    return current.value;
  };
  const failed = () => Boolean(infoKey()) && !infoLoad.loading() && (Boolean(infoLoad.error()) || (infoLoad()?.key === infoKey() && !infoLoad()?.value));
  const info = (): GitActionInfoView | null => {
    if (!online() || needsConnectionInfo()) return null;
    return keepInfo || (!failed() && settled()?.state === stateKey()) ? shown() : null;
  };
  const loading = () => Boolean(infoKey()) && shown() === null && !failed();
  const settling = () => shown() !== null && info() === null;
  const activeTarget = signal<CommitTarget | null>(null);
  const target = Object.assign(
    () => activeTarget()?.key === checkoutKey() && writable() ? activeTarget() : null,
    { set: activeTarget.set },
  );
  watch(() => [checkoutKey(), writable()] as const, ([key, connected]) => {
    if (!connected || activeTarget()?.key !== key) activeTarget.set(null);
  });
  const dialogInfo = () => target()?.info;
  const successTimer = visibleTimer();
  const elapsedTimer = pending();
  const feedback = signal<{ key: string; value: ActionFeedback } | null>(null);
  const success = () => feedback()?.key === checkoutKey() && online() ? feedback()?.value : undefined;
  const showSuccess = (key: string, value: ActionFeedback) => {
    if (!isCurrent(key)) return;
    feedback.set({ key, value });
    successTimer.after(keepInfo ? DONE_MS : PANEL_DONE_MS, () => feedback.set(null));
  };
  const refusal = signal<{ key: string; action: FailedAction; text: () => string } | null>(null);
  const refused = () => refusal()?.key === checkoutKey() && online() ? refusal() : null;
  const failure = () => refused()?.text();
  const showFailure = (key: string, action: FailedAction, outcome: GitActionView) => {
    if (isCurrent(key)) refusal.set({ key, action, text: () => errorText(outcome) });
  };
  const clearFeedback = () => {
    feedback.set(null);
    refusal.set(null);
  };
  const running = signal<{ key: string; action: GitQuickAction } | null>(null);
  const runningAction = () => running()?.key === checkoutKey() ? running()?.action : undefined;
  const elapsed = signal(0);
  const startRunning = (key: string, action: GitQuickAction) => {
    const started = Date.now();
    running.set({ key, action });
    elapsed.set(0);
    elapsedTimer.every(1000, () => elapsed.set(Math.floor((Date.now() - started) / 1000)));
  };
  const selected = signal<string[]>([]);
  const message = signal("");
  const note = signal("");
  watch(checkoutKey, () => note.set(""));
  const result = signal<GitActionView | null>(null);
  const confirmedDefault = signal(false);
  const retryBranch = signal<string | null>(null);
  const preview = resource(computed(() => retryBranch() ? null : target()), async (dialog) => ({
    dialog, diff: await gitDiff(dialog.thread, { scope: "uncommitted", ignoreWhitespace: false, statOnly: true }),
  }));
  const diff = computed(() => {
    const value = preview();
    return value && value.dialog === target() ? value.diff : undefined;
  });
  const files = () => diff()?.files ?? [];
  const fileError = () => {
    if (preview.error()) return failureText(null);
    const code = diff()?.error;
    return code ? failureText(code) : null;
  };
  watch(diff, (view) => selected.set(view?.files.map((file) => file.path) ?? []));
  const lastPush = signal<{ key: string; actionId: string; output: GitActionView } | null>(null);
  const currentPush = () => lastPush()?.key === checkoutKey() ? lastPush() : null;
  const output = () => currentPush()?.output;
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
  const pushProgress = () => progressRows().filter((entry) => currentPush()?.actionId === entry.actionId);

  function startProgress() {
    const id = newGitActionId(progressThread().envId);
    if (id) actionIds.update((ids) => [...ids, id]);
    return id ?? undefined;
  }

  const work = task(async (action: () => Promise<unknown>) => {
    actionIds.set([]);
    try {
      await action();
    } finally {
      running.set(null);
      elapsedTimer.cancel();
    }
  });
  const activeProgress = () => progressRows().find((entry) => entry.running);
  const busy = () => work.busy() || Boolean(activeProgress());

  const choice = () => !keepInfo && failed() ? "unavailable" : shown()?.action ?? "unavailable";
  const canPrimary = () => {
    if (!online()) return false;
    if (failed() && !info()) return true;
    const ready = info();
    if (!ready) return false;
    const { action } = ready;
    if (action === "conflicts") return true;
    if (!writable()) return false;
    if (action === "diverged") return !thread().archived;
    if (action === "detached") return canOpenBranchPicker(thread());
    if (action === "commit" || action === "commitPush" || action === "commitPushPr") {
      return ready.canCommit;
    }
    return (action === "pull" && ready.canPull) || (action === "push" && ready.canPush)
      || ((action === "createPr" || action === "pushCreatePr") && ready.canCreatePr)
      || (action === "noRemote" && ready.canPublish);
  };
  const allSelected = () => files().length > 0 && selected().length === files().length;
  const hasCommitSelection = () => {
    const review = target();
    const current = info();
    return Boolean(diff() && !fileError() && review && current?.canCommit && current.branch === review.info.branch
      && current.merging === review.info.merging && isCurrent(review.key))
      && !current?.unresolvedConflicts && !review?.info.unresolvedConflicts
      && result()?.reason !== "index_sync_failed" && result()?.reason !== "commit_result_unknown"
      && (selected().length > 0 || review?.info.merging === true);
  };
  const canGenerateMessage = () => hasCommitSelection() && info()?.canGenerate === true;
  const canCommitSelection = () => hasCommitSelection() && (message().trim().length > 0 || info()?.canGenerate === true);
  const canSubmit = () => !busy() && canCommitSelection();

  const openCommit = () => {
    const current = checkout();
    const options = info();
    if (!options?.canCommit || !isCurrent(current.key) || activeProgress()) return;
    actionIds.set([]);
    result.set(null);
    message.set("");
    confirmedDefault.set(false);
    retryBranch.set(null);
    target.set({ ...current, info: options, action: "commit" });
  };

  const generating = signal(false);
  const generate = async () => {
    const dialog = target();
    if (!dialog || !canGenerateMessage()) return undefined;
    result.set(null);
    generating.set(true);
    const generated = await gitCommitMessage(dialog.thread, dialog.info.merging ? [] : selected()).finally(() => generating.set(false));
    if (target() !== dialog) return undefined;
    if (!generated.ok || !generated.message) {
      result.set(generated);
      return undefined;
    }
    message.set(generated.message);
    return generated.message;
  };

  const refreshAfterMutation = (changed: ThreadView, key: string) => {
    if (checkoutKey() === key && online()) infoLoad.refetch();
    refreshGit(changed);
  };

  const runAction = async (changed: Checkout, options: Omit<GitStackedActionOptions, "cwd" | "projectId" | "actionId">) => {
    const { key } = changed;
    if (!isCurrent(key)) return null;
    clearFeedback();
    startRunning(key, options.action);
    const actionId = startProgress() ?? "";
    const outcome = await gitRunStackedAction(changed.thread, { ...options, actionId, cwd: changed.cwd });
    if (options.action === "push" || options.action === "createPr"
      || ((options.action === "commitPush" || options.action === "commitPushPr") && (outcome.ok || outcome.committedBranch))) {
      lastPush.set({ key, actionId, output: outcome });
    }
    refreshAfterMutation(changed.thread, key);
    if ((outcome.commitSha || outcome.committedBranch) && isCurrent(key)) note.set("");
    if (outcome.pr && isCurrent(key)) {
      const pr = outcome.pr;
      showSuccess(key, {
        title: () => pr.created ? t("git.action.prCreated") : t("git.action.prExisting"),
        description: pr.created ? undefined : () => pr.title,
        pullRequest: pr.url,
      });
      if (!listsPull()) openPullRequest(changed.thread, pr);
    } else if (outcome.ok && (options.action !== "commit" || outcome.commitSha)) {
      const subject = outcome.message;
      const upstream = outcome.upstreamBranch;
      showSuccess(key, {
        title: () => {
          if (options.action === "commit") return t("git.action.committed");
          return outcome.commitSha ? t("git.action.committedAndPushed") : t("git.action.pushed");
        },
        description: () => subject ?? (upstream ? t("git.action.upstream", { branch: upstream }) : ""),
      });
    }
    return outcome;
  };

  const publish = (action: PublishAction, changed: Checkout, branch: string | null | undefined, confirmed: boolean, destination?: string) =>
    runAction(changed, {
      action,
      expectedBranch: branch,
      confirmDefault: confirmed,
      confirmDestination: destination,
      featureBranch: false,
    });

  const confirmPush = (changed: Checkout, branch: string) => askConfirm({
    title: t("git.action.confirmPush"),
    target: { icon: "folder", name: shortPath(changed.cwd) },
    body: t("git.action.confirmPushBody", { branch }),
    action: t("git.action.pushTo", { branch }),
  });

  const confirmDestination = (branch: string | null | undefined, ref: string) => askConfirm({
    title: t("git.action.pushDestinationTitle"),
    target: { icon: "branch", name: branch ? `${branch} → ${shortRef(ref)}` : shortRef(ref) },
    body: t("git.action.pushDestinationBody", { ref: shortRef(ref) }),
    action: t("git.action.pushDestinationAction"),
  });

  const confirmPushOutcome = async (action: PublishAction, changed: Checkout, branch: string | null | undefined, confirmed: boolean, outcome: GitActionView | null) => {
    if (outcome?.reason === "push_destination_differs" && outcome.remoteRef) {
      if (!await confirmDestination(branch, outcome.remoteRef)) return outcome;
      return publish(action, changed, branch, confirmed, outcome.remoteRef);
    }
    return outcome;
  };
  const publishWithConfirmation = async (action: PublishAction, changed: Checkout, branch: string | null | undefined, confirmed: boolean) =>
    confirmPushOutcome(action, changed, branch, confirmed, await publish(action, changed, branch, confirmed));

  const publishOnly = async (action: PublishAction) => {
    const current = info();
    const pushed = checkout();
    if (!current || !(action === "push" ? current.canPush : current.canCreatePr)) return;
    if (current.isDefaultBranch && (!await confirmPush(pushed, current.branch ?? "") || !isCurrent(pushed.key) || info()?.branch !== current.branch)) return;
    let outcome = await publishWithConfirmation(action, pushed, current.branch, current.isDefaultBranch);
    if (!current.isDefaultBranch && outcome?.reason === "default_branch_confirmation" && outcome.branch) {
      if (!await confirmPush(pushed, outcome.branch)) return;
      outcome = await publishWithConfirmation(action, pushed, current.branch, true);
    }
    if (outcome && !outcome.ok) showFailure(pushed.key, action, outcome);
  };

  const executeCommit = async (dialog: CommitTarget, options: CommitOptions) => {
    const { key, info: prepared, action } = dialog;
    result.set(null);
    const outcome = await runAction(dialog, { ...options, action, expectedBranch: prepared.branch });
    if (!outcome || !isCurrent(key)) return;
    if (!outcome.ok) {
      const branch = outcome.committedBranch;
      if (!branch) {
        if (target()) result.set(outcome);
        else showFailure(key, "commit", outcome);
        return;
      }
      const nextAction = action === "commitPushPr" ? "createPr" : "push";
      const pushed = await confirmPushOutcome(nextAction, dialog, branch, options.confirmDefault, outcome);
      if (!pushed || !isCurrent(key)) return;
      if (!pushed.ok) {
        retryBranch.set(branch);
        confirmedDefault.set(options.confirmDefault);
        result.set(pushed);
        target.set(dialog);
        return;
      }
    }
    target.set(null);
  };

  const commit = (featureBranch: boolean) => work(async () => {
    const dialog = target();
    const prepared = dialog?.info;
    if (!dialog || !prepared || !canCommitSelection()) return;
    await executeCommit(dialog, {
      commitMessage: message().trim() || undefined,
      filePaths: prepared.merging ? undefined : selected(),
      confirmDefault: !featureBranch && Boolean(prepared.branch),
      featureBranch,
    });
  });

  const quickCommit = async (action: CommitAction, prepared: GitActionInfoView) => {
    const dialog = { ...checkout(), info: prepared, action };
    const branch = prepared.branch ?? "";
    const localCommit = action === "commit";
    const needsConfirmation = !localCommit && prepared.isDefaultBranch;
    const choice = needsConfirmation ? await askChoice({
      title: t("git.action.confirmCommitPush"),
      target: { icon: "folder", name: shortPath(dialog.cwd) },
      body: t("git.action.confirmCommitPushBody", { branch }),
      action: t("git.action.commitPushTo", { branch }),
      secondary: t("git.action.onNewBranch"),
    }) : "accept";
    if (choice === "cancel" || !isCurrent(dialog.key) || info()?.branch !== prepared.branch || !canPrimary()) return;
    const written = note().trim();
    await executeCommit(dialog, {
      commitMessage: written || undefined,
      confirmDefault: (localCommit && Boolean(prepared.branch)) || (needsConfirmation && choice === "accept"),
      featureBranch: choice === "secondary",
    });
  };

  const retry = () => work(async () => {
    const dialog = target();
    const branch = retryBranch();
    if (!dialog || !branch) return;
    result.set(null);
    const failedPush = output();
    const destination = failedPush?.reason === "default_branch_confirmation" ? failedPush.branch : null;
    if (destination && !await confirmPush(dialog, destination)) return;
    const action = dialog.action === "commitPushPr" ? "createPr" : "push";
    const outcome = await publishWithConfirmation(action, dialog, branch, confirmedDefault() || destination != null);
    if (!outcome || target() !== dialog) return;
    if (outcome.ok) target.set(null);
    else result.set(outcome);
  });

  const primary = () => work(async () => {
    if (failed() && !info()) return refreshGitState(thread());
    const ready = info();
    if (!ready || !canPrimary()) return;
    const { action } = ready;
    if (action === "diverged") {
      askInComposer(thread(), t("git.action.syncPrompt", { branch: ready.branch ?? "" }));
      return showSuccess(checkoutKey(), { title: () => t("pull.handed") });
    }
    if (action === "detached") return openBranchPicker(thread());
    if (action === "conflicts") {
      requestDiffScope("uncommitted");
      return openWorkbench("changes", { firstConflict: true });
    }
    const wordless = !ready.canGenerate && !note().trim();
    if (action === "commit" && (wordless || ready.merging)) return openCommit();
    if (action === "commit" || action === "commitPush" || action === "commitPushPr") return quickCommit(action, ready);
    if (action === "push") return publishOnly("push");
    if (action === "createPr" || action === "pushCreatePr") return publishOnly("createPr");
    if (action === "pull") {
      const pulled = thread();
      const key = checkoutKey();
      if (!isCurrent(key)) return;
      clearFeedback();
      startRunning(key, action);
      const outcome = await gitPull(pulled);
      refreshAfterMutation(pulled, key);
      if (!outcome.ok) {
        showFailure(key, "pull", outcome);
      } else if (outcome.pull) {
        showSuccess(key, pullFeedback[outcome.pull.status](outcome.pull));
      }
    }
  });

  const toggle = (path: string, checked: boolean) => {
    selected.update((current) => (checked ? [...current, path] : current.filter((file) => file !== path)));
  };

  return {
    info,
    refreshInfo: () => { if (online()) infoLoad.refetch(); },
    loading,
    settling,
    checkoutKey,
    runningAction,
    elapsed,
    success,
    failure,
    failedAction: () => refused()?.action,
    target,
    dialogInfo,
    files,
    fileError,
    readingFiles: preview.loading,
    expectedFiles: () => target()?.thread?.gitStatus?.dirtyFiles || 3,
    retryFiles: preview.refetch,
    selected,
    message,
    note,
    result,
    retryBranch,
    output,
    activeProgress,
    progress,
    pushProgress,
    busy,
    choice,
    canPrimary,
    allSelected,
    canSubmit,
    canGenerateMessage,
    commitOnly: () => { if (!busy()) openCommit(); },
    pushOnly: () => work(() => publishOnly("push")),
    createPr: () => work(() => publishOnly("createPr")),
    generate: () => work(generate),
    generating: () => generating(),
    commit,
    retry,
    primary,
    toggle,
  };
}

export type GitActionsState = ReturnType<typeof createGitActions>;
