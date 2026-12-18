import { View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { joinDots, tn } from "../../i18n/format";
import { setDrawerOpen } from "../../shared/dialogs";
import { openIssue, openPullRequest, openWorkbench } from "../../shared/panes";
import type {
  IssueStateView, PullRequestChecksState, PullRequestFocus, PullRequestReviewDecision, PullRequestView, ThreadIssueView, ThreadView,
} from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { InteractiveHoverCard } from "../../ui/InteractiveHoverCard";
import { hoverWidth } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import type { Tone } from "../../ui/styles";
import { LineMark, Txt } from "../../ui/Txt";
import { ageOf } from "../forge/PullRequestContent";
import { issueStatus } from "../forge/IssueStatus";
import { revealThread } from "../shell/navigation";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { issueStateName, useIssueDetail } from "../workbench/IssuePanel";
import { checksStateLabel, pullRequestFocus, reviewDecisionLabels } from "../workbench/pullRequestStatus";

type Link = ThreadIssueView | PullRequestView;
const visibleCount = 8;

export function LinkedBadge(props: { thread: ThreadView; links: Link[]; label: string; trigger: JSX.Element }) {
  const open = (link?: Link) => {
    revealThread(props.thread);
    setDrawerOpen(false);
    if (!link) openWorkbench("linked");
    else if ("key" in link) openIssue(props.thread, link);
    else openPullRequest(props.thread, link);
  };
  return <InteractiveHoverCard label={props.label} trigger={props.trigger} placement="right" align="start"
    delay={200} onPointerPress={() => open(props.links.length === 1 ? props.links[0] : undefined)}>
    {(close, first) => <View class="gap-0.5 p-1" style={{ width: hoverWidth(320) }}>
      <Each of={props.links.slice(0, visibleCount)} key={(link) => link.url}>
        {(link) => {
          const item = link();
          const spec = { thread: props.thread,
            onOpen: () => { close(); open(link()); },
            first: item.url === props.links[0]?.url ? first : undefined };
          return "key" in item ? <IssuePreview {...spec} issue={item} /> : <PullPreview {...spec} pr={item} />;
        }}
      </Each>
      <If when={props.links.length > visibleCount}>
        <Button size="small" label={t("forge.linkedOverflow", { count: props.links.length - visibleCount })}
          onPress={() => { close(); open(); }} />
      </If>
    </View>}
  </InteractiveHoverCard>;
}

type PreviewProps = { thread: ThreadView; onOpen: () => void; first?: (view: ViewRef) => void };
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

const checkLooks: Record<PullRequestChecksState, Look> = { passing: passed, failing: blocked, pending: waiting };
const reviewLooks: Record<PullRequestReviewDecision, Look> = { approved: passed, changesRequested: warned, reviewRequired: waiting };

function focusSignal(pr: PullRequestView): Signal | null {
  const look = pr.focus ? focusLooks[pr.focus] : null;
  if (!look) return null;
  if (pr.focus === "queued") return { ...look, label: t("pr.inMergeQueue") };
  const focus = pullRequestFocus(pr);
  return focus.tone === "warning" && look === passed ? { ...warned, label: focus.label } : { ...look, label: focus.label };
}

export function pullRequestSignals(pr: PullRequestView): Signal[] {
  if (pr.state !== "open") return [];
  const focus = focusSignal(pr);
  const checksShown = focus !== null && pr.focus !== "conflicts" && pr.focus !== "queued";
  const checks = !checksShown && pr.checksState
    ? { ...checkLooks[pr.checksState], label: t("forge.checkSummary", { state: checksStateLabel[pr.checksState]() }) }
    : null;
  const review = pr.reviewDecision ? { ...reviewLooks[pr.reviewDecision], label: reviewDecisionLabels[pr.reviewDecision]() } : null;
  return [focus, checks, review].filter((entry): entry is Signal => entry !== null);
}

const issueLabel = (state?: IssueStateView | null) => state ? issueStateName(state) : undefined;

function IssuePreview(props: PreviewProps & { issue: ThreadIssueView }) {
  const read = useIssueDetail(props);
  const detail = read.detail;
  const state = () => detail()?.state;
  const status = () => issueStatus(state());
  return <Preview icon={status().icon} tone={status().tone} title={detail()?.title ?? props.issue.title}
    state={issueLabel(state())} stateTone={status().tone}
    reference={props.issue.displayKey} place={props.issue.key.scope} age={ageOf(detail()?.updatedAt)}
    comments={detail()?.commentCount ?? undefined} signals={[]} first={props.first} onOpen={props.onOpen} />;
}

function PullPreview(props: PreviewProps & { pr: PullRequestView }) {
  return <Preview icon={pullRequestIcon(props.pr)} tone={pullRequestTone(props.pr)}
    title={props.pr.title ?? t("pr.number", { number: props.pr.number })}
    state={prState(props.pr)} stateTone={pullRequestTone(props.pr)} reference={t("pr.number", { number: props.pr.number })}
    place={props.pr.repository} age={ageOf(props.pr.updatedAt)} comments={props.pr.commentCount ?? undefined}
    signals={pullRequestSignals(props.pr)} first={props.first} onOpen={props.onOpen} />;
}

function Preview(props: {
  icon: IconName; tone: Tone; title: string; state?: string; stateTone: Tone; reference: string; place: string;
  age: string; comments?: number; signals: Signal[]; first?: (view: ViewRef) => void; onOpen: () => void;
}) {
  const meta = () => joinDots([props.reference, props.age, props.place].filter(Boolean));
  return <Pressable shape="row" label={props.title} buttonRef={props.first} onPress={props.onOpen}>
    <View testID="linked-preview" class="min-w-0 flex-row items-start gap-2 px-2 py-1.5">
      <LineMark><Icon name={props.icon} size={14} tone={props.tone} /></LineMark>
      <View class="min-w-0 flex-1 gap-1">
        <Txt weight="medium" lines={2}>{props.title}</Txt>
        <View class="min-w-0 flex-row items-center gap-1">
          <If when={props.state}>
            {(state) => <Txt testID="linked-preview-state" size="small" tone={props.stateTone} lines={1}>{state()}</Txt>}
          </If>
          <Txt size="small" tone="3" lines={1} shrink tabular>{props.state ? `${t("list.dot")} ${meta()}` : meta()}</Txt>
        </View>
        <If when={props.signals.length > 0 || (props.comments ?? 0) > 0}>
          <View class="min-w-0 flex-row flex-wrap items-center gap-x-3 gap-y-1">
            <Each of={props.signals} key={(entry) => entry.label}>
              {(entry) => <SignalMark icon={entry().icon} tone={entry().tone} label={entry().label} />}
            </Each>
            <If when={(props.comments ?? 0) > 0}>
              <SignalMark icon="chat" tone="3" label={tn("issue.commentCount", props.comments ?? 0)} />
            </If>
          </View>
        </If>
      </View>
    </View>
  </Pressable>;
}

function SignalMark(props: Signal) {
  return <View testID="linked-preview-signal" class="min-w-0 flex-row items-center gap-1">
    <Icon name={props.icon} size={14} tone={props.tone} />
    <Txt size="small" tone={props.tone === "success" ? "2" : props.tone} lines={1}>{props.label}</Txt>
  </View>;
}
