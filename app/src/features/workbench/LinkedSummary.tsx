import { View } from "nsh";
import { t } from "nsh/i18n";
import { isOnline } from "../../store/session";
import type { PullRequestView, ThreadIssueView, ThreadView } from "../../store/types";
import { openIssue, openPullRequest, openWorkbench } from "../../shared/panes";
import { detailsRowVisible } from "../../shared/layout";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Pressable } from "../../ui/Pressable";
import { Button } from "../../ui/Button";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { issueError } from "../thread/Issues";
import { issueStateName, useIssueDetail } from "./IssuePanel";
import { loadPanel, openPullRequestAt, pullRequestFocus } from "./PullRequestPanel";
import { repairPullRequest } from "../forge/handoff";
import { mergeLabel, usePullRequestDecisions } from "../forge/PullRequestActions";
import type { PullRequestDetailState } from "../forge/PullRequestDetail";
import { failureMessage, pausedUntil } from "../forge/failures";
import { issueStatus } from "../forge/IssueStatus";
import { refreshGitState } from "./git";
import { SummaryBody, SummaryIcon, SummaryItem, SummaryLine } from "./DetailsParts";

export function linkedNote(thread: ThreadView) {
  const prs = thread.pullRequests.length;
  const issues = thread.issues.length;
  if (prs + issues <= 1) return undefined;
  if (!prs) return t("issue.count", { count: issues });
  if (!issues) return t("pr.chipCount", { count: prs });
  return t("tools.count", { prs, issues });
}

export function linkAttention(thread: ThreadView) {
  const active = thread.pullRequests.filter((pr) => pr.state === "open");
  const needsAction = active.filter((pr) => pr.focus === "actionRequired");
  const failed = active.filter((pr) => pullRequestFocus(pr).tone === "destructive");
  const pending = active.filter((pr) => pr.checksState === "pending");
  const candidate = needsAction[0] ?? failed[0] ?? active.find((pr) => pr.reviewDecision === "changesRequested") ?? pending[0];
  return { waiting: needsAction.length, failed: failed.length > 0, running: pending.length > 0, candidate };
}

function Chip(props: { label: string; tone: "destructive" | "warning" | "3"; testID?: string; onPress: () => void }) {
  return (
    <Pressable shape="inline" label={props.label} testID={props.testID} onPress={props.onPress}>
      <View class="h-5 max-w-full flex-row items-center rounded-(--radius-compact) bg-surface-2 px-1.5 group-hover:bg-surface-3">
        <Txt size="small" tone={props.tone === "3" ? "2" : props.tone} lines={1} shrink>{props.label}</Txt>
      </View>
    </Pressable>
  );
}

type Shown = Pick<PullRequestView, "title" | "state" | "isDraft">;

function PullRow(props: { thread: ThreadView; pr: PullRequestView; shown?: Shown; testID?: string }) {
  const shown = () => props.shown ?? props.pr;
  const title = () => shown().title || t("pr.number", { number: props.pr.number });
  return (
    <SummaryItem label={title()} testID={props.testID} onPress={() => openPullRequest(props.thread, props.pr)}>
      <SummaryIcon><Icon name={pullRequestIcon(shown())} size={14} tone={pullRequestTone(shown())} /></SummaryIcon>
      <Txt size="small" tone="3" tabular>{t("pr.number", { number: props.pr.number })}</Txt>
      <Txt grow lines={1}>{title()}</Txt>
    </SummaryItem>
  );
}

type PullAction = "resolve" | "ready" | "fix" | "merge";

function PullQuickAction(props: { thread: ThreadView; pr: PullRequestView; detail: PullRequestDetailState; fix: (() => void) | null; featured: boolean }) {
  const decisions = usePullRequestDecisions({ get thread() { return props.thread; }, get pr() { return props.pr; } }, props.detail);
  const kind = (): PullAction | null => {
    const panel = props.detail.panel();
    if (!panel || panel.state !== "open" || props.thread.archived) return null;
    if (panel.focus === "conflicts") return "resolve";
    if (decisions.canReady()) return "ready";
    if (props.fix) return "fix";
    return decisions.canMerge() ? "merge" : null;
  };
  const busy = () => decisions.action.run.busy();
  const labels: Record<PullAction, () => string> = {
    resolve: () => t("pr.resolveConflicts"),
    ready: () => busy() ? t("review.markingReady") : t("tools.markReady"),
    fix: () => t("forge.fixFailedChecks"),
    merge: () => {
      if (busy()) return t("review.merging");
      return decisions.armed("primary") ? t("pr.confirmMerge") : t("pr.merge");
    },
  };
  const press: Record<PullAction, () => void> = {
    resolve: decisions.resolve,
    ready: decisions.ready,
    fix: () => props.fix?.(),
    merge: () => decisions.merge("primary"),
  };
  const disabled = (action: PullAction) => {
    if (action === "merge") return !decisions.mergeTarget() || busy();
    if (action === "ready") return !decisions.enabled();
    return decisions.refreshing();
  };
  const tip = () => {
    const target = decisions.armed("primary") ? decisions.confirm.value()?.target : undefined;
    return target ? t("pr.confirmTarget", {
      method: mergeLabel[target.method](), sha: target.head.slice(0, 8), base: target.pin?.base ?? props.detail.panel()?.baseBranch ?? "",
    }) : undefined;
  };
  return (
    <If when={kind()}>
      {(action) => (
        <View tooltip={tip() ? <Tip label={tip() ?? ""} placement="top" /> : undefined}>
          <Button size="small" variant={action() === "merge" || action() === "ready" ? "solid" : "outline"}
            label={labels[action()]()} busy={busy()} disabled={disabled(action())}
            testID={props.featured ? `details-pr-${action()}` : undefined} onPress={press[action()]} />
        </View>
      )}
    </If>
  );
}

