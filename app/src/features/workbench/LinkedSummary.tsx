import { computed } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { isOnline, threadKey } from "../../store/session";
import type { PullRequestView, ThreadIssueView, ThreadView } from "../../store/types";
import { openIssue, openPullRequest, openWorkbench } from "../../shared/panes";
import { detailsRowVisible } from "../../shared/layout";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Txt } from "../../ui/Txt";
import { issueError } from "../thread/Issues";
import { useIssueDetail } from "./IssuePanel";
import { pullRequestFocus } from "./pullRequestStatus";
import { pausedUntil } from "../forge/failures";
import { issueStateName, issueStatus } from "../forge/IssueStatus";
import { issueThing, LinkMenu } from "../forge/LinkItems";
import { refreshGitState } from "./git";
import { SummaryBody, SummaryDivider, SummaryIcon, SummaryItem, SummaryLine } from "./DetailsParts";
import { PullCard, PullLine } from "./PullCard";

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

export function issueLook(props: { thread: ThreadView; issue: ThreadIssueView }) {
  const data = useIssueDetail(props);
  const state = () => data.detail()?.state;
  const failure = () => {
    const reason = data.failure();
    const retryAt = data.retryAt();
    if (retryAt) return pausedUntil(retryAt, props.issue.key.host);
    return reason ? issueError(reason) : undefined;
  };
  const stateName = () => {
    const value = state();
    return value ? issueStateName(value) : undefined;
  };
  return {
    title: () => data.detail()?.title ?? props.issue.title,
    icon: () => issueStatus(state()).icon,
    tone: () => issueStatus(state()).tone,
    failure,
    note: () => failure() ?? stateName(),
  };
}

function IssueRow(props: { thread: ThreadView; issue: ThreadIssueView }) {
  const look = issueLook(props);
  const row = () => (
    <SummaryItem label={t("issue.open")} testID="details-issue-row" onPress={() => openIssue(props.thread, props.issue)}>
      <SummaryIcon><Icon name={look.icon()} size={16} tone={look.tone()} /></SummaryIcon>
      <Txt size="small" tone="3" tabular>{props.issue.displayKey}</Txt>
      <Txt grow lines={1}>{look.title()}</Txt>
      <If when={look.note()}>
        {(note) => <Txt size="small" tone={look.failure() ? "warning" : "3"} lines={1} shrink>{note()}</Txt>}
      </If>
    </SummaryItem>
  );
  return <LinkMenu thing={issueThing(props.issue)} thread={props.thread} open={() => openIssue(props.thread, props.issue)} trigger={row()} />;
}

const SHOWN_LINKS = 3;

export function LinkedSummary(props: { thread: ThreadView }) {
  const listed = () => detailsRowVisible("pr") ? props.thread.pullRequests : [];
  const featured = computed<{ thread: string; pr: PullRequestView } | null>((previous) => {
    const thread = threadKey(props.thread);
    const kept = previous?.thread === thread ? listed().find((pr) => pr.url === previous.pr.url) : undefined;
    const pr = kept ?? linkAttention(props.thread).candidate ?? listed().find((entry) => entry.state === "open") ?? listed()[0];
    return pr && listed().length ? { thread, pr } : null;
  });
  const others = () => listed().filter((pr) => pr.url !== featured()?.pr.url).slice(0, SHOWN_LINKS);
  const issues = () => detailsRowVisible("issues") ? props.thread.issues.slice(0, SHOWN_LINKS) : [];
  const count = () => props.thread.pullRequests.length + props.thread.issues.length;
  const hidden = () => count() - (featured() ? 1 : 0) - others().length - issues().length;
  const cards = () => {
    const current = featured();
    return current ? [current.pr] : [];
  };
  const again = task(() => refreshGitState(props.thread));
  return (
    <SummaryBody testID="details-linked-summary">
      <If when={props.thread.gitStatus?.prLookupFailed && !featured()}>
        <SummaryLine>
          <Txt size="small" tone="warning" grow lines={2}>{t("tools.unknownBranch")}</Txt>
          <IconButton icon="refresh" size="small" label={t("files.retry")} busy={again.busy()} disabled={!isOnline(props.thread.envId)}
            onPress={() => void again()} />
        </SummaryLine>
      </If>
      <Each of={cards()} key={(pr) => pr.url}>
        {(pr) => <PullCard thread={props.thread} pr={pr()} />}
      </Each>
      <If when={featured() !== null && others().length + issues().length + hidden() > 0}><SummaryDivider /></If>
      <Each of={others()} key={(pr) => pr.url}>
        {(pr) => <PullLine thread={props.thread} url={pr().url} number={pr().number} title={pr().title || t("pr.number", { number: pr().number })} look={pr()} testID={`details-pr-${pr().number}`}
          status={pullRequestFocus(pr()).label} tone={pullRequestFocus(pr()).tone} open={() => openPullRequest(props.thread, pr())} />}
      </Each>
      <Each of={issues()} key={(issue) => issue.url}>
        {(issue) => <IssueRow thread={props.thread} issue={issue()} />}
      </Each>
      <If when={!count() || hidden() > 0}>
        <SummaryItem label={count() ? t("tools.allLinks") : t("tools.addLinks")} testID="details-all-links" onPress={() => openWorkbench("linked")}>
          <SummaryIcon><Icon name={count() ? "arrow-right" : "plus"} size={16} tone="3" /></SummaryIcon>
          <Txt size="small" tone="3" hoverTone="1" grow lines={1}>{count() ? t("tools.more", { count: hidden() }) : t("tools.addLinks")}</Txt>
        </SummaryItem>
      </If>
    </SummaryBody>
  );
}
