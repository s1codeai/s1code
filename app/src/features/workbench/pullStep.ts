import { t } from "nsh/i18n";
import { moment } from "../../lib/reactive";
import { canWriteSourceControl, isOnline } from "../../store/session";
import type { PullRequestFocus, PullRequestView, ThreadView } from "../../store/types";
import { failureMessage } from "../forge/failures";
import { repairPullRequest, type Repair } from "../forge/handoff";
import { likelyMergeMethod, mergeLabel, mergeTargetText, usePullRequestDecisions, waitLabel } from "../forge/PullRequestActions";
import type { PullRequestDetailState } from "../forge/PullRequestDetail";
import { loadPanel, openPullRequestAt, pullRequestFocus } from "./PullRequestPanel";
import { pullRequestKey } from "./pullRequestStatus";

export type PullAction = "merge" | "wait" | "fix" | "address" | "resolve" | "update" | "ready" | "review";

const expected: Record<PullRequestFocus, PullAction | null> = {
  merged: null,
  closed: null,
  queued: null,
  conflicts: "resolve",
  actionRequired: null,
  failing: "fix",
  cancelled: "fix",
  changesRequested: "address",
  draft: "ready",
  pending: "wait",
  incomplete: "merge",
  reviewRequired: "wait",
  behind: "update",
  noChecks: "merge",
  unverifiedChecks: "merge",
  noReview: "merge",
  verifyMerge: "merge",
  noMethod: "merge",
  ready: "merge",
};

const HANDED_MS = 4000;

export function pullStep(props: { thread: ThreadView; pr: PullRequestView }) {
  const data = loadPanel(props, () => "checks", () => null, () => pullRequestKey(props.thread, props.pr));
  const panel = () => data()?.panel ?? undefined;
  const landed = (): boolean => decisions.action.landed();
  const outdated = () => (props.pr.state !== "open" || landed()) && panel()?.state === "open";
  const current = () => {
    const shown = (outdated() ? undefined : panel()) ?? props.pr;
    return landed() && shown.state === "open" ? { ...shown, state: "merged" as const } : shown;
  };
  const focus = () => pullRequestFocus(current());
  const closed = () => current().state === "closed" || current().state === "merged";
  const failing = () => current().checksState === "failing" || (focus().tab === "checks" && focus().tone === "destructive");
  const writable = () => !props.thread.archived && canWriteSourceControl(props.thread);
  const repairable = () => writable() && Boolean(panel()?.headSha) && !data.loading() && !data.error();
  const handed = moment<true>(HANDED_MS);
  const repair = (intent: Repair) => {
    const value = panel();
    if (value && repairable()) {
      repairPullRequest({ ...props.pr, envId: props.thread.envId, projectId: props.thread.projectId }, props.pr.url, value, intent, () => handed.show(true));
    }
  };
  const detail: PullRequestDetailState = {
    panel,
    refreshing: () => data.loading(),
    refresh: () => data.refetch(),
    headChanged: () => false,
    expectedHeadSha: () => null,
    rejectHead: () => data.refetch(),
  };
  const decisions = usePullRequestDecisions({
    get thread() { return props.thread; }, get pr() { return props.pr; }, patient: true,
  }, detail);
  const mine = () => {
    const viewer = panel()?.permissions?.viewer?.toLowerCase();
    return viewer === undefined || viewer === (current().author ?? "").toLowerCase();
  };
  const kind = (): PullAction | null => {
    const value = panel();
    if (!value || value.state !== "open" || outdated() || !writable() || decisions.automatic()) return null;
    if (value.focus === "conflicts") return "resolve";
    if (decisions.canReady()) return "ready";
    if (failing() && value.headSha) return "fix";
    if (value.reviewDecision === "changesRequested" && mine() && value.headSha) return "address";
    if (decisions.asked()) return "review";
    if (value.focus === "behind" && decisions.canUpdate()) return "update";
    if (decisions.canMerge() && !decisions.canWait()) return "merge";
    return decisions.canWait() ? "wait" : null;
  };
  const settledRead = () => panel() !== undefined && (decisions.stackData() !== undefined || Boolean(decisions.stackData.error()));
  const guess = (): PullAction | null => {
    if (settledRead() || current().state !== "open" || !writable() || decisions.automatic()) return null;
    const known = current().focus;
    if (known) return expected[known];
    return current().isDraft ? "ready" : "merge";
  };
  const busy = () => decisions.action.run.busy();
  const labels: Record<PullAction, () => string> = {
    resolve: () => t("pull.resolve"),
    ready: () => t("pull.ready"),
    fix: () => t("pull.fix"),
    address: () => panel()?.unresolvedThreads ? t("pull.addressCount", { count: panel()?.unresolvedThreads ?? 0 }) : t("pull.address"),
    update: () => t("pr.updateBranch"),
    review: () => t("pull.review"),
    wait: () => waitLabel(current()),
    merge: () => {
      if (decisions.pin()) return t("pr.mergeStack");
      const chosen = decisions.selected() ?? likelyMergeMethod(decisions.methodTarget());
      return chosen ? mergeLabel[chosen]() : t("pr.merge");
    },
  };
  const presses: Record<PullAction, () => void> = {
    resolve: () => repair("resolve"),
    ready: decisions.ready,
    fix: () => repair("findings"),
    address: () => repair("review"),
    update: () => decisions.update("merge"),
    review: () => openPullRequestAt(props.thread, props.pr, "changes"),
    wait: decisions.wait,
    merge: decisions.merge,
  };
  const disabled = (action: PullAction) => {
    if (action === "review") return false;
    if (action === "merge") return !decisions.mergeTarget() || busy();
    if (action === "ready" || action === "wait" || action === "update") return !decisions.enabled();
    return !repairable();
  };
  const tip = () => {
    const target = decisions.confirm.value();
    return target ? mergeTargetText({ ...target, base: decisions.base() }) : undefined;
  };
  const online = () => isOnline(props.thread.envId);
  const problem = () => {
    if (!online()) return panel() ? undefined : t("pr.offline");
    const failure = data.failure();
    if (failure) return failureMessage(failure, props.pr);
    return data.error() ? t("pr.loadFailed") : undefined;
  };
  return {
    panel, current, focus, closed, failing, online, problem, kind, guess, loaded: () => settledRead() || problem() !== undefined, busy, tip, disabled, writable, mine, repair, decisions,
    loading: data.loading,
    reload: () => data.refetch(),
    handed: () => handed.value() === true,
    armed: decisions.armed,
    settled: () => decisions.confirm.settled(),
    number: () => props.pr.number,
    label: (action: PullAction) => labels[action](),
    press: (action: PullAction) => presses[action](),
  };
}

export type PullStep = ReturnType<typeof pullStep>;