function PullWithAction(props: { thread: ThreadView; pr: PullRequestView; featured: boolean }) {
  const data = loadPanel(props, () => "checks", () => null);
  const current = () => data()?.panel ?? props.pr;
  const focus = () => pullRequestFocus(current());
  const closed = () => current().state === "closed" || current().state === "merged";
  const failing = () => current().checksState === "failing" || (focus().tab === "checks" && focus().tone === "destructive");
  const repairable = () => failing() && !props.thread.archived && data()?.panel?.headSha && !data.loading() && !data.error();
  const fix = () => {
    const panel = data()?.panel;
    if (!panel || !repairable()) return null;
    return () => repairPullRequest({ ...props.pr, envId: props.thread.envId, projectId: props.thread.projectId }, props.pr.url, panel, "findings");
  };
  const detail: PullRequestDetailState = {
    panel: () => data()?.panel ?? undefined,
    refreshing: () => data.loading(),
    refresh: () => data.refetch(),
    headChanged: () => false,
    expectedHeadSha: () => null,
    rejectHead: () => data.refetch(),
  };
  const status = () => {
    const failure = data.failure();
    if (failure) return failureMessage(failure, props.pr);
    if (data.error()) return t("pr.loadFailed");
    return focus().label;
  };
  return (
    <View>
      <PullRow thread={props.thread} pr={props.pr} shown={current()} testID={props.featured ? "details-pr-open" : undefined} />
      <If when={!closed()}>
        <View class="flex-row flex-wrap items-center gap-1 pb-1.5 pl-[30px] pr-2">
          <Chip label={status()} tone={failing() ? "destructive" : focus().tone} testID={props.featured ? "details-pr-status" : undefined}
            onPress={() => openPullRequestAt(props.thread, props.pr, failing() ? "checks" : focus().tab)} />
          <View class="min-w-0 flex-1" />
          <PullQuickAction thread={props.thread} pr={props.pr} detail={detail} fix={fix()} featured={props.featured} />
        </View>
      </If>
    </View>
  );
}

function IssueRow(props: { thread: ThreadView; issue: ThreadIssueView }) {
  const data = useIssueDetail(props);
  const state = () => data.detail()?.state;
  const failure = () => {
    const reason = data.failure();
    const retryAt = data.retryAt();
    if (retryAt) return pausedUntil(retryAt, props.issue.key.host);
    return reason && issueError(reason);
  };
  return (
    <SummaryItem label={t("issue.open")} testID="details-issue-row" onPress={() => openIssue(props.thread, props.issue)}>
      <SummaryIcon><Icon name={issueStatus(state()).icon} size={14} tone={issueStatus(state()).tone} /></SummaryIcon>
      <Txt size="small" tone="3" tabular>{props.issue.displayKey}</Txt>
      <Txt grow lines={1}>{data.detail()?.title ?? props.issue.title}</Txt>
      <If when={failure()} else={<If when={state()}>{(value) => <Txt size="small" tone="3">{issueStateName(value())}</Txt>}</If>}>
        {(error) => <Txt size="small" tone="warning" lines={1} shrink>{error()}</Txt>}
      </If>
    </SummaryItem>
  );
}

const SHOWN_LINKS = 3;

export function LinkedSummary(props: { thread: ThreadView }) {
  const prs = () => detailsRowVisible("pr") ? props.thread.pullRequests.slice(0, SHOWN_LINKS) : [];
  const issues = () => detailsRowVisible("issues") ? props.thread.issues.slice(0, SHOWN_LINKS) : [];
  const count = () => props.thread.pullRequests.length + props.thread.issues.length;
  const featured = () => linkAttention(props.thread).candidate ?? props.thread.pullRequests[0];
  const hidden = () => count() - prs().length - issues().length;
  const more = () => {
    if (!count()) return t("tools.addLinks");
    return hidden() > 0 ? t("tools.more", { count: hidden() }) : t("tools.allLinks");
  };
  return (
    <SummaryBody testID="details-linked-summary">
      <If when={props.thread.gitStatus?.prLookupFailed}>
        <SummaryLine>
          <Txt size="small" tone="warning" grow lines={2}>{t("tools.unknownBranch")}</Txt>
          <IconButton icon="refresh" size={24} iconSize={14} label={t("files.retry")} disabled={!isOnline(props.thread.envId)}
            onPress={() => refreshGitState(props.thread)} />
        </SummaryLine>
      </If>
      <Each of={prs()} key={(pr) => pr.url}>
        {(pr) => <PullWithAction thread={props.thread} pr={pr()} featured={pr().url === featured()?.url} />}
      </Each>
      <Each of={issues()} key={(issue) => issue.url}>
        {(issue) => <IssueRow thread={props.thread} issue={issue()} />}
      </Each>
      <SummaryItem label={count() ? t("tools.allLinks") : t("tools.addLinks")} testID="details-all-links" onPress={() => openWorkbench("linked")}>
        <SummaryIcon><Icon name={count() ? "arrow-right" : "plus"} size={14} tone="3" /></SummaryIcon>
        <Txt size="small" tone="3" hoverTone="1" grow lines={1}>{more()}</Txt>
      </SummaryItem>
    </SummaryBody>
  );
}
