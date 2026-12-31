import { computed, signal, untracked, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { progressiveResource } from "../../lib/snapshot";
import { inTurn, task, watch } from "../../lib/reactive";
import { later, pending } from "../../lib/timers";
import { repairPullRequest, type Repair } from "./handoff";
import { environmentOf } from "../../store/session";
import { askConfirm } from "../../shared/confirm";
import { loadPullRequestActivity, loadPullRequestLabelCandidates, loadPullRequestReviewerCandidates, pullRequestComment,
  pullRequestReplyToThread, pullRequestRequestReviewers, pullRequestRunAction, pullRequestSetLabels, pullRequestSetReaction, pullRequestSetThreadResolution,
  pullRequestSubmitReview, pullRequestUpdate, previewPullRequestReactions } from "../../store/forge";
import type { ForgeTargetView, PullRequestActivityView, PullRequestFocus, PullRequestMergeMethod, PullRequestPanelView, ReviewThreadView, ReviewWriteResult,
  RunActionView, SubmitReviewView } from "../../store/types";
import { Button } from "../../ui/Button";
import type { IconName } from "../../ui/icons";
import { ChoiceItem, MenuItem, SubMenu } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { reviewConfirmation } from "./confirmation";
import type { PullRequestDetailState } from "./PullRequestDetail";
import { BlockedMerge, chooseReviewMergeMethod, confirmMergeText, mergeLabel, MergeMethodMenu, MergeSplit, mergeTargetText, reviewMergeMethod, waitLabel } from "./PullRequestActions";
import { askToClose } from "./askPullRequest";
import { labelCandidate } from "./ReviewFields";
import { settleDelay, settleLimit } from "./pullRequestReads";
import { setRowOverride } from "./listState";
import { reviewDraft, reviewEditorDraft, submitReviewDraft, updateReviewDraft, withReturned } from "./reviewDrafts";
import { sendingID, useOptimistic } from "./optimistic";
import type { SelectionRecord } from "../workbench/selection";
import { forgeWritable, runReviewWrite, type ReviewOutcome } from "./writes";

type Action = RunActionView["action"];
export type Verdict = SubmitReviewView["verdict"];
type Handoff = (message: string) => void;
export type Ask = (message: string, selection?: SelectionRecord) => void;
type Confirm = Action | "approve";
const actionLabels: Record<Action, () => string> = {
  merge: () => t("pr.mergeNow"), enableAutoMerge: () => t("review.enableAuto"), disableAutoMerge: () => t("review.disableAuto"),
  ready: () => t("pr.readyForReview"), draft: () => t("review.convertToDraft"), close: () => t("review.closePullRequest"),
  reopen: () => t("review.reopen"), deleteBranch: () => t("review.deleteBranch"),
};
const busyLabel: Record<Action, () => string> = {
  merge: () => t("review.merging"), ready: () => t("review.markingReady"), close: () => t("review.closing"),
  draft: () => t("review.drafting"), reopen: () => t("review.reopening"), deleteBranch: () => t("review.deleting"),
  enableAutoMerge: () => t("review.enablingAuto"), disableAutoMerge: () => t("review.disablingAuto"),
};
const confirmed: Record<Action, (panel: PullRequestPanelView) => boolean> = {
  merge: (panel) => panel.state === "merged" || panel.inMergeQueue === true,
  ready: (panel) => !panel.isDraft, draft: (panel) => panel.isDraft,
  close: (panel) => panel.state === "closed", reopen: (panel) => panel.state === "open",
  deleteBranch: (panel) => panel.permissions?.canDeleteBranch === false,
  enableAutoMerge: (panel) => Boolean(panel.permissions?.autoMergeEnabled || panel.inMergeQueue || panel.state === "merged"),
  disableAutoMerge: (panel) => !panel.permissions?.autoMergeEnabled && !panel.inMergeQueue,
};
const primaryTestIDs: Record<Action, string> = {
  merge: "pr-merge", ready: "pr-mark-ready", enableAutoMerge: "pr-enable-auto", disableAutoMerge: "pr-action-disableAutoMerge",
  reopen: "pr-action-reopen", deleteBranch: "pr-action-deleteBranch", draft: "pr-action-draft", close: "pr-action-close",
};
const confirmLabels: Partial<Record<Confirm, (base?: string | null) => string>> = {
  merge: confirmMergeText, enableAutoMerge: () => t("review.confirmAuto"),
  close: () => t("review.confirmClose"),
  approve: () => t("review.confirmApprove"),
};

type Reread = "none" | "panel" | "activity" | "both";
const rereads: Record<Reread, { panel: boolean; activity: boolean }> = {
  none: { panel: false, activity: false }, panel: { panel: true, activity: false },
  activity: { panel: false, activity: true }, both: { panel: true, activity: true },
};

type RunningAction = { action: Action; since: number };
const runningActions = signal(new Map<string, RunningAction>());
function setRunning(scope: string, action?: RunningAction) {
  runningActions.update((saved) => {
    const next = new Map(saved);
    if (action) next.set(scope, action);
    else next.delete(scope);
    return next;
  });
}

type Feedback =
  | { kind: "unverified" | "handoff" }
  | { kind: "rejected"; message: string };
const feedbackByScope = signal(new Map<string, Feedback>());
const writes = signal(new Map<string, number>());

function countWrite(scope: string, by: 1 | -1) {
  writes.update((saved) => {
    const next = new Map(saved);
    const left = (next.get(scope) ?? 0) + by;
    if (left > 0) next.set(scope, left);
    else next.delete(scope);
    return next;
  });
}

function setFeedback(scope: string, feedback?: Feedback) {
  feedbackByScope.update((saved) => {
    const next = new Map(saved);
    if (feedback) next.set(scope, feedback);
    else next.delete(scope);
    return next;
  });
}

const softReasons: PullRequestFocus[] = ["noChecks", "noReview", "unverifiedChecks", "verifyMerge"];

export function reviewPrimary(panel: PullRequestPanelView, canApprove: boolean): Action | "approve" | "blocked" | null {
  if (panel.state === "merged") return panel.permissions?.canDeleteBranch ? "deleteBranch" : null;
  if (panel.state === "closed") return panel.permissions?.canEdit ? "reopen" : null;
  if (panel.inMergeQueue) return "disableAutoMerge";
  if (panel.isDraft) return panel.canMarkReady ? "ready" : "blocked";
  if (panel.canMerge) return "merge";
  if (panel.permissions?.autoMergeEnabled) return "disableAutoMerge";
  if (panel.mergeability === "conflicting" || panel.focus === "conflicts") return "blocked";
  const reason = panel.reasons.find((entry) => !softReasons.includes(entry));
  if (reason === "pending" && panel.permissions?.canEnableAutoMerge) return "enableAutoMerge";
  return reason === "reviewRequired" && canApprove ? "approve" : "blocked";
}

export function usePullRequestReview(options: {
  target: () => ForgeTargetView; detail: PullRequestDetailState; scope: () => string;
  activityKey: () => string | null; url: () => string; allow: () => boolean;
  handoff?: Handoff; ask?: Ask; onChanged?: () => void; useStackMerge?: () => boolean;
}) {
  const { detail } = options;
  const panel = detail.panel;
  const permissions = () => panel()?.permissions;
  const draft = () => reviewDraft(options.scope());
  const replyFor = (id: string) => reviewEditorDraft(options.scope, () => `reply:${id}`);
  type Activity = { scope: string; value: PullRequestActivityView; at: number };
  const heldActivity = signal<Activity>();
  const activity = progressiveResource<Activity>(options.activityKey, async (key, info, show) => {
    const target = options.target();
    const scope = options.scope();
    const progress = heldActivity()?.scope === scope ? undefined : (value: PullRequestActivityView) => show({ scope, value, at: Date.now() });
    const value = await loadPullRequestActivity(target, info.signal, JSON.stringify([target, key]), progress, info.refetching);
    if (!value) throw new Error("Review activity unavailable");
    return { scope, value, at: Date.now() };
  }, () => detail.online?.() !== false);
  watch(() => activity.loading() ? undefined : activity(), (value) => {
    if (value) heldActivity.set(value);
  });
  type Preview =
    | { kind: "fields"; change: Parameters<typeof pullRequestUpdate>[2] }
    | { kind: "reviewers" | "labels"; values: string[] }
    | { kind: "resolution"; change: Parameters<typeof pullRequestSetThreadResolution>[2] }
    | { kind: "reaction"; change: Parameters<typeof pullRequestSetReaction>[2] }
    | { kind: "comment"; body: string; at: string; known: ReadonlySet<string> }
    | { kind: "reply"; threadId: string; body: string; at: string; known: ReadonlySet<string> };
  const local = useOptimistic<Preview>();
  const optimistic = async (change: Preview, send: () => Promise<boolean>) => writable() && await local.run(change, send);
  type Written = PullRequestActivityView["comments"][number];
  const added = (comments: Written[], { body, at, known }: { body: string; at: string; known: ReadonlySet<string> }): Written[] => {
    const viewer = permissions()?.viewer;
    if (comments.some((comment) => !known.has(comment.id) && comment.author === viewer && comment.body === body)) return comments;
    return [...comments, {
      id: sendingID(at), kind: "issueComment", author: viewer ?? null, avatarUrl: avatars().get(viewer?.toLowerCase() ?? "") ?? null, body, createdAt: at,
      reviewState: null, commitSha: null, reactions: [],
    }];
  };
  const overlay = (value: PullRequestActivityView, change: Preview): PullRequestActivityView => {
    switch (change.kind) {
      case "comment": return { ...value, comments: added(value.comments, change) };
      case "reply": return {
        ...value, threads: value.threads.map((thread) => thread.id === change.threadId ? { ...thread, comments: added(thread.comments, change) } : thread),
      };
      case "resolution": return {
        ...value, threads: value.threads.map((thread) => thread.id === change.change.threadId ? { ...thread, resolved: change.change.resolved } : thread),
      };
      case "reaction": {
        const { subjectId } = change.change;
        const viewer = permissions()?.viewer ?? undefined;
        const update = (comment: Written) => comment.id === subjectId ? { ...comment, reactions: previewPullRequestReactions(comment.reactions, change.change, viewer) } : comment;
        return {
          ...value, reactions: subjectId ? value.reactions : previewPullRequestReactions(value.reactions, change.change, viewer), comments: value.comments.map(update),
          threads: value.threads.map((thread) => ({ ...thread, comments: thread.comments.map(update) })),
        };
      }
      case "fields": case "reviewers": case "labels": return value;
    }
  };
  const activityValue = () => {
    const loaded = activity() ?? heldActivity();
    return loaded?.scope === options.scope() ? local.changes().reduce(overlay, loaded.value) : undefined;
  };
  watch(() => [detail.refreshing(), activity.loading(), detail.readFailed?.(), activity.error()] as const,
    ([refreshing, activityLoading, failed, activityError]) => local.settle(({ kind }) =>
      kind === "resolution" || kind === "reaction" || kind === "comment" || kind === "reply" ? !activityLoading && !activityError : !refreshing && !failed));
  const fields = (): Parameters<typeof pullRequestUpdate>[2] =>
    Object.assign({}, ...local.changes().map((change) => change.kind === "fields" ? change.change : {}));
  const field = (name: "title" | "body") => fields()[name] ?? panel()?.[name];
  const maintainersEdit = () => fields().maintainerCanModify ?? permissions()?.maintainerCanModify === true;
  const metadata = (name: "labels" | "reviewers") => local.changes().reduce(
    (found, change) => change.kind === name ? change.values : found, permissions()?.[name] ?? []);
  const reviewsByAuthor = computed(() => {
    const statuses = new Map<string, { login: string; state: string }>();
    const comments = activityValue()?.comments ?? [];
    for (const review of [...comments].sort((a, b) => Date.parse(a.createdAt) - Date.parse(b.createdAt))) {
      if (review.kind === "review" && review.author && review.reviewState && review.reviewState !== "COMMENTED") {
        statuses.set(review.author.toLowerCase(), { login: review.author, state: review.reviewState });
      }
    }
    return statuses;
  });
  const people = computed(() => {
    const logins = new Map<string, { login: string; state?: string }>();
    for (const login of metadata("reviewers")) logins.set(login.toLowerCase(), { login });
    for (const [key, review] of reviewsByAuthor()) if (!logins.has(key)) logins.set(key, review);
    return [...logins.values()];
  });
  const avatars = computed(() => {
    const known = new Map<string, string>();
    const remember = (login?: string | null, url?: string | null) => { if (login && url) known.set(login.toLowerCase(), url); };
    remember(panel()?.author, panel()?.avatarUrl);
    const value = activity() ?? heldActivity();
    for (const comment of value?.value.comments ?? []) remember(comment.author, comment.avatarUrl);
    for (const thread of value?.value.threads ?? []) for (const comment of thread.comments) remember(comment.author, comment.avatarUrl);
    return known;
  });
  const avatarOf = (login?: string | null) => login ? avatars().get(login.toLowerCase()) : undefined;
  const writing = () => writes().has(options.scope());
  const running = () => runningActions().get(options.scope());
  const actionPending = () => running()?.action ?? null;
  const feedback = () => feedbackByScope().get(options.scope())?.kind;
  const canRepair = () => Boolean(detail.online?.() && options.handoff && panel()?.headSha && !detail.headChanged());
  const repair = (intent: Repair, completed?: () => void) => {
    const value = panel();
    if (value && canRepair()) repairPullRequest(options.target(), options.url(), value, intent, completed);
  };
  const allowed = () => Boolean(permissions() && options.allow() && environmentOf(options.target().envId)?.sourceControlWrite);
  const permission = () => allowed() && forgeWritable(options.target().envId);
  const writable = () => permission() && !actionPending() && !detail.headChanged() && feedback() !== "unverified" && Boolean(detail.expectedHeadSha());
  const record = (scope: string, result: ReviewOutcome) => {
    switch (result.kind) {
      case "ok": return true;
      case "changed": if (scope === options.scope()) detail.rejectHead(); break;
      case "unknown": setFeedback(scope, { kind: "unverified" }); break;
      case "rejected": setFeedback(scope, { kind: "rejected", message: result.message }); break;
    }
    return false;
  };
  const write = async (run: (target: ForgeTargetView, head: string) => Promise<ReviewWriteResult>, reread: Reread = "panel") => {
    const target = options.target();
    const head = detail.expectedHeadSha();
    if (!head || !writable()) return false;
    const scope = options.scope();
    countWrite(scope, 1);
    setFeedback(scope);
    try {
      return await inTurn(scope, async () => {
        if (feedbackByScope().get(scope)?.kind === "unverified") return false;
        const ok = record(scope, await runReviewWrite(() => run(target, head), target));
        if (ok && scope === options.scope()) {
          if (rereads[reread].activity) activity.refetch();
          if (rereads[reread].panel) {
            detail.refresh();
            options.onChanged?.();
          }
        }
        return ok;
      });
    } finally {
      countWrite(scope, -1);
    }
  };
  const methods = () => panel()?.mergeMethods ?? [];
  const method = () => reviewMergeMethod(options.target(), methods());
  const verifyTimer = pending();
  const mutate = task(async (action: Action, mergeMethod?: PullRequestMergeMethod, version?: string) => {
    const target = options.target();
    const head = detail.expectedHeadSha();
    if (!writable() || writing() || !head) return;
    const scope = options.scope();
    setRunning(scope, { action, since: 0 });
    setFeedback(scope);
    const result = await runReviewWrite(() => pullRequestRunAction(target, head, { action, mergeMethod, expectedVersion: action === "merge" ? version ?? panel()?.version : undefined }), target);
    if (!record(scope, result)) {
      setRunning(scope);
      return;
    }
    detail.refresh();
    setRunning(scope, { action, since: Date.now() });
  });
  watch(() => [running(), panel(), detail.refreshing(), detail.online?.()] as const, ([current, value, loading, online]) => {
    if (!current?.since) return;
    const { action, since } = current;
    const giveUp = () => {
      setRunning(options.scope());
      setFeedback(options.scope(), { kind: "unverified" });
    };
    const elapsed = Date.now() - since;
    if (value && confirmed[action](value)) {
      if (action !== "merge" || value.state === "merged") setRowOverride(options.url(), action);
      setRunning(options.scope());
      options.onChanged?.();
    } else if (!online || detail.headChanged() || (elapsed >= settleLimit && !loading)) giveUp();
    else if (loading) verifyTimer.after(Math.max(0, settleLimit * 2 - elapsed), giveUp);
    else verifyTimer.after(settleDelay(elapsed), () => detail.refresh());
    return verifyTimer.cancel;
  });
  const close = async () => {
    const scope = options.scope();
    if (!writable() || !canChangeState()) return;
    if (await askToClose(options.target().number, panel()?.title) && scope === options.scope() && panel()?.state === "open") await mutate("close");
  };
  const deleteBranch = async () => {
    const target = options.target();
    const branch = panel()?.headBranch;
    const head = detail.expectedHeadSha();
    const scope = options.scope();
    if (!branch || !head || !writable() || !permissions()?.canDeleteBranch) return;
    const accepted = await askConfirm({
      title: t("review.deleteBranch"),
      target: { icon: "branch", name: branch },
      body: t("review.confirmDeleteBranch", { repository: target.repository }),
      action: t("review.deleteBranch"),
      destructive: true,
    });
    if (accepted && scope === options.scope() && head === detail.expectedHeadSha() && branch === panel()?.headBranch
      && permissions()?.canDeleteBranch) await mutate("deleteBranch");
  };
  const approvedHead = signal<string | null>(null);
  const approved = () => {
    const viewer = permissions()?.viewer?.toLowerCase();
    const head = detail.expectedHeadSha();
    if (!viewer || !head) return false;
    if (approvedHead() === head) return true;
    const reviews = activityValue()?.comments.filter((comment) =>
      comment.kind === "review" && comment.author?.toLowerCase() === viewer && comment.commitSha === head
      && ["APPROVED", "CHANGES_REQUESTED", "DISMISSED"].includes(comment.reviewState ?? "")) ?? [];
    const newest = reviews.reduce<(typeof reviews)[number] | undefined>((found, review) =>
      !found || Date.parse(review.createdAt) > Date.parse(found.createdAt) ? review : found, undefined);
    return newest?.reviewState === "APPROVED";
  };
  const reviewOpen = () => panel()?.state === "open" && !panel()?.isDraft;
  const canApprove = () => permission() && reviewOpen() && permissions()?.canApprove === true;
  const canChangeState = () => permissions()?.canEdit === true || panel()?.canMarkReady === true;
  const commentState = (): "open" | "closed" | undefined => {
    if (!canChangeState() || panel()?.state === "merged") return;
    return panel()?.state === "open" ? "closed" : "open";
  };
  const primary = () => {
    const current = panel();
    const viewer = current?.permissions?.viewer?.toLowerCase();
    const requested = viewer && current?.permissions?.reviewers.some((name) => name.toLowerCase() === viewer);
    return actionPending() ?? (current ? reviewPrimary(current, !!requested && canApprove() && !approved()) : null);
  };
  const primaryChoices = (): { action: NonNullable<ReturnType<typeof primary>> }[] => {
    const action = primary();
    return action ? [{ action }] : [];
  };
  const confirm = reviewConfirmation<{ action: Confirm; version?: string }>(computed(() =>
    JSON.stringify([options.scope(), detail.expectedHeadSha(), method()])));
  const armed = (action: Confirm) => confirm.value()?.action === action;
  const trigger = (action: Confirm, run: (version?: string) => void) => {
    if (!writable()) return;
    if (!confirmLabels[action] || armed(action)) {
      const version = confirm.value()?.version;
      confirm.clear();
      run(version);
    } else confirm.arm({ action, version: panel()?.version ?? undefined });
  };
  const sendReview = task(async (choice: Verdict, quick?: boolean, sent?: () => void) => {
    if (choice !== "comment" && !canApprove()) return;
    const head = detail.expectedHeadSha();
    const posted = await submitReviewDraft(options.scope(), head, choice, quick === true, (change) =>
      write((target, sha) => pullRequestSubmitReview(target, sha, change), "both"));
    if (!posted) return;
    if (choice === "approve") approvedHead.set(head);
    else if (choice === "requestChanges") approvedHead.set(null);
    sent?.();
  });
  const sendComment = async (state?: "open" | "closed") => {
    const key = options.scope();
    const body = reviewDraft(key).comment;
    if (!body.trim() || !writable() || (state && !canChangeState())) return;
    updateReviewDraft(key, (draft) => ({ ...draft, comment: "" }));
    const known = new Set(activityValue()?.comments.map(({ id }) => id));
    const posted = await optimistic({ kind: "comment", body: body.trim(), at: new Date().toISOString(), known },
      () => write((target, head) => pullRequestComment(target, head, { body: body.trim(), state }), state ? "both" : "activity"));
    if (!posted) updateReviewDraft(key, (draft) => ({ ...draft, comment: withReturned(body, draft.comment) }));
  };
  const sendReply = (thread: ReviewThreadView, body: string) => optimistic(
    { kind: "reply", threadId: thread.id, body, at: new Date().toISOString(), known: new Set(thread.comments.map(({ id }) => id)) },
    () => write((target, head) => pullRequestReplyToThread(target, head, { threadId: thread.id, body }), "activity"));
  const busy = () => Boolean(actionPending()) || writing() || mutate.busy() || sendReview.busy();
  const confirmPress = (action: Confirm, run: (version?: string) => void, build: (press: () => void) => JSX.Element) =>
    <View onTouchStart={(event) => { if (armed(action)) event.stopPropagation(); }}>
      {build(() => trigger(action, run))}
    </View>;

  const primaryControl = (value: NonNullable<ReturnType<typeof primary>>) => {
    if (value === "blocked") return <BlockedMerge panel={panel()} method={method()} readOnly={!allowed()} />;
    if (!allowed()) return <BlockedMerge panel={panel()} method={method()} readOnly />;
    if (value === "approve") {
      const label = () => {
        if (sendReview.busy()) return t("pr.approving");
        return armed("approve") ? t("review.confirmApprove") : t("review.approve");
      };
      return confirmPress("approve", () => void sendReview("approve", true), (press) =>
        <Button label={label()} labels={[t("review.approve"), t("review.confirmApprove"), t("pr.approving")]}
          icon="check" busy={sendReview.busy()} variant="solid" disabled={!writable() || busy()} testID="pr-approve" onPress={press} />);
    }
    const action = value;
    const idle = () => {
      const chosen = method();
      if (action === "merge" && chosen) return mergeLabel[chosen]();
      if (action === "disableAutoMerge" && panel()?.inMergeQueue) return t("review.removeFromQueue");
      return actionLabels[action]();
    };
    const confirming = () => confirmLabels[action]?.(panel()?.baseBranch) ?? idle();
    const label = () => {
      if (actionPending() === action) return busyLabel[action]();
      return armed(action) ? confirming() : idle();
    };
    const tip = () => {
      if (!detail.online?.()) return t("refresh.offline");
      const chosen = method();
      const head = detail.expectedHeadSha();
      return action === "merge" && chosen && head ? mergeTargetText({ method: chosen, head, base: panel()?.baseBranch }) : undefined;
    };
    const run = (version?: string) => {
      if (action === "deleteBranch") { void deleteBranch(); return; }
      const chosen = method();
      void mutate(action, action === "merge" || action === "enableAutoMerge" ? chosen ?? undefined : undefined, version);
    };
    return <MergeSplit split={action === "merge" && methods().length > 1} tooltip={<If when={tip()}>{(text) => <Tip label={text()} placement="bottom" />}</If>}>
      {confirmPress(action, run, (press) =>
        <Button selected={armed(action)} variant={action === "disableAutoMerge" ? "outline" : "solid"}
          icon={action === "merge" ? "merged" : "check"} label={label()}
          labels={[idle(), busyLabel[action](), confirming(),
            ...(action === "merge" ? methods().map((choice) => mergeLabel[choice]()) : [])]}
          disabled={!writable() || busy() || (action === "merge" && options.useStackMerge?.() === true)}
          busy={actionPending() === action} testID={primaryTestIDs[action]} onPress={press} />)}
      <If when={action === "merge"}>
        <MergeMethodMenu methods={methods()} value={method()} disabled={!writable() || busy()}
          choose={(value) => chooseReviewMergeMethod(options.target(), value)} />
      </If>
    </MergeSplit>;
  };
  const actionItem = (action: Action, icon: IconName, label = actionLabels[action], asks = false) =>
    <MenuItem icon={icon} label={label()} asks={asks} destructive={action === "deleteBranch"} disabled={!writable() || busy()} testID={`pr-action-${action}`}
      onSelect={() => {
        if (action === "deleteBranch") void deleteBranch();
        else if (action === "close") void close();
        else void mutate(action, action === "enableAutoMerge" ? method() ?? undefined : undefined);
      }} />;
  const menuActions = () => untracked((): Partial<Record<Action, boolean>> => {
    const value = panel();
    const open = allowed() && value?.state === "open";
    const automatic = value?.permissions?.autoMergeEnabled === true;
    const changes = canChangeState();
    return {
      enableAutoMerge: open && primary() !== "enableAutoMerge" && value.permissions?.canEnableAutoMerge && !value.isDraft && !value.inMergeQueue && !automatic,
      disableAutoMerge: open && automatic && primary() === "merge",
      draft: open && changes && !value.isDraft,
      ready: open && changes && value.isDraft && primary() !== "ready",
      close: permission() && changes && value?.state === "open",
      reopen: permission() && changes && value?.state === "closed",
      deleteBranch: permission() && permissions()?.canDeleteBranch,
    };
  });
  const changes = (values: string[], before: string[], apply: (target: ForgeTargetView, head: string, values: string[], add: boolean) => Promise<ReviewWriteResult>) =>
    write(async (target, head) => {
      const removed = before.filter((value) => !values.includes(value));
      const added = values.filter((value) => !before.includes(value));
      if (removed.length) {
        const reply = await apply(target, head, removed, false);
        if (reply.error) return reply;
      }
      if (!added.length) return {};
      const reply = await apply(target, head, added, true);
      if (reply.error && removed.length) detail.refresh();
      return reply;
    });

  return {
    draft, replyFor, activity, activityValue, activityStaleSince: () => activity.error() ? heldActivity()?.at : undefined, activityKey: options.activityKey, hasReviewData: () => Boolean(permissions()), permission, writable, write,
    get handoff() { return options.handoff; }, get ask() { return options.ask; }, target: options.target, scope: options.scope, url: options.url,
    field,
    update: (change: Parameters<typeof pullRequestUpdate>[2]) => optimistic({ kind: "fields", change },
      () => write((target, head) => pullRequestUpdate(target, head, change))),
    react: (change: Parameters<typeof pullRequestSetReaction>[2]) => optimistic({ kind: "reaction", change },
      () => write((target, head) => pullRequestSetReaction(target, head, change), "activity")),
    resolve: (change: Parameters<typeof pullRequestSetThreadResolution>[2]) => optimistic({ kind: "resolution", change },
      () => write((target, head) => pullRequestSetThreadResolution(target, head, change), "both")),
    repair, canRepair,
    hasPrimary: () => feedback() === "unverified" || primaryChoices().length > 0,
    fix(intent: Repair) {
      repair(intent, () => {
        const scope = options.scope();
        setFeedback(scope, { kind: "handoff" });
        later(3_000, () => { if (feedbackByScope().get(scope)?.kind === "handoff") setFeedback(scope); });
      });
    },
    primary: () => <If when={feedback() === "unverified"} else={
      <Each of={primaryChoices()} key={(choice) => choice.action}>
        {(choice) => primaryControl(choice().action)}
      </Each>
    }><Button variant="outline" icon="refresh" label={t("pr.refresh")} testID="pr-verify-write"
      disabled={!detail.online?.() || detail.refreshing()} busy={detail.refreshing()} onPress={() => detail.refresh(true)} /></If>,
    status: () => {
      if (feedback() === "handoff") return t("pr.addedToChat");
      if (feedback() === "unverified") return t("pr.resultUnknown");
      const result = feedbackByScope().get(options.scope());
      if (result?.kind === "rejected") return result.message;
      return undefined;
    },
    statusTone: () => {
      if (feedback() === "rejected") return "destructive";
      if (feedback() === "unverified") return "warning";
      return undefined;
    },
    overridesAction: () => feedback() === "unverified",
    refreshed: () => { if (feedback() === "unverified") setFeedback(options.scope()); },
    changeItems: () => {
      const shown = menuActions();
      return <>
        <If when={shown.enableAutoMerge}>{actionItem("enableAutoMerge", "zap", () => waitLabel(panel()))}</If>
        <If when={shown.disableAutoMerge}>{actionItem("disableAutoMerge", "zap")}</If>
        <If when={shown.draft}>{actionItem("draft", "pending")}</If>
        <If when={shown.ready}>{actionItem("ready", "check-circle")}</If>
      </>;
    },
    endItems: () => {
      const shown = menuActions();
      return <>
        <If when={shown.close}>{actionItem("close", "close", undefined, true)}</If>
        <If when={shown.reopen}>{actionItem("reopen", "refresh")}</If>
        <If when={shown.deleteBranch}>{actionItem("deleteBranch", "trash", undefined, true)}</If>
      </>;
    },
    people, avatarOf,
    canRequest: () => writable() && permissions()?.canRequestReviewers === true,
    canLabel: () => writable() && permissions()?.canLabel === true,
    reviewers: () => metadata("reviewers"), labels: () => metadata("labels"), labelColors: () => permissions()?.labelColors ?? [],
    async loadReviewers(query: string) {
      const reply = await loadPullRequestReviewerCandidates(options.target(), query);
      return { error: reply.error, values: reply.value?.people.map((person) => ({ value: person.login })) ?? [] };
    },
    async loadLabels(query: string) {
      const reply = await loadPullRequestLabelCandidates(options.target(), query);
      return { error: reply.error, values: reply.value?.labels.map(labelCandidate) ?? [] };
    },
    saveReviewers: (values: string[], before: string[]) => optimistic({ kind: "reviewers", values },
      () => changes(values, before, (target, head, reviewers, requested) => pullRequestRequestReviewers(target, head, { reviewers, requested }))),
    saveLabels: (values: string[], before: string[]) => optimistic({ kind: "labels", values },
      () => changes(values, before, (target, head, labels, applied) => pullRequestSetLabels(target, head, { labels, applied }))),
    allowed, canApprove, sendReview, sendComment, sendReply,
    staleDraft: () => draft().lines.some((line) => line.head !== detail.expectedHeadSha()),
    commentState, viewer: () => permissions()?.viewer ?? undefined,
    offline: () => detail.online?.() === false,
    maintainers: {
      offered: () => allowed() && panel()?.state === "open" && permissions()?.canEditMaintainers === true,
      edit: maintainersEdit,
      toggle: (allow: boolean) => optimistic({ kind: "fields", change: { maintainerCanModify: allow } },
        () => write((target, head) => pullRequestUpdate(target, head, { maintainerCanModify: allow }))),
    },
  };
}

export type PullRequestReview = ReturnType<typeof usePullRequestReview>;

export function ReviewHandoff(props: { ask?: Handoff; canRepair: boolean; onRepair: () => void }) {
  return <If when={props.ask}>
    <SubMenu icon="chat" label={t("pr.askInChat")} testID="pr-ask-in-chat">
      <ChoiceItem label={t("pr.askQuestion")} testID="pr-add-to-chat" onSelect={() => props.ask?.("")} />
      <ChoiceItem label={t("pr.explain")} onSelect={() => props.ask?.(t("pr.explainPrompt"))} />
      <ChoiceItem label={t("pr.fixFindings")} testID="pr-fix-findings" disabled={!props.canRepair} onSelect={props.onRepair} />
    </SubMenu>
  </If>;
}
