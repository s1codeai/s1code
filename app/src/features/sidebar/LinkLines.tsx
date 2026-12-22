import { View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import type {
  IssueStateView, PullRequestChecksState, PullRequestFocus, PullRequestReviewDecision, PullRequestView, ThreadIssueView, ThreadView,
} from "../../store/types";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import type { Tone } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { issueStatus } from "../forge/IssueStatus";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { issueStateName } from "../forge/IssueStatus";
import { useIssueDetail } from "../workbench/IssuePanel";
import { checksStateLabel, pullRequestFocus, reviewDecisionLabels } from "../workbench/pullRequestStatus";
import { threadPullRequests } from "./gitHint";

const SHOWN_LINKS = 4;

type Signal = { icon: IconName; tone: Tone; label: string };
type Look = Omit<Signal, "label">;

const passed: Look = { icon: "check-circle", tone: "success" };
const waiting: Look = { icon: "pending", tone: "3" };
const blocked: Look = { icon: "alert-circle", tone: "destructive" };
const warned: Look = { icon: "alert-circle", tone: "warning" };
const noted: Look = { icon: "info", tone: "3" };

const focusLooks: Record<PullRequestFocus, Look | null> = {
  merged: null,
  closed: null,
  draft: null,
  changesRequested: null,
  reviewRequired: null,
  noReview: null,
  verifyMerge: null,
  noMethod: null,
  behind: null,
  queued: waiting,
  conflicts: blocked,
  failing: blocked,
  actionRequired: warned,
  cancelled: warned,
  incomplete: warned,
  unverifiedChecks: warned,
  pending: waiting,
  noChecks: noted,
  ready: passed,
};

export const checkLooks: Record<PullRequestChecksState, Look> = { passing: passed, failing: blocked, pending: waiting };
const reviewLooks: Record<PullRequestReviewDecision, Look> = { approved: passed, changesRequested: warned, reviewRequired: waiting };

function focusSignal(pr: PullRequestView): Signal | null {
  const look = pr.focus ? focusLooks[pr.focus] : null;
  if (!look) return null;
  if (pr.focus === "queued") return { ...look, label: t("pr.inMergeQueue") };
  const focus = pullRequestFocus(pr);
  return focus.tone === "warning" && look === passed ? { ...warned, label: focus.label } : { ...look, label: focus.label };
}

export function pullRequestSignal(pr: PullRequestView): Signal | null {
  if (pr.state !== "open") return null;
  const focus = focusSignal(pr);
  if (focus) return focus;
  if (pr.checksState) return { ...checkLooks[pr.checksState], label: t("forge.checkSummary", { state: checksStateLabel[pr.checksState]() }) };
  return pr.reviewDecision ? { ...reviewLooks[pr.reviewDecision], label: reviewDecisionLabels[pr.reviewDecision]() } : null;
}

function LinkLine(props: { icon: IconName; tone: Tone; reference: string; title: string; state?: string; signal?: Signal | null }) {
  return (
    <View testID="thread-hint-link" class="min-w-0 flex-row items-center gap-1.5">
      <Icon name={props.icon} size={14} tone={props.tone} />
      <Txt size="small" tone="2" lines={1} tabular>{props.reference}</Txt>
      <Txt size="small" tone="3" lines={1} grow>{props.title}</Txt>
      <If when={props.state}>
        {(state) => <Txt testID="thread-hint-link-state" size="small" tone={props.tone} lines={1}>{state()}</Txt>}
      </If>
      <If when={props.signal}>
        {(signal) => (
          <View testID="thread-hint-link-signal" role="image" accessibilityLabel={signal().label} class="shrink-0">
            <Icon name={signal().icon} size={14} tone={signal().tone} />
          </View>
        )}
      </If>
    </View>
  );
}

function PullLine(props: { pr: PullRequestView }) {
  return (
    <LinkLine icon={pullRequestIcon(props.pr)} tone={pullRequestTone(props.pr)} reference={t("pr.number", { number: props.pr.number })}
      title={props.pr.title ?? ""} state={prState(props.pr)} signal={pullRequestSignal(props.pr)} />
  );
}

const issueLabel = (state?: IssueStateView | null) => (state ? issueStateName(state) : undefined);

function IssueLine(props: { thread: ThreadView; issue: ThreadIssueView }) {
  const read = useIssueDetail(props);
  const state = () => read.detail()?.state;
  const status = () => issueStatus(state());
  return (
    <LinkLine icon={status().icon} tone={status().tone} reference={props.issue.displayKey}
      title={read.detail()?.title ?? props.issue.title} state={issueLabel(state())} />
  );
}

export function LinkLines(props: { thread: ThreadView }) {
  const pulls = () => threadPullRequests(props.thread);
  const issues = () => props.thread.issues;
  const total = () => pulls().length + issues().length;
  return (
    <If when={total() > 0 || props.thread.runningSubagents > 0}>
      <View testID="thread-hint-links" class="-mx-2.5 mt-1 gap-0.5 border-t border-line-1 px-2.5 pt-1">
        <Each of={pulls().slice(0, SHOWN_LINKS)} key={(pr) => pr.url}>{(pr) => <PullLine pr={pr()} />}</Each>
        <Each of={issues().slice(0, Math.max(0, SHOWN_LINKS - pulls().length))} key={(issue) => issue.url}>
          {(issue) => <IssueLine thread={props.thread} issue={issue()} />}
        </Each>
        <If when={total() > SHOWN_LINKS}>
          <View class="pl-5">
            <Txt testID="thread-hint-links-more" size="small" tone="3" lines={1}>{t("sidebar.linksMore", { count: total() - SHOWN_LINKS })}</Txt>
          </View>
        </If>
        <If when={props.thread.runningSubagents > 0}>
          <View class="min-w-0 flex-row items-center gap-1.5">
            <Icon name="subagents" size={14} tone="3" />
            <Txt testID="thread-hint-subagents" size="small" tone="3" lines={1} grow>{tn("sidebar.subagentsRunning", props.thread.runningSubagents)}</Txt>
          </View>
        </If>
      </View>
    </If>
  );
}
