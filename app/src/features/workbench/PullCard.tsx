import { cleanup, computed, openUrl, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { storageSize, tn } from "../../i18n/format";
import { noteInput } from "../../lib/input";
import { task, watch } from "../../lib/reactive";
import { DiffCounts } from "../../shared/DiffCounts";
import { openPullRequest } from "../../shared/panes";
import { isDone } from "../../store/session";
import { pullRequestSubmitReview } from "../../store/forge";
import type { PullRequestChecksState, PullRequestMergeMethod, PullRequestView, SubmitReviewView, ThreadView } from "../../store/types";
import { Avatar } from "../../ui/Avatar";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { ChoiceItem, MenuHeader, MenuItem, MenuSeparator } from "../../ui/Menu";
import { FoldSwap, Swap } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { Skeleton, SkeletonBar, SkeletonIcon } from "../../ui/Skeleton";
import { SplitRow, type SplitCancel } from "../../ui/SplitRow";
import type { Tone } from "../../ui/styles";
import { errorStatus, StatusLine } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { claimReviewCancel, reviewConfirmation } from "../forge/confirmation";
import { failingCheck } from "../forge/handoff";
import { LinkMenu, pullThing } from "../forge/LinkItems";
import { automaticText, deleteMergedBranch, mergeLabel, mergeStopLabel, waitLabel, writeLabel } from "../forge/PullRequestActions";
import { CheckMark, checksHeadline, checksState, skippedChecks, sortedChecks } from "../forge/PullRequestContent";
import { awaitsChecks, usePanelPolling } from "../forge/pullRequestReads";
import { ReviewInput } from "../forge/ReviewFields";
import { reviewDraft, submitReviewDraft, updateReviewDraft } from "../forge/reviewDrafts";
import { pullRequestUrl } from "../forge/targets";
import { runReviewWrite } from "../forge/writes";
import { markDoneWithUndo } from "../shell/done";
import { checkLooks } from "../sidebar/LinkLines";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { SummaryDivider, SummaryIcon, SummaryItem, SummaryLine } from "./DetailsParts";
import { openStackLayer } from "./PullRequestStack";
import { createPullCleanup } from "./pullCleanup";
import { openPullRequestAt, pullRequestKey } from "./pullRequestStatus";
import { pullStep, type PullAction, type PullStep } from "./pullStep";

type Props = { thread: ThreadView; pr: PullRequestView };
type Verdict = SubmitReviewView["verdict"];

type Gate = {
  id: string;
  lead: JSX.Element;
  face: string;
  label: string;
  tone?: Tone;
  note?: string;
  unread?: boolean;
  action?: { label: string; labels?: string[]; testID: string; busy?: boolean; disabled?: boolean; press: () => void };
};

const methodHint: Record<PullRequestMergeMethod, () => string> = {
  merge: () => t("pull.method.merge"),
  squash: () => t("pull.method.squash"),
  rebase: () => t("pull.method.rebase"),
  fastForward: () => t("pull.method.fastForward"),
};

const mark = (icon: IconName, tone: Tone) => ({ lead: <Icon name={icon} size={16} tone={tone} />, face: `${icon}:${tone}` });
const face = (name: string) => ({ lead: <Avatar size={16} name={name} />, face: name });
const unread = (id: string): Gate => ({ id, lead: <SkeletonIcon />, face: "unread", label: "", unread: true });

function GateRow(props: { gate: Gate; read: unknown }) {
  return (
    <SummaryLine testID={`pull-gate-${props.gate.id}`}>
      <SummaryIcon><Swap value={props.gate.face} identity={props.read}>{props.gate.lead}</Swap></SummaryIcon>
      <If when={!props.gate.unread} else={<Skeleton testID="pull-gate-loading"><SkeletonBar class="h-2 w-28" fill="soft" /></Skeleton>}>
        <FoldSwap value={props.gate.label} identity={props.read} class="min-w-0 flex-1 flex-row items-center gap-2">
          <Txt lines={1} shrink tone={props.gate.tone ?? "1"}>{props.gate.label}</Txt>
          <If when={props.gate.note}>{(note) => <Txt size="small" tone="3" lines={1} shrink tabular>{note()}</Txt>}</If>
        </FoldSwap>
      </If>
      <If when={props.gate.action}>
        {(action) => (
          <View class="-mr-2 shrink-0">
            <Button size="small" label={action().label} labels={action().labels ?? []} busy={action().busy} disabled={action().disabled || action().busy}
              testID={action().testID} onPress={action().press} />
          </View>
        )}
      </If>
    </SummaryLine>
  );
}

function PullHead(props: Props & { step: PullStep }) {
  const shown = () => props.step.current();
  const title = () => shown().title || t("pr.number", { number: props.pr.number });
  const added = () => shown().additions;
  const removed = () => shown().deletions;
  const open = () => openPullRequest(props.thread, props.pr);
  const head = () => (
    <Pressable shape="row" label={title()} testID="details-pr-open" onPress={open}>
      <View class="gap-0.5 px-2 pb-1.5 pt-1">
        <View class="h-5 flex-row items-center gap-2">
          <SummaryIcon>
            <Swap value={`${pullRequestIcon(shown())}:${pullRequestTone(shown())}`} identity={props.pr.url}>
              <Icon name={pullRequestIcon(shown())} size={16} tone={pullRequestTone(shown())} />
            </Swap>
          </SummaryIcon>
          <Txt tone="3" tabular>{t("pr.number", { number: props.pr.number })}</Txt>
          <If when={props.step.mine() ? undefined : shown().author}>
            {(author) => <Txt size="small" tone="3" lines={1} shrink>{author()}</Txt>}
          </If>
          <View class="min-w-0 flex-1" />
          <View class="relative shrink-0 flex-row items-center justify-end">
            <View class="group-hover:opacity-0">
              <If when={typeof added() === "number" && typeof removed() === "number"}>
                <DiffCounts added={added() ?? 0} removed={removed() ?? 0} small />
              </If>
            </View>
            <View class="pointer-events-none absolute right-0 flex-row items-center gap-1 opacity-0 group-hover:opacity-100">
              <Txt size="small" tone="2">{t("pull.open")}</Txt>
              <Icon name="arrow-right" size={14} tone="2" />
            </View>
          </View>
        </View>
        <View class="pl-6"><Txt weight="semibold" lines={2}>{title()}</Txt></View>
      </View>
    </Pressable>
  );
  return <LinkMenu thing={pullThing(props.pr)} thread={props.thread} open={open} trigger={head()} />;
}

const SHOWN_FAILURES = 3;

function FailedChecks(props: Props & { step: PullStep }) {
  const failed = computed(() => props.step.closed() ? [] : sortedChecks(props.step.panel()?.checks ?? []).filter(failingCheck));
  const open = (url?: string | null) => {
    if (url && /^https?:\/\//i.test(url)) void openUrl(url);
    else openPullRequestAt(props.thread, props.pr, "checks");
  };
  const expected = () => !props.step.panel() && props.step.failing();
  return (
    <>
      <If when={expected()}>
        <View class="h-7 justify-center pl-8 pr-2"><SkeletonBar class="h-2 w-28" fill="soft" /></View>
      </If>
      <Each of={failed().slice(0, SHOWN_FAILURES)} key={(check) => check.runId ?? check.name}>
        {(check) => (
          <Pressable shape="row" label={t("pull.logOf", { check: check().name })} testID="pull-failed-check" onPress={() => open(check().url)}>
            <View class="h-7 min-w-0 flex-row items-center gap-2 pl-8 pr-2">
              <Txt size="small" tone="2" lines={1} grow middle>{check().name}</Txt>
              <Txt size="small" tone="3" hoverTone="1">{t("pull.log")}</Txt>
            </View>
          </Pressable>
        )}
      </Each>
      <If when={failed().length > SHOWN_FAILURES}>
        <Pressable shape="row" label={t("forge.checksFailed")} onPress={() => open()}>
          <View class="h-7 flex-row items-center pl-8 pr-2">
            <Txt size="small" tone="3" hoverTone="1">{t("tools.more", { count: failed().length - SHOWN_FAILURES })}</Txt>
          </View>
        </Pressable>
      </If>
    </>
  );
}

const checksText: Record<PullRequestChecksState, () => string> = {
  passing: () => t("forge.checksPassed"), failing: () => t("forge.checksFailed"), pending: () => t("forge.checksPending"),
};

function checksGate(step: PullStep): Gate {
  const panel = step.panel();
  if (!panel) {
    const state = step.current().checksState;
    if (state) return { id: "checks", ...mark(checkLooks[state].icon, checkLooks[state].tone), label: checksText[state]() };
    return step.problem() ? { id: "checks", ...mark("alert-circle", "warning"), label: t("pr.checksIncomplete") } : unread("checks");
  }
  const skipped = skippedChecks(panel.checks);
  if (!panel.checks.length) {
    return panel.checksComplete === true
      ? { id: "checks", ...mark("info", "3"), label: t("pr.noChecks") }
      : { id: "checks", ...mark("alert-circle", "warning"), label: t("pr.checksIncomplete") };
  }
  const state = checksState(panel.checks);
  return {
    id: "checks",
    lead: <CheckMark status={state} size={16} />,
    face: state,
    label: checksHeadline(panel.checks),
    note: skipped ? t("pr.skippedChecks", { count: skipped }) : undefined,
  };
}

const verdictText: Record<Verdict, () => string> = {
  approve: () => t("pull.sent.approve"), requestChanges: () => t("pull.sent.requestChanges"), comment: () => t("pull.sent.comment"),
};

function reviewGate(props: Props, step: PullStep, sent: Verdict | undefined): Gate | null {
  const current = step.current();
  const open = step.panel()?.unresolvedThreads ?? 0;
  const note = open ? tn("pull.unresolved", open) : undefined;
  if (sent) return { id: "review", ...(sent === "requestChanges" ? mark("alert-circle", "warning") : mark("check-circle", "success")), label: verdictText[sent]() };
  if (current.isDraft) return { id: "review", ...mark("pull-request", "3"), label: t("pull.draft") };
  if (current.reviewDecision === "changesRequested") return { id: "review", ...mark("alert-circle", "warning"), label: t("pr.changesRequested"), note };
  if (current.reviewDecision === "approved") return { id: "review", ...mark("check-circle", "success"), label: t("pr.approved"), note };
  const author = current.author ?? props.pr.repository;
  if (step.decisions.asked()) return { id: "review", ...face(author), label: t("pull.asksYou", { name: author }), note };
  const [first, ...others] = step.panel()?.permissions?.reviewers ?? [];
  if (first) return { id: "review", ...face(first), label: t("pull.waitsFor", { name: first }), note: others.length ? `+${others.length}` : note };
  if (current.reviewDecision === "reviewRequired") return { id: "review", ...mark("pending", "3"), label: t("pr.reviewRequired"), note };
  if (!step.panel()) return step.problem() ? null : unread("review");
  return { id: "review", ...mark("check-circle", "3"), label: t("pull.noReview"), note };
}

const troubled = (id: string, label: string, step: PullStep): Gate => ({
  id, ...mark("alert-circle", "warning"), label,
  action: step.online() ? { label: t("files.retry"), testID: "pull-retry", busy: step.loading(), press: step.reload } : undefined,
});

function branchGate(step: PullStep): Gate {
  const { decisions } = step;
  const panel = step.panel();
  const base = decisions.pin()?.base ?? step.current().baseBranch ?? "";
  const target = decisions.confirm.value() ?? decisions.action.target();
  if (target) {
    return { id: "branch", ...mark("merged", "3"), label: t("pull.into", { base }), note: `${methodHint[target.method]()} · ${target.head.slice(0, 7)}` };
  }
  const state = decisions.action.state();
  if (state && state !== "busy") {
    return { id: "branch", ...mark("alert-circle", state === "failed" ? "destructive" : "warning"), label: decisions.action.text() ?? "" };
  }
  const automatic = decisions.automatic();
  if (automatic) {
    return automatic.head
      ? { id: "branch", ...mark("merged", "3"), label: t("pull.only", { sha: automatic.head.slice(0, 7) }), note: t("pull.cancelsOnCommit") }
      : { id: "branch", ...mark("merged", "3"), label: t("pull.byHost") };
  }
  const reason = decisions.stopped();
  if (reason) {
    return {
      id: "branch", ...mark("alert-circle", "warning"), label: mergeStopLabel[reason](),
      action: { label: t("pull.dismiss"), testID: "pull-dismiss-stop", disabled: !decisions.enabled(), press: decisions.stopWaiting },
    };
  }
  const trouble = step.problem();
  if (trouble) return troubled("branch", trouble, step);
  if (step.current().focus === "conflicts") return { id: "branch", ...mark("alert-circle", "destructive"), label: t("pr.conflictsWith", { base }) };
  if (!panel) return { id: "branch", ...mark("branch", "3"), label: t("pull.base", { base }) };
  const behind = panel.behindBy ?? 0;
  if (panel.focus === "behind") return { id: "branch", ...mark("alert-circle", "warning"), label: tn("pull.behindBase", behind || 1, { base }) };
  if (panel.mergeability !== "mergeable") return { id: "branch", ...mark("branch", "3"), label: t("pr.checkingMerge") };
  const commits = panel.commitCount ? tn("pull.commits", panel.commitCount) : undefined;
  return {
    id: "branch", ...mark("check-circle", "success"), label: t("pull.clean", { base }),
    note: behind ? tn("pull.behind", behind) : commits,
  };
}

function useCleanup(props: Props, step: PullStep) {
  const tidy = createPullCleanup(props, step);
  const remote = (): Gate => {
    if (tidy.deleted()) return { id: "remote", ...mark("check-circle", "3"), label: t("pull.branchDeleted") };
    if (tidy.branchLeft()) return {
      id: "remote", ...mark("branch", "3"), label: t("pull.branchLeft"),
      action: { label: t("pull.delete"), testID: "pull-delete-branch", busy: tidy.deleteBranch.busy(), press: () => void tidy.deleteBranch() },
    };
    const trouble = step.problem();
    if (trouble) return troubled("remote", trouble, step);
    return step.panel()?.state === "merged"
      ? { id: "remote", ...mark("check-circle", "3"), label: t("pull.branchGone") }
      : { id: "remote", ...mark("branch", "3"), label: t("pull.branch") };
  };
  const gates = (): Gate[] => {
    const base = step.current().baseBranch ?? "";
    const list: Gate[] = [{ id: "merged", ...mark("check-circle", "success"), label: t("pull.merged", { base }) }];
    if (step.writable()) list.push(remote());
    const refused = tidy.refused();
    if (tidy.worktreeLeft()) list.push({
      id: "worktree", ...mark(refused ? "alert-circle" : "worktree", refused ? "warning" : "3"), label: refused ?? t("pull.worktree"),
      action: { label: refused ? t("files.retry") : t("pull.cleanUp"), labels: [t("files.retry"), t("pull.cleanUp")], testID: "pull-clean-worktree", busy: tidy.cleanWorktree.busy(), press: () => void tidy.cleanWorktree() },
    });
    else if (props.thread.worktreePath && (props.thread.worktreeRemoved || tidy.recovered() !== null)) {
      list.push({ id: "worktree", ...mark("check-circle", "3"), label: t("pull.worktreeGone"),
        note: tidy.recovered() ? t("pull.recovered", { size: storageSize(tidy.recovered() ?? 0) }) : undefined });
    }
    return list;
  };
  return { gates };
}

function useVerdict(props: Props, step: PullStep) {
  const scope = () => pullRequestKey(props.thread, props.pr);
  const sent = signal<{ head: string; verdict: Verdict } | null>(null);
  const composing = signal<Exclude<Verdict, "approve"> | null>(null);
  const failure = signal<string | null>(null);
  watch(() => composing() !== null, (open) => { if (open) return claimReviewCancel(() => composing.set(null)); });
  const confirm = reviewConfirmation<"approve">(computed(() => JSON.stringify([scope(), step.panel()?.headSha])), true);
  const send = task(async (verdict: Verdict) => {
    const head = step.panel()?.headSha;
    if (!head) return;
    failure.set(null);
    const target = { ...props.pr, envId: props.thread.envId, projectId: props.thread.projectId };
    const posted = await submitReviewDraft(scope(), head, verdict, verdict === "approve", async (change) => {
      const result = await runReviewWrite(() => pullRequestSubmitReview(target, head, change), target);
      if (result.kind === "rejected") failure.set(result.message);
      else if (result.kind !== "ok") failure.set(result.kind === "changed" ? t("pr.headChanged") : t("pr.resultUnknown"));
      return result.kind === "ok";
    });
    if (!posted) return;
    sent.set({ head, verdict });
    composing.set(null);
    step.reload();
  });
  const offered = () => step.panel()?.permissions?.canApprove === true && !step.mine() && step.writable();
  return {
    sent: () => sent()?.head === step.panel()?.headSha ? sent()?.verdict : undefined,
    composing, failure, confirm, send, offered, scope,
    text: () => reviewDraft(scope()).summary,
    edit: (summary: string) => updateReviewDraft(scope(), (draft) => ({ ...draft, summary })),
  };
}

type Review = ReturnType<typeof useVerdict>;

export function MethodItems(props: { step: PullStep }) {
  const { decisions } = props.step;
  return (
    <If when={decisions.methods().length > 1}>
      <MenuHeader label={t("pr.mergeMethod")} />
      <Each of={decisions.methods()} key={(method) => method}>
        {(method) => (
          <ChoiceItem label={mergeLabel[method()]()} checked={decisions.selected() === method()} testID={`pull-method-${method()}`}
            trailing={<Txt size="small" tone="3">{methodHint[method()]()}</Txt>} onSelect={() => decisions.chooseMethod(method())} />
        )}
      </Each>
    </If>
  );
}

function DeleteItem(props: { step: PullStep; ruled: boolean }) {
  return (
    <If when={props.step.decisions.offersDelete()}>
      <If when={props.ruled}><MenuSeparator /></If>
      <ChoiceItem label={t("pull.deleteAfter")} many checked={deleteMergedBranch()} testID="pull-delete-after"
        onSelect={() => deleteMergedBranch.update((value) => !value)} />
    </If>
  );
}

function MergeNow(props: { step: PullStep }) {
  const { decisions } = props.step;
  return (
    <If when={decisions.canMerge()}>
      <MenuItem icon="merged" label={t("pull.mergeNow")} testID="pull-merge-now" disabled={!decisions.mergeTarget()} onSelect={decisions.merge} />
    </If>
  );
}

function ReviewItems(props: { review: Review }) {
  const { review } = props;
  return (
    <>
      <MenuItem icon="check-circle" label={t("pull.approve")} testID="pull-approve" onSelect={() => review.confirm.arm("approve")} />
      <MenuItem icon="alert-circle" label={t("pull.requestChanges")} asks testID="pull-request-changes" onSelect={() => review.composing.set("requestChanges")} />
      <MenuItem icon="chat" label={t("pull.comment")} asks testID="pull-comment" onSelect={() => review.composing.set("comment")} />
    </>
  );
}

function PullMenu(props: Props & { step: PullStep; action: PullAction; review: Review }) {
  const { step } = props;
  const { decisions } = step;
  const merging = (now: boolean) => (
    <>
      <MethodItems step={step} />
      <If when={now ? decisions.canMerge() : decisions.canWait()}>
        <If when={decisions.methods().length > 1}><MenuSeparator /></If>
        <If when={now} else={<MenuItem icon="zap" label={waitLabel(step.panel())} testID="pull-merge-later" onSelect={decisions.wait} />}><MergeNow step={step} /></If>
      </If>
      <DeleteItem step={step} ruled={decisions.methods().length > 1 && !(now ? decisions.canMerge() : decisions.canWait())} />
      <If when={props.review.offered()}><MenuSeparator /><ReviewItems review={props.review} /></If>
    </>
  );
  const menus: Record<PullAction, () => JSX.Element> = {
    merge: () => merging(false),
    wait: () => merging(true),
    fix: () => (
      <>
        <MenuItem icon="refresh" label={t("pull.rerun")} testID="pull-rerun" onSelect={decisions.rerun} />
        <MenuItem icon="check-circle" label={t("pull.allChecks")} onSelect={() => openPullRequestAt(props.thread, props.pr, "checks")} />
        <MergeNow step={step} />
      </>
    ),
    address: () => <MenuItem icon="chat" label={t("pull.readComments")} onSelect={() => openPullRequestAt(props.thread, props.pr, "reviews")} />,
    resolve: () => <MenuItem icon="diff" label={t("git.action.reviewConflicts")} onSelect={() => openPullRequestAt(props.thread, props.pr, "changes")} />,
    update: () => (
      <>
        <ChoiceItem label={t("pull.updateMerge", { base: step.current().baseBranch ?? "" })} testID="pull-update-merge" onSelect={() => decisions.update("merge")} />
        <ChoiceItem label={t("pull.updateRebase", { base: step.current().baseBranch ?? "" })} testID="pull-update-rebase" onSelect={() => decisions.update("rebase")} />
      </>
    ),
    ready: () => undefined,
    review: () => <ReviewItems review={props.review} />,
  };
  return <>{menus[props.action]()}</>;
}

const solid = new Set<PullAction>(["merge", "review"]);

type Stage = "compose" | "approve" | "approving" | "busy" | "confirm" | "handed" | "merged" | "recheck" | "waiting" | "sent" | "act" | "blocked" | "none";

type Face = {
  label: string;
  testID: string;
  solid?: boolean;
  busy?: boolean;
  success?: boolean;
  steady?: boolean;
  disabled?: boolean;
  tooltip?: string;
  menu?: PullAction;
  cancel?: SplitCancel;
  press?: () => void;
};

function PullFooter(props: Props & { step: PullStep; review: Review }) {
  const { step, review } = props;
  const { decisions } = step;
  const merged = () => step.current().state === "merged";
  const done = () => isDone(props.thread);
  const action = () => step.kind() ?? step.guess();
  const cancel = (testID: string, onPress: () => void, disabled = false): SplitCancel => ({ label: t("common.cancel"), testID, disabled, onPress });
  const submit = () => {
    const verdict = review.composing();
    if (verdict && review.text().trim()) void review.send(verdict);
  };
  const verdictLabel = () => review.composing() === "comment" ? t("review.comment") : t("review.requestChanges");
  const stage = computed<Stage>(() => {
    if (review.composing()) return "compose";
    if (review.confirm.value()) return "approve";
    if (review.send.busy()) return "approving";
    if (decisions.action.busyKind()) return "busy";
    if (step.armed()) return "confirm";
    if (step.handed()) return "handed";
    if (merged()) return "merged";
    const state = decisions.action.state();
    if (state === "verify" || state === "changed" || state === "queued") return "recheck";
    if (decisions.automatic()) return "waiting";
    if (review.sent()) return "sent";
    if (action()) return "act";
    return step.current().state === "open" ? "blocked" : "none";
  });
  const act = (kind: PullAction): Face => ({
    label: step.label(kind), testID: `details-pr-${kind}`, solid: solid.has(kind), menu: kind === "ready" ? undefined : kind,
    disabled: step.kind() === null || step.disabled(kind), steady: step.kind() === null || decisions.refreshing(), press: () => step.press(kind),
  });
  const faces: Record<Stage, () => Face | undefined> = {
    compose: () => ({
      label: review.send.busy() ? t("forge.submittingReview") : verdictLabel(),
      testID: "pull-review-send", solid: true, busy: review.send.busy(), disabled: review.send.busy() || !review.text().trim(),
      cancel: cancel("pull-review-send-cancel", () => review.composing.set(null), review.send.busy()), press: submit,
    }),
    approve: () => ({
      label: t("pull.confirmApprove"), testID: "pull-approve-confirm", solid: true, steady: true, disabled: !review.confirm.settled(),
      cancel: cancel("pull-approve-confirm-cancel", review.confirm.clear), press: () => { review.confirm.clear(); void review.send("approve"); },
    }),
    approving: () => ({ label: t("pr.approving"), testID: "pull-approving", solid: true, busy: true, disabled: true }),
    busy: () => {
      const kind = decisions.action.busyKind() ?? "merge";
      return { label: writeLabel[kind](), testID: `details-pr-${kind}`, solid: kind === "merge", busy: true, disabled: true };
    },
    confirm: () => ({
      label: t("pr.confirmMerge"), testID: "details-pr-confirm", solid: true, steady: true, disabled: !step.settled(),
      cancel: cancel("details-pr-confirm-cancel", decisions.confirm.clear), press: decisions.merge,
    }),
    handed: () => ({ label: t("pull.handed"), testID: "details-pr-handed", success: true, disabled: true }),
    merged: () => ({
      label: done() ? t("pull.done") : t("thread.markDone"), testID: "details-pr-done", success: done(), disabled: done(), press: () => markDoneWithUndo(props.thread),
    }),
    recheck: () => ({
      label: decisions.action.state() === "changed" ? t("pr.loadNewCommits") : t("pr.refresh"), testID: "details-pr-recheck",
      busy: decisions.refreshing(), press: () => decisions.refresh(),
    }),
    waiting: () => {
      const automatic = decisions.automatic();
      const { reviewDecision, checksState: checks } = step.current();
      return automatic && {
        label: automaticText(automatic, reviewDecision === "reviewRequired" && checks !== "pending"), testID: "details-pr-waiting",
        disabled: true, cancel: cancel("details-pr-stop-waiting", decisions.stopWaiting, !decisions.enabled()),
      };
    },
    sent: () => ({ label: t("pull.viewChanges"), testID: "details-pr-changes", press: () => openPullRequestAt(props.thread, props.pr, "changes") }),
    act: () => {
      const kind = action();
      return kind ? act(kind) : undefined;
    },
    blocked: () => ({
      label: step.writable() ? t("pr.cannotMerge") : t("pr.readOnly"), testID: "details-pr-blocked", tooltip: step.focus().label, disabled: true,
    }),
    none: () => undefined,
  };
  const face = computed(() => faces[stage()]());
  const menu = computed<PullAction>((held) => face()?.menu ?? held ?? "merge");
  const failure = () => <StatusLine status={errorStatus(review.failure())} multiline />;
  return <If when={face()}>
    {(shown) => (
      <View class="pt-1" testID="pull-footer" onTouchStart={(event) => {
        if (!shown().cancel) return;
        noteInput();
        event.stopPropagation();
      }}>
        <If when={review.composing()}>
          {(verdict) => (
            <View class="gap-1.5 pb-1.5">
              <ReviewInput label={verdict() === "comment" ? t("pull.commentHint") : t("pull.changesHint")} value={review.text()} testID="pull-review-input"
                disabled={review.send.busy()} submit={submit} onEdit={review.edit} />
              {failure()}
            </View>
          )}
        </If>
        <SplitRow layout={shown().solid ? "solid" : "soft"} icon="check" label={shown().label} testID={shown().testID} tooltip={shown().tooltip}
          busy={shown().busy} success={shown().success} steady={shown().steady} disabled={shown().disabled}
          menuLabel={t("tools.nextOptions")} triggerTestID="details-pr-menu" menuHidden={shown().menu === undefined}
          menuDisabled={step.kind() === null || step.busy()} cancel={shown().cancel} identity={step.panel()?.state} onPress={() => shown().press?.()}>
          <PullMenu thread={props.thread} pr={props.pr} step={step} action={menu()} review={review} />
        </SplitRow>
        <If when={review.composing() === null && review.failure()}>
          <View class="px-2 pt-1.5">{failure()}</View>
        </If>
      </View>
    )}
  </If>;
}

function StackLines(props: Props & { step: PullStep }) {
  const stack = () => props.step.decisions.stack();
  const linked = (number: number) => props.thread.pullRequests.some((link) => link.number === number
    && link.repository.toLowerCase() === props.pr.repository.toLowerCase());
  const layers = computed(() => (stack()?.layers ?? []).filter((layer) => layer.number !== props.pr.number && !linked(layer.number)));
  return (
    <If when={layers().length ? stack() : undefined}>
      {(value) => (
        <>
          <SummaryDivider />
          <Each of={layers()} key={(layer) => layer.number}>
            {(layer) => (
              <PullLine thread={props.thread} url={pullRequestUrl(props.pr, layer().number)} number={layer().number} title={layer().title ?? layer().headBranch} look={layer()} status={layer().state === "open" && !layer().isDraft ? undefined : prState(layer())} tone="3"
                testID={`pull-layer-${layer().number}`} open={() => openStackLayer({ thread: props.thread, pr: props.pr, stack: value() }, layer().number)} />
            )}
          </Each>
        </>
      )}
    </If>
  );
}

export function PullLine(props: {
  thread: ThreadView; url: string; number: number; title: string; look: Pick<PullRequestView, "state" | "isDraft">; status?: string; tone: Tone; testID: string; open: () => void;
}) {
  const line = () => (
    <SummaryItem label={props.title} testID={props.testID} onPress={props.open}>
      <SummaryIcon><Icon name={pullRequestIcon(props.look)} size={16} tone={pullRequestTone(props.look)} /></SummaryIcon>
      <Txt size="small" tone="3" tabular>{t("pr.number", { number: props.number })}</Txt>
      <Txt grow lines={1}>{props.title}</Txt>
      <If when={props.status}>{(status) => <Txt size="small" tone={props.tone} lines={1}>{status()}</Txt>}</If>
    </SummaryItem>
  );
  return <LinkMenu thing={pullThing(props)} thread={props.thread} open={props.open} trigger={line()} />;
}

export function PullCard(props: Props) {
  const step = pullStep(props);
  const review = useVerdict(props, step);
  const tidy = useCleanup(props, step);
  cleanup(() => step.decisions.action.forget());
  usePanelPolling({ enabled: () => step.online() && step.current().state === "open", waiting: () => awaitsChecks(step.panel()),
    loading: step.loading, read: step.reload });
  const gates = computed<Gate[]>(() => {
    const state = step.current().state;
    if (state === "merged") return tidy.gates();
    if (state === "closed") return [{ id: "closed", ...mark("stop", "3"), label: t("pull.closed") }];
    return [checksGate(step), reviewGate(props, step, review.sent()), branchGate(step)].filter((gate) => gate !== null);
  });
  return (
    <View testID="pull-card">
      <PullHead thread={props.thread} pr={props.pr} step={step} />
      <Each of={gates()} key={(_, index) => index}>
        {(gate) => (
          <>
            <GateRow gate={gate()} read={step.panel()?.state} />
            <If when={gate().id === "checks"}><FailedChecks thread={props.thread} pr={props.pr} step={step} /></If>
          </>
        )}
      </Each>
      <PullFooter thread={props.thread} pr={props.pr} step={step} review={review} />
      <StackLines thread={props.thread} pr={props.pr} step={step} />
    </View>
  );
}
