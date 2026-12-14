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
import { Txt } from "../../ui/Txt";
import { pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { issueError } from "../thread/Issues";
import { issueStateName, useIssueDetail } from "./IssuePanel";
import { loadPanel, openPullRequestAt, pullRequestFocus } from "./PullRequestPanel";
import { repairPullRequest } from "../forge/handoff";
import { failureMessage, pausedUntil } from "../forge/failures";
import { issueStatus } from "../forge/IssueStatus";
import { refreshGitState } from "./git";
import { SummaryBody, SummaryFooter, SummaryItem, SummaryLine } from "./DetailsParts";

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
      <View class="h-5 max-w-full flex-row items-center rounded-[5px] bg-surface-2 px-1.5 group-hover:bg-surface-3">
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
      <Icon name={pullRequestIcon(shown())} size={14} tone={pullRequestTone(shown())} />
      <Txt size="small" tone="3" tabular>{t("pr.number", { number: props.pr.number })}</Txt>
      <Txt grow lines={1}>{title()}</Txt>
    </SummaryItem>
  );
}

function PullWithAction(props: { thread: ThreadView; pr: PullRequestView; featured: boolean }) {
  const data = loadPanel(props, () => "checks", () => null);
  const current = () => data()?.panel ?? props.pr;
  const focus = () => pullRequestFocus(current());
  const closed = () => current().state === "closed" || current().state === "merged";
  const failing = () => current().checksState === "failing" || (focus().tab === "checks" && focus().tone === "destructive");
  const repairable = () => failing() && !props.thread.archived && data()?.panel?.headSha && !data.loading() && !data.error();
  const act = () => {
    const { pr, thread } = props;
    const panel = data()?.panel;
    if (panel && repairable()) {
      repairPullRequest({ ...pr, envId: thread.envId, projectId: thread.projectId }, pr.url, panel, "findings");
    } else openPullRequestAt(thread, pr, failing() ? "checks" : focus().tab);
  };
  const status = () => {
    const failure = data.failure();
    if (failure) return failureMessage(failure, props.pr);
    if (data.error()) return t("pr.loadFailed");
    return repairable() ? t("forge.fixFailedChecks") : focus().label;
  };
  return (
    <View>
      <PullRow thread={props.thread} pr={props.pr} shown={current()} testID={props.featured ? "details-pr-open" : undefined} />
      <If when={!closed()}>
        <View class="flex-row flex-wrap gap-1 pb-1.5 pl-[30px] pr-2">
          <Chip label={status()} tone={failing() ? "destructive" : focus().tone} testID={props.featured ? "details-pr-status" : undefined}
            onPress={act} />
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
      <Icon name={issueStatus(state()).icon} size={14} tone={issueStatus(state()).tone} />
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
  const all = () => count() ? t("tools.allLinks") : t("tools.addLinks");
  return (
    <>
      <SummaryBody testID="details-linked-summary">
        <If when={props.thread.gitStatus?.prLookupFailed}>
          <SummaryLine>
            <Txt size="small" tone="warning" grow lines={2}>{t("tools.unknownBranch")}</Txt>
            <IconButton icon="refresh" size={24} iconSize={14} label={t("files.retry")} disabled={!isOnline(props.thread.envId)}
              onPress={() => refreshGitState(props.thread)} />
          </SummaryLine>
        </If>
        <If when={!count() && !props.thread.gitStatus?.prLookupFailed}>
          <SummaryLine><Txt size="small" tone="3" lines={2}>{t("workbench.linkedEmpty")}</Txt></SummaryLine>
        </If>
        <Each of={prs()} key={(pr) => pr.url}>
          {(pr) => <PullWithAction thread={props.thread} pr={pr()} featured={pr().url === featured()?.url} />}
        </Each>
        <Each of={issues()} key={(issue) => issue.url}>
          {(issue) => <IssueRow thread={props.thread} issue={issue()} />}
        </Each>
      </SummaryBody>
      <SummaryFooter>
        <Txt size="small" tone="3" grow lines={1}>{linkedNote(props.thread) ?? ""}</Txt>
        <Button size="small" label={all()} variant="outline" testID="details-all-links" onPress={() => openWorkbench("linked")} />
      </SummaryFooter>
    </>
  );
}
