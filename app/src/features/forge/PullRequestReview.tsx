import { computed, signal, View, type Signal, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { progressiveResource } from "../../lib/snapshot";
import { task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { repairPullRequest, type Repair } from "./handoff";
import { askConfirm } from "../../shared/confirm";
import { loadPullRequestActivity, loadPullRequestLabelCandidates, loadPullRequestReviewerCandidates, pullRequestComment,
  pullRequestRequestReviewers, pullRequestRunAction, pullRequestSetLabels, pullRequestSetReaction,
  pullRequestSubmitReview, pullRequestUpdate } from "../../store/forge";
import type { ForgeTargetView, PullRequestActivityView, PullRequestMergeMethod, PullRequestPanelView, ReviewWriteResult,
  RunActionView, SubmitReviewView } from "../../store/types";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { Popover } from "../../ui/Popover";
import { Segmented } from "../../ui/Segmented";
import { Sheet } from "../../ui/Sheet";
import { isNarrow } from "../../ui/layout";
import { Txt } from "../../ui/Txt";
import { reviewConfirmation } from "./confirmation";
import type { PullRequestDetailState } from "./PullRequestDetail";
import { chooseReviewMergeMethod, mergeLabel, reviewMergeMethod } from "./PullRequestActions";
import { labelCandidate, ReviewInput, ReviewPicker } from "./ReviewFields";
import { setRowOverride } from "./listState";
import { reviewDraft, updateReviewDraft } from "./reviewDrafts";
import { forgeWritable, reviewWrite } from "./writes";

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
const primaryBadges = { auto: () => t("review.autoOn"), merged: () => t("pr.merged"), closed: () => t("pr.closed") };
const primaryTestIDs = { merge: "pr-merge", ready: "pr-mark-ready", enableAutoMerge: "pr-enable-auto" } as const;
const confirmLabels: Partial<Record<Confirm, () => string>> = {
  merge: () => t("pr.confirmMerge"), enableAutoMerge: () => t("review.confirmAuto"),
  close: () => t("review.confirmClose"),
  approve: () => t("review.confirmApprove"),
};

export function reviewPrimary(panel: PullRequestPanelView, canMerge: boolean) {
  if (panel.state === "merged" || panel.state === "closed") return panel.state;
  if (panel.mergeability === "conflicting" || panel.focus === "conflicts") return "resolve";
  if (panel.isDraft) return panel.canMarkReady ? "ready" : null;
  if (panel.permissions?.autoMergeEnabled || panel.inMergeQueue) return "auto";
  if (canMerge && panel.checksState && panel.checksState !== "passing" && panel.permissions?.canEnableAutoMerge) return "enableAutoMerge";
  return canMerge ? "merge" : null;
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
  const replies = new Map<string, Signal<string | null>>();
  const replyFor = (id: string) => {
    const key = JSON.stringify([options.scope(), id]);
    const existing = replies.get(key);
    if (existing) return existing;
    const reply = signal<string | null>(null);
    replies.set(key, reply);
    return reply;
  };
  type Activity = { scope: string; head: ReturnType<typeof detail.expectedHeadSha>; value: PullRequestActivityView };
  const activity = progressiveResource<Activity>(options.activityKey, async (key, info, show) => {
    const target = options.target();
    const scope = options.scope();
    const head = detail.expectedHeadSha();
    const progress = (value: PullRequestActivityView) => show({ scope, head, value });
    const value = await loadPullRequestActivity(target, info.signal, info.refetching ? undefined : JSON.stringify([target, key]), progress);
    if (!value) throw new Error("Review activity unavailable");
    return { scope, head, value };
  });
  const activityValue = () => {
    const loaded = activity();
    return loaded?.scope === options.scope() && loaded.head === detail.expectedHeadSha() ? loaded.value : undefined;
  };
  const writing = signal(false);
  const actionPending = signal<Action | null>(null);
  const feedback = signal<"sending" | "refreshing" | "failed" | "rejected" | "unverified" | "confirmed" | null>(null);
  const canRepair = () => Boolean(options.handoff && panel()?.headSha && !detail.headChanged() && !detail.refreshing());
  const repair = (intent: Repair) => {
    const value = panel();
    if (value && canRepair()) repairPullRequest(options.target(), options.url(), value, intent);
  };
  watch(() => [activity.loading(), activity.error(), activity(), feedback()] as const, ([loading, error, result, state]) => {
    if (state === "refreshing" && !loading && (result || error)) feedback.set(error ? "failed" : "confirmed");
  });
  const permission = () => Boolean(permissions() && forgeWritable(options.target().envId) && options.allow());
  const writable = () => permission() && !writing() && !actionPending() && !detail.refreshing() && !detail.headChanged() && Boolean(detail.expectedHeadSha());
  const write = async (run: (target: ForgeTargetView, head: string) => Promise<ReviewWriteResult>, refresh = true) => {
    const target = options.target();
    const head = detail.expectedHeadSha();
    if (!head || !writable()) return false;
    writing.set(true);
    if (refresh) feedback.set("sending");
    try {
      const ok = await reviewWrite(() => run(target, head), detail.rejectHead);
      if (refresh) {
        if (ok) {
          detail.refresh();
          options.onChanged?.();
          feedback.set("refreshing");
        } else feedback.set(detail.headChanged() ? null : "rejected");
      }
      return ok;
    } finally {
      writing.set(false);
    }
  };
  const methods = () => panel()?.mergeMethods ?? [];
  const method = () => reviewMergeMethod(options.target(), methods());
  const menuMethods = () => <Each of={methods()} key={(value) => value}>
    {(value) => <MenuItem label={mergeLabel[value()]()} checked={method() === value()} checkable onSelect={() => {
      chooseReviewMergeMethod(options.target(), value());
    }} />}
  </Each>;
  const verifyTimer = pending();
  const verifyUntil = signal(0);
  const mutate = task(async (action: Action, mergeMethod?: PullRequestMergeMethod) => {
    const target = options.target();
    const head = detail.expectedHeadSha();
    if (!writable() || !head) return;
    actionPending.set(action);
    const ok = await reviewWrite(() => pullRequestRunAction(target, head, { action, mergeMethod }), detail.rejectHead);
    if (!ok) {
      actionPending.set(null);
      if (!detail.headChanged()) feedback.set("rejected");
      return;
    }
    detail.refresh();
    verifyUntil.set(Date.now() + 15_000);
  });
  watch(() => [actionPending(), panel(), detail.refreshing(), verifyUntil()] as const, ([action, current, loading, until]) => {
    if (!action || !until || loading) return;
    if (current && confirmed[action](current)) {
      if (action !== "merge" || current.state === "merged") setRowOverride(options.url(), action);
      actionPending.set(null);
      verifyUntil.set(0);
      options.onChanged?.();
    } else if (Date.now() >= until || detail.headChanged()) {
      actionPending.set(null);
      verifyUntil.set(0);
      feedback.set("unverified");
    } else verifyTimer.after(1500, detail.refresh);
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
  const canMerge = () => methods().length > 0 && options.useStackMerge?.() !== true;
  const primary = () => {
    const current = panel();
    return current ? reviewPrimary(current, canMerge()) : null;
  };
  const primaryValues = (): NonNullable<ReturnType<typeof reviewPrimary>>[] => {
    const value = primary();
    return value ? [value] : [];
  };
  const reviewStarted = () => Boolean(draft().summary.trim() || draft().lines.length);
  const openReview = () => { mode.set("review"); open.set(true); };
  const openComposer = (value: boolean) => {
    if (value) mode.set(reviewStarted() ? "review" : "comment");
    open.set(value);
  };
  const confirm = reviewConfirmation<{ action: Confirm; control: "primary" | "menu" }>(computed(() =>
    writable() ? JSON.stringify([options.scope(), detail.expectedHeadSha(), method(), panel()?.state, panel()?.isDraft]) : null));
  const armed = (action: Confirm, control: "primary" | "menu") =>
    confirm.value()?.action === action && confirm.value()?.control === control;
  const trigger = (action: Confirm, control: "primary" | "menu", run: () => void) => {
    if (!writable()) return;
    if (!confirmLabels[action] || armed(action, control)) {
      confirm.clear();
      run();
    } else confirm.arm({ action, control }, control === "primary");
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
  const confirmPress = (action: Confirm, run: () => void, build: (press: () => void) => JSX.Element) =>
    <View onTouchStart={(event) => { if (armed(action, "primary")) event.stopPropagation(); }}>
      {build(() => trigger(action, "primary", run))}
    </View>;

  const primaryControl = (value: NonNullable<ReturnType<typeof primary>>) => {
    if (value === "merged" || value === "closed" || value === "auto") {
      return <Txt size="small" weight="medium" tone={value === "merged" ? "merged" : "3"}>
        {primaryBadges[value]()}
      </Txt>;
    }
    if (value === "resolve") return <Button label={t("pr.resolveConflicts")} variant="outline" testID="pr-fix"
      disabled={!canRepair()} onPress={() => repair("resolve")} />;
    const action = value;
    const label = () => {
      if (actionPending() === action) return busyLabel[action]();
      const chosen = method();
      if (armed(action, "primary")) return confirmLabels[action]?.() ?? actionLabels[action]();
      return action === "merge" && chosen ? mergeLabel[chosen]() : actionLabels[action]();
    };
    return <View class="flex-row items-center gap-0.5">
      {confirmPress(action, () => void mutate(action, action === "ready" ? undefined : method() ?? undefined), (press) =>
        <Button variant="solid" icon={action === "ready" ? "check" : "merged"} label={label()} disabled={!writable() || busy()} busy={actionPending() === action}
          testID={primaryTestIDs[action]} onPress={press} />)}
      <If when={armed("merge", "primary")}>
        <Txt size="small" tone="2" lines={2} shrink testID="pr-merge-target">
          {t("pr.confirmTarget", { method: method() ? mergeLabel[method() ?? "merge"]() : t("pr.merge"), sha: detail.expectedHeadSha()?.slice(0, 8) ?? "", base: panel()?.baseBranch ?? "" })}
        </Txt>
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
      return added.length ? apply(target, head, added, true) : {};
    }).then((ok) => {
      if (!ok) detail.refresh();
      return ok;
    });

  return {
    draft, replyFor, activity, activityValue, activityKey: options.activityKey, hasReviewData: () => Boolean(permissions()), permission, writable, write,
    get handoff() { return options.handoff; }, target: options.target, scope: options.scope, url: options.url,
    update: (change: Parameters<typeof pullRequestUpdate>[2]) => write((target, head) => pullRequestUpdate(target, head, change)),
    react: (change: Parameters<typeof pullRequestSetReaction>[2]) => write((target, head) => pullRequestSetReaction(target, head, change)),
    menuClosed: () => { if (confirm.value()?.control === "menu") confirm.clear(); },
    repair, canRepair,
    primary: () => <If when={actionPending()} else={
      <Each of={primaryValues()} key={(action) => action}>
        {(action) => primaryControl(action())}
      </Each>
    }>{(action) => <View class="min-w-0 flex-row items-center gap-1">
      <Button variant="solid" disabled busy icon="check" label={busyLabel[action()]()} testID="pr-action-busy" />
      <If when={action() === "merge"}>
        <Txt size="small" shrink>{t("pr.confirmTarget", { method: mergeLabel[method() ?? "merge"](), sha: detail.expectedHeadSha()?.slice(0, 8) ?? "", base: panel()?.baseBranch ?? "" })}</Txt>
      </If>
    </View>}</If>,
    feedback: () => <If when={feedback() || activity.error()}>
      <View class="flex-row items-center gap-1 px-4" testID="pr-write-feedback">
        <If when={feedback() === "failed" || activity.error()} else={
          <If when={feedback() === "rejected" || feedback() === "unverified"} else={
            <Txt size="small" tone="3">{feedback() === "confirmed" ? t("review.saved") : t("review.saving")}</Txt>
          }>
            <Txt size="small" tone="warning">{feedback() === "unverified" ? t("pr.verifyOutcome") : t("review.retryWrite")}</Txt>
          </If>
        }>
          <Txt size="small" tone="warning">{t("review.refreshFailed")}</Txt>
          <Button label={t("forge.retry")} size="small" disabled={activity.loading()} onPress={() => {
            activity.refetch();
            feedback.set("refreshing");
          }} />
        </If>
      </View>
    </If>,
    approve: () => <If when={canApprove()}>
      <If when={reviewStarted()} else={
        <If when={approved()} else={confirmPress("approve", () => void sendReview("approve", true), (press) =>
          <Button label={armed("approve", "primary") ? t("review.confirmApprove") : t("review.approve")}
            variant={primary() === "merge" ? "outline" : "solid"} disabled={!writable() || busy()} testID="pr-approve" onPress={press} />)}>
          <Txt size="small" tone="success" testID="pr-you-approved">{t("review.youApproved")}</Txt>
        </If>
      }>
        <Button label={t("review.finishReview")} variant={primary() === "merge" ? "outline" : "solid"} onPress={openReview}
          trailing={<If when={draft().lines.length}><Txt tabular size="small">{draft().lines.length}</Txt></If>}
          testID="pr-finish-review" />
      </If>
    </If>,
    writeMenu: () => <If when={permission() && panel()?.state === "open"}>
      <MenuSeparator />
      <If when={permissions()?.canEditMaintainers}>
        <MenuItem label={t("review.maintainerEdits")} checkable checked={permissions()?.maintainerCanModify === true}
          disabled={!writable()} onSelect={() => void write((target, head) =>
            pullRequestUpdate(target, head, { maintainerCanModify: permissions()?.maintainerCanModify !== true }))} />
      </If>
      <If when={canChangeState() && primary() !== "ready"}>
        <If when={panel()?.isDraft} else={actionItem("draft")}>{actionItem("ready")}</If>
      </If>
      <If when={!panel()?.inMergeQueue && canMerge() && (primary() === "enableAutoMerge" || primary() === "auto")}>{actionItem("merge")}</If>
      <If when={canMerge() && permissions()?.autoMergeEnabled} else={
        <If when={primary() !== "enableAutoMerge" && primary() !== "resolve" && !panel()?.isDraft && canMerge() && permissions()?.canEnableAutoMerge}>
          {actionItem("enableAutoMerge")}
        </If>
      }>{actionItem("disableAutoMerge")}</If>
      <If when={!panel()?.inMergeQueue && !panel()?.isDraft && primary() !== "resolve" && canMerge() && methods().length > 1}>
        <MenuNote text={t("pr.mergeMethod")} />{menuMethods()}
      </If>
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
        <ReviewPicker label={t("review.reviewers")} values={value().reviewers} icon="agent" empty={t("forge.noReviewers")} loading={t("forge.loadingPeople")} testID="pr-reviewers"
          allowed={writable() && value().canRequestReviewers} load={async (query) => {
            const reply = await loadPullRequestReviewerCandidates(options.target(), query);
            return { error: reply.error, values: reply.value?.people.map((person) => ({ value: person.login })) ?? [] };
          }} save={(values, before) => changes(values, before, (target, head, reviewers, requested) =>
            pullRequestRequestReviewers(target, head, { reviewers, requested }))} />
        <ReviewPicker label={t("issue.labels")} values={value().labels} colors={value().labelColors} icon="pin" testID="pr-labels"
          allowed={writable() && value().canLabel} load={async (query) => {
            const reply = await loadPullRequestLabelCandidates(options.target(), query);
            return { error: reply.error, values: reply.value?.labels.map(labelCandidate) ?? [] };
          }} save={(values, before) => changes(values, before, (target, head, labels, applied) =>
            pullRequestSetLabels(target, head, { labels, applied }))} />
      </>}
    </If>,
    composer: () => <If when={permission()}>
      <ReviewComposer open={open()} onOpen={openComposer} mode={mode()} onMode={mode.set} verdict={verdict()} onVerdict={verdict.set}
        scope={options.scope()} head={detail.expectedHeadSha()} canReview={canApprove()} canWrite={writable()}
        changeState={commentState()}
        busy={busy()} submit={() => mode() === "comment" ? void sendComment() : void sendReview(verdict())}
        submitState={(state) => void sendComment(state)} />
    </If>,
  };
}

export type PullRequestReview = ReturnType<typeof usePullRequestReview>;

function ReviewComposer(props: {
  open: boolean; onOpen: (open: boolean) => void; mode: Mode; onMode: (mode: Mode) => void;
  verdict: Verdict; onVerdict: (verdict: Verdict) => void; scope: string; head: string | null;
  canReview: boolean; canWrite: boolean; changeState?: "open" | "closed"; busy: boolean;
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
  const trigger = (onPress?: () => void) =>
    <Button label={t("review.modeReview")} accessibilityLabel={draft().lines.length ? t("review.button", { count: draft().lines.length }) : t("review.modeReview")}
      icon="chat" variant="solid" testID="pr-review-compose" onPress={onPress} trailing={
        <If when={draft().lines.length}><Txt tabular size="small" tone="on-ink">{draft().lines.length}</Txt></If>
      } />;
  const content = () =>
    <If when={props.open}>
      <View class="max-w-full gap-2 p-3" classList={{ "w-[290px]": !isNarrow() }} testID="pr-review-popover">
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
          <Button size="small" variant="solid" label={submitLabel()}
            icon={props.busy ? "chat" : undefined}
            keys="mod+enter" testID="pr-review-submit" busy={props.busy} disabled={blocked()} onPress={submit} />
        </View>
      </View>
    </If>;
  return <View class="shrink-0 flex-row justify-end px-4 pb-3 pt-1">
    <If when={isNarrow()} else={
      <Popover open={props.open} onOpenChange={props.onOpen} placement="top" align="end" trigger={trigger()}>
        {content()}
      </Popover>
    }>
      {trigger(() => props.onOpen(true))}
      <Sheet open={props.open} label={t("review.modeReview")} onOpenChange={props.onOpen}>
        {content()}
      </Sheet>
    </If>
  </View>;
}

export function ReviewHandoff(props: { handoff?: Handoff; inThread?: boolean; canRepair: boolean; onRepair: () => void }) {
  return <>
    <MenuSeparator />
    <MenuItem compact label={t("pr.askQuestion")} description={props.inThread ? t("forge.askInThread") : t("forge.askInNewThread")} icon="chat" testID="pr-add-to-chat" disabled={!props.handoff} onSelect={() => props.handoff?.("")} />
    <MenuItem compact label={t("pr.explain")} description={t("forge.explainInThread")} icon="chat" disabled={!props.handoff} onSelect={() => props.handoff?.(t("pr.explainPrompt"))} />
    <MenuItem compact label={t("pr.fixFindings")} description={t("forge.fixInThreadDetail")} icon="tool" testID="pr-fix-findings" disabled={!props.canRepair} onSelect={props.onRepair} />
  </>;
}
