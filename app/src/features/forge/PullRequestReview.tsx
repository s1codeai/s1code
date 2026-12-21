import { computed, openUrl, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { progressiveResource } from "../../lib/snapshot";
import { task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { repairPullRequest, type Repair } from "./handoff";
import { environmentOf } from "../../store/session";
import { askConfirm } from "../../shared/confirm";
import { loadPullRequestActivity, loadPullRequestLabelCandidates, loadPullRequestReviewerCandidates, pullRequestComment,
  pullRequestRequestReviewers, pullRequestRunAction, pullRequestSetLabels, pullRequestSetReaction, pullRequestSetThreadResolution,
  pullRequestSubmitReview, pullRequestUpdate, previewPullRequestReactions } from "../../store/forge";
import type { ForgeReactionView, ForgeTargetView, PullRequestActivityView, PullRequestMergeMethod, PullRequestPanelView, ReviewWriteResult,
  RunActionView, SubmitReviewView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { IconButton } from "../../ui/IconButton";
import { MenuItem, MenuSeparator, SubMenu } from "../../ui/Menu";
import { Segmented } from "../../ui/Segmented";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { reviewConfirmation } from "./confirmation";
import type { PullRequestDetailState } from "./PullRequestDetail";
import { chooseReviewMergeMethod, mergeLabel, MergeMethodMenu, reviewMergeMethod } from "./PullRequestActions";
import { reviewStatus } from "./PullRequestContent";
import { labelCandidate, ReviewInput, ReviewPicker } from "./ReviewFields";
import { setRowOverride } from "./listState";
import { reviewDraft, reviewEditorDraft, updateReviewDraft } from "./reviewDrafts";
import { forgeWritable, runReviewWrite, type ReviewOutcome } from "./writes";

type Action = RunActionView["action"];
type Verdict = SubmitReviewView["verdict"];
type Handoff = (message: string) => void;
type Confirm = Action | "approve";
type Mode = "comment" | "review";
const verdictLabels: Record<Verdict, () => string> = {
  comment: () => t("review.comment"), approve: () => t("review.approve"), requestChanges: () => t("review.requestChanges"),
};
const verdicts = Object.keys(verdictLabels) as Verdict[];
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
const confirmLabels: Partial<Record<Confirm, () => string>> = {
  merge: () => t("pr.confirmMerge"), enableAutoMerge: () => t("review.confirmAuto"),
  close: () => t("review.confirmClose"),
  approve: () => t("review.confirmApprove"),
};

type RunningAction = {
  action: Action; until: number; merge?: { method: PullRequestMergeMethod; head: string; base: string };
};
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
const writingScopes = signal(new Set<string>());

function setFeedback(scope: string, feedback?: Feedback) {
  feedbackByScope.update((saved) => {
    const next = new Map(saved);
    if (feedback) next.set(scope, feedback);
    else next.delete(scope);
    return next;
  });
}

export function reviewPrimary(panel: PullRequestPanelView, canApprove: boolean) {
  if (panel.state === "merged") return panel.permissions?.canDeleteBranch ? "deleteBranch" : null;
  if (panel.state === "closed") return panel.permissions?.canEdit ? "reopen" : null;
  if (panel.inMergeQueue) return "disableAutoMerge";
  if (panel.isDraft) return panel.canMarkReady ? "ready" : null;
  if (panel.canMerge) return "merge";
  if (panel.permissions?.autoMergeEnabled) return "disableAutoMerge";
  if (panel.mergeability === "conflicting" || panel.focus === "conflicts") return "resolve";
  const focus = panel.reasons.find((reason) => !["noChecks", "noReview", "unverifiedChecks", "verifyMerge"].includes(reason));
  switch (focus) {
    case "failing": return "fixChecks";
    case "changesRequested": return "fixFindings";
    case "pending": return panel.permissions?.canEnableAutoMerge ? "enableAutoMerge" : null;
    case "reviewRequired": return canApprove ? "approve" : null;
    case "incomplete": return "refresh";
    case "actionRequired":
    case "noMethod": return "external";
    case "cancelled":
    case "ready":
    case "draft":
    case "conflicts":
    case "merged":
    case "closed":
    case "queued":
    case "noChecks":
    case "noReview":
    case "unverifiedChecks":
    case "verifyMerge":
    case undefined: break;
  }
  if (focus) return null;
  if (!panel.mergeMethods.length) return "external";
  return panel.mergeability === "unknown" || !panel.mergeability ? "refresh" : "external";
}

export function usePullRequestReview(options: {
  target: () => ForgeTargetView; detail: PullRequestDetailState; scope: () => string;
  activityKey: () => string | null; url: () => string; allow: () => boolean;
  handoff?: Handoff; onChanged?: () => void; useStackMerge?: () => boolean;
  onCommentPosted?: (body: string, previous: ReadonlySet<string>) => void;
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
  });
  watch(() => activity.loading() ? undefined : activity(), (value) => {
    if (value) heldActivity.set(value);
  });
  type Preview =
    | { kind: "fields"; change: Parameters<typeof pullRequestUpdate>[2] }
    | { kind: "reviewers" | "labels"; values: string[] }
    | { kind: "resolution"; change: Parameters<typeof pullRequestSetThreadResolution>[2] }
    | { kind: "reaction"; change: Parameters<typeof pullRequestSetReaction>[2] };
  const overlay = signal<{ change: Preview; saved: boolean }>();
  const preview = () => overlay()?.change;
  const optimistic = async (change: Preview, send: () => Promise<boolean>) => {
    if (!writable()) return false;
    overlay.set({ change, saved: false });
    const ok = await send();
    overlay.set(ok ? { change, saved: true } : undefined);
    return ok;
  };
  const overlayReactions = (reactions: ForgeReactionView[], id?: string) => {
    const change = preview();
    return change?.kind === "reaction" && (change.change.subjectId ?? undefined) === id
      ? previewPullRequestReactions(reactions, change.change, permissions()?.viewer ?? undefined)
      : reactions;
  };
  const activityValue = () => {
    const loaded = activity() ?? heldActivity();
    const value = loaded?.scope === options.scope() ? loaded.value : undefined;
    const local = preview();
    if (!value || !local) return value;
    if (local.kind === "resolution") return {
      ...value, threads: value.threads.map((thread) => thread.id === local.change.threadId ? { ...thread, resolved: local.change.resolved } : thread),
    };
    if (local.kind === "reaction") {
      const update = (comment: PullRequestActivityView["comments"][number]) =>
        comment.id === local.change.subjectId ? { ...comment, reactions: overlayReactions(comment.reactions, comment.id) } : comment;
      return {
        ...value, reactions: overlayReactions(value.reactions), comments: value.comments.map(update),
        threads: value.threads.map((thread) => ({ ...thread, comments: thread.comments.map(update) })),
      };
    }
    return value;
  };
  watch(() => [detail.refreshing(), activity.loading(), detail.readFailed?.(), activity.error()] as const,
    ([refreshing, activityLoading, failed, activityError]) => {
      const local = overlay();
      if (!local?.saved) return;
      const readActivity = local.change.kind === "resolution" || local.change.kind === "reaction";
      if (readActivity ? !activityLoading && !activityError : !refreshing && !failed) overlay.set(undefined);
    });
  const field = (name: "title" | "body") => {
    const local = preview();
    return local?.kind === "fields" ? local.change[name] ?? panel()?.[name] : panel()?.[name];
  };
  const metadata = (name: "labels" | "reviewers") => {
    const local = preview();
    return local?.kind === name ? local.values : permissions()?.[name] ?? [];
  };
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
  const writing = () => writingScopes().has(options.scope());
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
  const writable = () => permission() && !writing() && !actionPending() && !detail.headChanged() && feedback() !== "unverified" && Boolean(detail.expectedHeadSha());
  const record = (scope: string, result: ReviewOutcome) => {
    switch (result.kind) {
      case "ok": return true;
      case "changed": if (scope === options.scope()) detail.rejectHead(); break;
      case "unknown": setFeedback(scope, { kind: "unverified" }); break;
      case "rejected": setFeedback(scope, { kind: "rejected", message: result.message }); break;
    }
    return false;
  };
  const write = async (run: (target: ForgeTargetView, head: string) => Promise<ReviewWriteResult>, refresh = true) => {
    const target = options.target();
    const head = detail.expectedHeadSha();
    if (!head || !writable()) return false;
    const scope = options.scope();
    writingScopes.update((saved) => new Set(saved).add(scope));
    setFeedback(scope);
    try {
      const ok = record(scope, await runReviewWrite(() => run(target, head), target));
      if (ok && refresh && scope === options.scope()) {
        detail.refresh();
        options.onChanged?.();
      }
      return ok;
    } finally {
      writingScopes.update((saved) => {
        const next = new Set(saved);
        next.delete(scope);
        return next;
      });
    }
  };
  const methods = () => panel()?.mergeMethods ?? [];
  const method = () => reviewMergeMethod(options.target(), methods());
  const verifyTimer = pending();
  const mutate = task(async (action: Action, mergeMethod?: PullRequestMergeMethod, version?: string) => {
    const target = options.target();
    const head = detail.expectedHeadSha();
    if (!writable() || !head) return;
    const scope = options.scope();
    const merge = action === "merge" && mergeMethod ? { method: mergeMethod, head, base: panel()?.baseBranch ?? "" } : undefined;
    setRunning(scope, { action, until: 0, merge });
    setFeedback(scope);
    const result = await runReviewWrite(() => pullRequestRunAction(target, head, { action, mergeMethod, expectedVersion: action === "merge" ? version ?? panel()?.version : undefined }), target);
    if (!record(scope, result)) {
      setRunning(scope);
      return;
    }
    detail.refresh();
    setRunning(scope, { action, until: Date.now() + 15_000, merge });
  });
  watch(() => [running(), panel(), detail.refreshing(), detail.online?.()] as const, ([current, value, loading, online]) => {
    if (!current?.until) return;
    const { action, until } = current;
    if (value && confirmed[action](value)) {
      if (action !== "merge" || value.state === "merged") setRowOverride(options.url(), action);
      setRunning(options.scope());
      options.onChanged?.();
    } else if (!online || Date.now() >= until || detail.headChanged()) {
      setRunning(options.scope());
      setFeedback(options.scope(), { kind: "unverified" });
    } else verifyTimer.after(loading ? Math.max(0, until - Date.now()) : 1500, () => {
      if (Date.now() >= until) {
        setRunning(options.scope());
        setFeedback(options.scope(), { kind: "unverified" });
      } else detail.refresh();
    });
    return verifyTimer.cancel;
  });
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
  const open = signal(false);
  const mode = signal<Mode>("comment");
  const verdict = signal<Verdict>("comment");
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
  const commentState = () => {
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
  const reviewStarted = () => Boolean(draft().summary.trim() || draft().lines.length);
  const openComposer = (value: boolean) => {
    if (value) mode.set(reviewStarted() ? "review" : "comment");
    open.set(value);
  };
  const confirm = reviewConfirmation<{ action: Confirm; control: "primary" | "menu"; version?: string }>(computed(() =>
    JSON.stringify([options.scope(), detail.expectedHeadSha(), method()])));
  const armed = (action: Confirm, control: "primary" | "menu") =>
    confirm.value()?.action === action && confirm.value()?.control === control;
  const trigger = (action: Confirm, control: "primary" | "menu", run: (version?: string) => void) => {
    if (!writable()) return;
    if (!confirmLabels[action] || armed(action, control)) {
      const version = confirm.value()?.version;
      confirm.clear();
      run(version);
    } else confirm.arm({ action, control, version: panel()?.version ?? undefined }, control === "primary");
  };
  const sendReview = task(async (choice: Verdict, quick = false) => {
    if (choice !== "comment" && !canApprove()) return;
    const key = options.scope();
    const saved = reviewDraft(key);
    const head = detail.expectedHeadSha();
    const body = quick ? "" : saved.summary.trim();
    const lines = quick ? [] : saved.lines;
    if (lines.some((line) => line.head !== head) || (choice !== "approve" && !body && !lines.length)) return;
    const comments = lines.map(({ path, line, startLine, side, body }) => ({ path, line, startLine, side, body }));
    if (!await write((target, head) => pullRequestSubmitReview(target, head, { verdict: choice, body, comments }))) return;
    if (choice === "approve") approvedHead.set(head);
    else if (choice === "requestChanges") approvedHead.set(null);
    const sent = new Set(lines.map(({ id }) => id));
    if (!quick) updateReviewDraft(key, (draft) => ({
      ...draft, lines: draft.lines.filter(({ id }) => !sent.has(id)), summary: draft.summary === saved.summary ? "" : draft.summary,
    }));
    open.set(false);
  });
  const sendComment = task(async (state?: "open" | "closed") => {
    const key = options.scope();
    const body = reviewDraft(key).comment;
    if (!body.trim() || (state && !canChangeState())) return;
    const previous = new Set(activityValue()?.comments.map(({ id }) => id));
    if (await write((target, head) => pullRequestComment(target, head, { body: body.trim(), state }))) {
      updateReviewDraft(key, (draft) => draft.comment === body ? { ...draft, comment: "" } : draft);
      open.set(false);
      if (key === options.scope()) options.onCommentPosted?.(body.trim(), previous);
    }
  });
  const busy = () => Boolean(actionPending()) || writing() || mutate.busy() || sendReview.busy() || sendComment.busy();
  const confirmPress = (action: Confirm, run: (version?: string) => void, build: (press: () => void) => JSX.Element) =>
    <View onTouchStart={(event) => { if (armed(action, "primary")) event.stopPropagation(); }}>
      {build(() => trigger(action, "primary", run))}
    </View>;

  const primaryControl = (value: NonNullable<ReturnType<typeof primary>>) => {
    if (value === "external") return <Button size="small" label={t("pr.openOnGitHub")} icon="external"
      onPress={() => void openUrl(options.url())} />;
    if (value === "refresh" || feedback() === "unverified") return <Button size="small" variant="outline"
      label={t("pr.refresh")} labels={[t("pr.refresh")]} icon="refresh" disabled={!detail.online?.() || detail.refreshing()}
      busy={detail.refreshing()} onPress={() => detail.refresh(true)} />;
    if (!allowed() && value !== "resolve" && value !== "fixChecks" && value !== "fixFindings") return <Txt size="small" tone="3">{t("pr.readOnly")}</Txt>;
    if (value === "resolve" || value === "fixChecks" || value === "fixFindings") {
      const next = {
        resolve: { label: () => t("pr.resolveConflicts"), intent: "resolve" },
        fixChecks: { label: () => t("pr.fixFailing"), intent: "checks" },
        fixFindings: { label: () => t("pr.fixFindings"), intent: "review" },
      } as const;
      const { label, intent } = next[value];
      if (!options.handoff) return <Button size="small" label={t("pr.openOnGitHub")} icon="external" onPress={() => void openUrl(options.url())} />;
      return <Button size="small" label={label()} icon={feedback() === "handoff" ? "check" : "chat"} variant="outline" testID="pr-fix"
        disabled={!canRepair()} onPress={() => repair(intent, () => setFeedback(options.scope(), { kind: "handoff" }))} />;
    }
    if (value === "approve") {
      const label = () => {
        if (sendReview.busy()) return t("pr.approving");
        return armed("approve", "primary") ? t("review.confirmApprove") : t("review.approve");
      };
      return confirmPress("approve", () => void sendReview("approve", true), (press) =>
        <Button size="small" label={label()} labels={[t("review.approve"), t("review.confirmApprove"), t("pr.approving")]}
          icon="check" busy={sendReview.busy()} variant="solid" disabled={!writable() || busy()} testID="pr-approve" onPress={press} />);
    }
    const action = value;
    const idle = () => {
      const chosen = method();
      if (action === "merge" && chosen) return mergeLabel[chosen]();
      if (action === "disableAutoMerge" && panel()?.inMergeQueue) return t("review.removeFromQueue");
      return actionLabels[action]();
    };
    const label = () => {
      if (actionPending() === action) return busyLabel[action]();
      return armed(action, "primary") ? confirmLabels[action]?.() ?? idle() : idle();
    };
    const run = (version?: string) => {
      if (action === "deleteBranch") { void deleteBranch(); return; }
      const chosen = method();
      void mutate(action, action === "merge" || action === "enableAutoMerge" ? chosen ?? undefined : undefined, version);
    };
    return <View class="shrink-0 flex-row items-center" classList={{ "rounded-(--radius-compact) bg-surface-2": action === "merge" && methods().length > 1 }} tooltip={!detail.online?.() ? <Tip label={t("refresh.offline")} /> : undefined}>
      {confirmPress(action, run, (press) =>
        <Button size="small" selected={armed(action, "primary")} variant={action === "disableAutoMerge" ? "outline" : "solid"}
          icon={action === "merge" ? "merged" : "check"} label={label()}
          labels={[idle(), busyLabel[action](), ...(confirmLabels[action] ? [confirmLabels[action]?.() ?? idle()] : []),
            ...(action === "merge" ? methods().map((choice) => mergeLabel[choice]()) : [])]}
          disabled={!writable() || busy() || (action === "merge" && options.useStackMerge?.() === true)}
          busy={actionPending() === action} testID={primaryTestIDs[action]} onPress={press} />)}
      <If when={action === "merge"}>
        <MergeMethodMenu methods={methods()} value={method()} disabled={!writable() || busy()}
          choose={(value) => chooseReviewMergeMethod(options.target(), value)} />
      </If>
    </View>;
  };
  const menuActionLabel = (action: Action) => {
    if (actionPending() === action) return busyLabel[action]();
    if (armed(action, "menu")) return confirmLabels[action]?.() ?? actionLabels[action]();
    if (action === "disableAutoMerge" && panel()?.inMergeQueue) return t("review.removeFromQueue");
    return actionLabels[action]();
  };
  const actionItem = (action: Action, destructive = false) => <MenuItem
    label={menuActionLabel(action)}
    disabled={!writable() || busy()} destructive={destructive} testID={`pr-action-${action}`}
    closeOnSelect={!confirmLabels[action] || armed(action, "menu")}
    onSelect={() => trigger(action, "menu", () => void mutate(action, action === "merge" || action === "enableAutoMerge" ? method() ?? undefined : undefined))} />;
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
    get handoff() { return options.handoff; }, target: options.target, scope: options.scope, url: options.url,
    field,
    update: (change: Parameters<typeof pullRequestUpdate>[2]) => optimistic({ kind: "fields", change },
      () => write((target, head) => pullRequestUpdate(target, head, change))),
    react: (change: Parameters<typeof pullRequestSetReaction>[2]) => optimistic({ kind: "reaction", change },
      () => write((target, head) => pullRequestSetReaction(target, head, change))),
    resolve: (change: Parameters<typeof pullRequestSetThreadResolution>[2]) => optimistic({ kind: "resolution", change },
      () => write((target, head) => pullRequestSetThreadResolution(target, head, change))),
    menuClosed: () => { if (confirm.value()?.control === "menu") confirm.clear(); },
    repair, canRepair,
    primary: () => <If when={feedback() === "unverified"} else={
      <Each of={primaryChoices()} key={(choice) => choice.action}>
        {(choice) => primaryControl(choice().action)}
      </Each>
    }><Button size="small" variant="outline" icon="refresh" label={t("pr.refresh")} testID="pr-verify-write"
      disabled={!detail.online?.() || detail.refreshing()} busy={detail.refreshing()} onPress={() => detail.refresh(true)} /></If>,
    status: () => {
      const target = running()?.merge;
      if (target) return t("pr.confirmTarget", { method: mergeLabel[target.method](), sha: target.head.slice(0, 8), base: target.base });
      if (armed("merge", "primary")) return t("pr.confirmTarget", {
        method: mergeLabel[method() ?? "merge"](), sha: detail.expectedHeadSha()?.slice(0, 8) ?? "", base: panel()?.baseBranch ?? "",
      });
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
    writeMenu: () => <If when={allowed() && panel()?.state === "open"}>
      <MenuSeparator />
      <If when={permissions()?.canEditMaintainers}>
        <MenuItem label={t("review.maintainerEdits")} checkable checked={permissions()?.maintainerCanModify === true}
          disabled={!writable()} onSelect={() => void write((target, head) =>
            pullRequestUpdate(target, head, { maintainerCanModify: permissions()?.maintainerCanModify !== true }))} />
      </If>
      <If when={canChangeState() && primary() !== "ready"}>
        <If when={panel()?.isDraft} else={actionItem("draft")}>{actionItem("ready")}</If>
      </If>
      <If when={primary() !== "enableAutoMerge" && panel()?.permissions?.canEnableAutoMerge && !panel()?.isDraft && !panel()?.inMergeQueue && !panel()?.permissions?.autoMergeEnabled}>
        {actionItem("enableAutoMerge")}
      </If>
      <If when={panel()?.permissions?.autoMergeEnabled && primary() === "merge"}>{actionItem("disableAutoMerge")}</If>
    </If>,
    closingMenu: () => <If when={permission() && (canChangeState() || permissions()?.canDeleteBranch)}>
      <MenuSeparator />
      <If when={canChangeState() && panel()?.state === "open"}>{actionItem("close", true)}</If>
      <If when={canChangeState() && panel()?.state === "closed"}>{actionItem("reopen")}</If>
      <If when={permissions()?.canDeleteBranch}>
        <MenuItem compact label={t("review.deleteBranch")} description={panel()?.headBranch} icon="trash" destructive disabled={!writable() || busy()} testID="pr-action-deleteBranch"
          onSelect={() => void deleteBranch()} />
      </If>
    </If>,
    metadata: () => <If when={permissions()}>
      {(value) => <>
        <ReviewPicker label={t("review.reviewers")} values={metadata("reviewers")} aligned empty={t("forge.noReviewers")}
          previous={[...reviewsByAuthor().values()].map(({ login }) => login)}
          detail={(login) => {
            const review = reviewsByAuthor().get(login.toLowerCase());
            return review ? reviewStatus(review.state) : t("pr.pending");
          }} testID="pr-reviewers"
          allowed={writable() && value().canRequestReviewers} load={async (query) => {
            const reply = await loadPullRequestReviewerCandidates(options.target(), query);
            return { error: reply.error, values: reply.value?.people.map((person) => ({ value: person.login })) ?? [] };
          }} save={(values, before) => optimistic({ kind: "reviewers", values },
            () => changes(values, before, (target, head, reviewers, requested) => pullRequestRequestReviewers(target, head, { reviewers, requested })))} />
        <ReviewPicker label={t("issue.labels")} values={metadata("labels")} colors={value().labelColors} aligned testID="pr-labels"
          allowed={writable() && value().canLabel} load={async (query) => {
            const reply = await loadPullRequestLabelCandidates(options.target(), query);
            return { error: reply.error, values: reply.value?.labels.map(labelCandidate) ?? [] };
          }} save={(values, before) => optimistic({ kind: "labels", values },
            () => changes(values, before, (target, head, labels, applied) => pullRequestSetLabels(target, head, { labels, applied })))} />
      </>}
    </If>,
    composer: () => <If when={allowed()}>
      <ReviewComposer open={open()} onOpen={openComposer} mode={mode()} onMode={mode.set} verdict={verdict()} onVerdict={verdict.set}
        scope={options.scope()} head={detail.expectedHeadSha()} canReview={canApprove()} canWrite={writable()}
        changeState={commentState()} offline={!detail.online?.()}
        busy={sendReview.busy() || sendComment.busy()} submit={() => mode() === "comment" ? void sendComment() : void sendReview(verdict())}
        submitState={(state) => void sendComment(state)} />
    </If>,
  };
}

export type PullRequestReview = ReturnType<typeof usePullRequestReview>;

function ReviewComposer(props: {
  open: boolean; onOpen: (open: boolean) => void; mode: Mode; onMode: (mode: Mode) => void;
  verdict: Verdict; onVerdict: (verdict: Verdict) => void; scope: string; head: string | null;
  canReview: boolean; canWrite: boolean; offline: boolean; changeState?: "open" | "closed"; busy: boolean;
  submit: () => void; submitState: (state: "open" | "closed") => void;
}) {
  const draft = () => reviewDraft(props.scope);
  const stale = () => draft().lines.some((line) => line.head !== props.head);
  const blocked = () => !props.canWrite || props.busy || (props.mode === "comment" ? !draft().comment.trim()
    : stale() || (props.verdict !== "comment" && !props.canReview)
      || (props.verdict !== "approve" && !draft().summary.trim() && !draft().lines.length));
  const submit = () => { if (!blocked()) props.submit(); };
  const submitLabel = () => {
    if (props.mode === "comment") return props.busy ? t("forge.posting") : t("review.comment");
    return props.busy ? t("forge.submittingReview") : t("review.submitReview");
  };
  const content = () =>
    <If when={props.open}>
      <View class="gap-2 px-3 py-2" testID="pr-review-popover">
        <View class="flex-row items-center justify-between gap-1">
        <Segmented<Mode> label={t("review.mode")} value={props.mode} onChange={props.onMode}
          options={[{ value: "comment", label: t("review.comment") }, { value: "review", label: t("review.modeReview"), testID: "pr-review-mode" }]} />
          <IconButton size={24} icon="close" label={t("common.close")} disabled={props.busy}
            testID="pr-close-composer" onPress={() => props.onOpen(false)} />
        </View>
        <ReviewInput label={props.mode === "comment" ? t("review.leaveComment") : t("review.summary")}
          value={props.mode === "comment" ? draft().comment : draft().summary} testID="pr-review-input"
          disabled={props.busy} submit={submit} onEdit={(body) => {
            updateReviewDraft(props.scope, (value) => props.mode === "comment" ? { ...value, comment: body } : { ...value, summary: body });
          }} />
        <If when={props.mode === "review"}>
          <Segmented<Verdict> label={t("review.verdict")} value={props.verdict} onChange={props.onVerdict}
            options={(props.canReview ? verdicts : ["comment"] as const).map((value) => ({ value, label: verdictLabels[value]() }))} />
          <If when={stale()}><Txt tone="warning" size="small">{t("review.staleDraft")}</Txt></If>
          <Each of={draft().lines} key={(line) => line.id}>
            {(line) => <View class="flex-row items-center gap-2">
              <Txt grow shrink size="small" lines={2}>{[line().path + ":" + line().line, line().body].join(" · ")}</Txt>
              <Button label={t("review.removeDraft")} size="small" onPress={() => updateReviewDraft(props.scope,
                (value) => ({ ...value, lines: value.lines.filter(({ id }) => id !== line().id) }))} />
            </View>}
          </Each>
        </If>
        <View class="flex-row flex-wrap justify-end gap-1">
          <If when={props.mode === "comment" ? props.changeState : undefined}>
            {(state) => <Button size="small" label={state() === "closed" ? t("review.closeWithComment") : t("review.reopenWithComment")}
              disabled={blocked()} onPress={() => props.submitState(state())} />}
          </If>
          <Button size="small" variant="solid" label={submitLabel()} icon="chat"
            labels={[t("forge.posting"), t("review.comment"), t("forge.submittingReview"), t("review.submitReview")]}
            keys="mod+enter" testID="pr-review-submit" busy={props.busy} disabled={blocked()} onPress={submit} />
        </View>
      </View>
    </If>;
  const dockLabel = () => draft().lines.length ? tn("pr.pendingComments", draft().lines.length)
    : draft().comment.trim() || t("pr.commentOrReview");
  return <View class="shrink-0 border-t border-line-1" tooltip={props.offline ? <Tip label={t("refresh.offline")} /> : undefined}>
    <If when={props.open} else={<View class="h-[51px] flex-row items-center gap-2 px-3">
      <View class="h-8 min-w-0 flex-1 rounded-(--radius-row) border border-line-2 bg-raised">
        <Pressable shape="fill" label={dockLabel()} disabled={props.offline} testID="pr-review-compose" onPress={() => props.onOpen(true)}>
          <View class="min-w-0 flex-1 flex-row items-center gap-1.5 px-2">
            <Icon name="chat" size={14} tone="3" />
            <Txt size="small" lines={1} shrink tone="3">{dockLabel()}</Txt>
          </View>
        </Pressable>
      </View>
      <If when={draft().lines.length}>
        <Button label={t("review.finishReview")} variant="solid" disabled={props.offline}
          testID="pr-finish-review" onPress={() => props.onOpen(true)} />
      </If>
    </View>}>
      {content()}
    </If>
  </View>;
}

export function ReviewHandoff(props: { handoff?: Handoff; canRepair: boolean; onRepair: () => void }) {
  return <If when={props.handoff}>
    <SubMenu label={t("pr.askInChat")} testID="pr-ask-in-chat">
      <MenuItem label={t("pr.askQuestion")} testID="pr-add-to-chat" onSelect={() => props.handoff?.("")} />
      <MenuItem label={t("pr.explain")} onSelect={() => props.handoff?.(t("pr.explainPrompt"))} />
      <MenuItem label={t("pr.fixFindings")} testID="pr-fix-findings" disabled={!props.canRepair} onSelect={props.onRepair} />
    </SubMenu>
  </If>;
}
