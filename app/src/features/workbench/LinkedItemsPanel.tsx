import { computed, openUrl, Scroll, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { keptScroll } from "../../lib/scroll";
import { progressiveResource } from "../../lib/snapshot";
import { task } from "../../lib/reactive";
import { copyText } from "../../shared/feedback";
import { openIssue, openPullRequest } from "../../shared/panes";
import { canManageLinks, isOnline, threadKey } from "../../store/session";
import { recentIssue, recentPullRequest } from "../../store/forge";
import { loadIssue, loadPullRequestPanel } from "../../store/threads";
import type { IssueLoad, PullRequestPanelLoad, PullRequestPanelView, PullRequestView, ThreadIssueView, ThreadView } from "../../store/types";
import { ControlRow } from "../../ui/ControlRow";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Menu, MenuIconTrigger, MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { RefreshButton } from "../../ui/RefreshButton";
import { scrollbarTheme } from "../../ui/scrollbar";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { issueError, showIssues } from "../thread/Issues";
import { showPullRequests } from "../thread/PullRequests";
import { unlinkIssueWithUndo, unlinkPullWithUndo } from "../thread/unlink";
import { PullRequestWatchItem } from "../forge/PullRequestActions";
import { hidesPanel } from "../forge/pullRequestReads";
import { failureMessage, pausedUntil } from "../forge/failures";
import { issueStateName, issueStatus } from "../forge/IssueStatus";
import { issueReadKey } from "./IssuePanel";
import { LinkRow, PullRequestRest, pullRequestLook } from "./LinkRow";
import { pullRequestReadKey } from "./PullRequestPanel";

type Link = ThreadIssueView | PullRequestView;
type PullRead = { panel?: PullRequestPanelView; failure?: PullRequestPanelLoad; staleSince: number | null };
type Pulls = { thread: string; reads: Map<string, PullRead> };
type Details = { thread: string; issues: Map<string, IssueLoad> };

const sources: Record<NonNullable<Link["source"]>, () => string> = {
  manual: () => t("review.linkManual"),
  created: () => t("review.linkCreated"),
  agent: () => t("review.linkAgent"),
  stack: () => t("review.linkStack"),
  stackDismissed: () => t("review.dismissedStack"),
};

const stackedOn = (below: PullRequestView | undefined, pr: PullRequestView) =>
  below?.stackDepth != null && pr.stackDepth != null && below.stackDepth + 1 === pr.stackDepth;

function baseFirst(prs: readonly PullRequestView[]) {
  const rows: PullRequestView[] = [];
  let chain: PullRequestView[] = [];
  for (const pr of prs) {
    const above = chain.at(-1);
    if (above && stackedOn(pr, above)) chain.push(pr);
    else {
      rows.push(...chain.reverse());
      chain = [pr];
    }
  }
  rows.push(...chain.reverse());
  return rows;
}

const sourceOf = (link: Link) => link.source ? sources[link.source]() : undefined;

function linkID(link: Link): string {
  return "key" in link ? `issue-${link.key.scope}-${link.key.key}` : `pr-${link.repository}-${link.number}`;
}

function LinkMenu(props: { thread: ThreadView; link: Link; closed?: boolean; onOpenChange: (open: boolean) => void }) {
  const issue = () => "key" in props.link;
  const unlink = task(async () => {
    if (!canManageLinks(props.thread)) return;
    const link = props.link;
    await ("key" in link ? unlinkIssueWithUndo(props.thread, link) : unlinkPullWithUndo(props.thread, link));
  });
  const unlinkLabel = () => {
    if (issue()) return t("issue.unlink");
    return props.link.source === "stack" ? t("review.dismissStack") : t("pr.unlink");
  };
  return (
    <Menu label={issue() ? t("issue.options") : t("pr.options")} align="end" onOpenChange={props.onOpenChange}
      trigger={<MenuIconTrigger icon="more" testID={`linked-options-${linkID(props.link)}`} />}>
      <If when={sourceOf(props.link)}>{(source) => <MenuNote text={source()} />}</If>
      <MenuItem label={t("pr.openOnGitHub")} icon="external" onSelect={() => void openUrl(props.link.url)} />
      <MenuItem label={issue() ? t("issue.copyLink") : t("pr.copyLink")} icon="copy" onSelect={() => copyText(props.link.url, "link")} />
      <If when={"number" in props.link ? props.link : undefined}>
        {(link) => <PullRequestWatchItem thread={props.thread} pr={link()} closed={props.closed === true} />}
      </If>
      <MenuSeparator />
      <MenuItem label={unlinkLabel()} icon="trash" testID="linked-unlink" destructive
        disabled={!canManageLinks(props.thread) || unlink.busy()} onSelect={() => void unlink()} />
    </Menu>
  );
}

function PullRow(props: { thread: ThreadView; pr: PullRequestView; rail: boolean; repository: boolean; read?: PullRead }) {
  const current = () => props.read?.panel ?? props.pr;
  const failure = () => {
    const rejected = props.read?.failure;
    return rejected ? failureMessage(rejected, props.pr) : undefined;
  };
  const look = () => pullRequestLook(current());
  return (
    <LinkRow
      testID={`linked-pr-${props.pr.number}`}
      icon={look().icon}
      tone={look().tone}
      reference={props.repository ? `${props.pr.repository}#${props.pr.number}` : `#${props.pr.number}`}
      title={current().title ?? t("pr.number", { number: props.pr.number })}
      detail={sourceOf(props.pr)}
      rail={props.rail}
      rest={(
        <If when={failure()} else={<PullRequestRest pr={{ ...current(), watching: props.pr.watching }} />}>
          {(text) => (
            <View class="size-4 items-center justify-center" tooltip={<Tip label={text()} />} testID="linked-read-failed">
              <Icon name="alert-circle" size={14} tone="warning" />
            </View>
          )}
        </If>
      )}
      menu={(onOpenChange) => (
        <LinkMenu thread={props.thread} link={props.pr} closed={current().state === "closed" || current().state === "merged"} onOpenChange={onOpenChange} />
      )}
      onPress={() => openPullRequest(props.thread, props.pr)}
    />
  );
}

function IssueRow(props: { thread: ThreadView; issue: ThreadIssueView; data?: IssueLoad }) {
  const detail = () => props.data?.detail;
  const problem = () => {
    const error = props.data?.error;
    if (!error) return undefined;
    const retryAt = props.data?.retryAt;
    return retryAt ? pausedUntil(retryAt, props.issue.key.host) : issueError(error);
  };
  const state = () => detail()?.state;
  const stateName = () => {
    const value = state();
    return value ? issueStateName(value) : undefined;
  };
  const look = () => issueStatus(state());
  const comments = () => detail()?.commentCount ?? 0;
  return (
    <LinkRow
      testID={`linked-issue-${props.issue.key.key}`}
      markID={`linked-issue-state-${state()?.category ?? "unknown"}`}
      icon={look().icon}
      tone={look().tone}
      reference={props.issue.displayKey}
      title={detail()?.title ?? props.issue.title}
      detail={[stateName(), sourceOf(props.issue)].filter(Boolean).join(" · ") || undefined}
      rest={(
        <If when={problem()} else={
          <If when={comments() > 0}>
            <View class="flex-row items-center gap-1">
              <Icon name="chat" size={14} tone="3" />
              <Txt size="small" tone="3" tabular>{String(comments())}</Txt>
            </View>
          </If>
        }>
          {(text) => (
            <View class="size-4 items-center justify-center" tooltip={<Tip label={text()} />} testID="linked-read-failed">
              <Icon name="alert-circle" size={14} tone="warning" />
            </View>
          )}
        </If>
      )}
      menu={(onOpenChange) => <LinkMenu thread={props.thread} link={props.issue} onOpenChange={onOpenChange} />}
      onPress={() => openIssue(props.thread, props.issue)}
    />
  );
}

function SectionHead(props: { label: string; count: number; addLabel: string; addTestID: string; canAdd: boolean; onAdd: () => void; extra?: JSX.Element }) {
  return (
    <View class="mt-1 h-8 flex-row items-center gap-1.5 pl-4 pr-2.5">
      <Txt size="small" weight="medium" tone="3">{props.label}</Txt>
      <If when={props.count > 0}>
        <Txt size="small" tone="4" tabular>{String(props.count)}</Txt>
      </If>
      <View class="flex-1" />
      <ControlRow height={24}>
        {props.extra}
        <IconButton icon="plus" label={props.addLabel} disabled={!props.canAdd} testID={props.addTestID} onPress={props.onAdd} />
      </ControlRow>
    </View>
  );
}

function Note(props: { text: string; testID?: string }) {
  return <View class="px-4 pb-2" testID={props.testID}><Txt size="small" tone="4">{props.text}</Txt></View>;
}

export function LinkedItemsPanel(props: { thread: ThreadView }) {
  const online = () => isOnline(props.thread.envId);
  const pullQuery = computed(() => online() && props.thread.pullRequests.length > 0
    ? JSON.stringify(props.thread.pullRequests.map((pr) => pullRequestReadKey({ thread: props.thread, pr }))) : null);
  let lastPulls: Pulls | undefined;
  const pullDetails = progressiveResource<Pulls>(pullQuery, async (_key, info, show) => {
    const thread = props.thread;
    const pulls = new Map(lastPulls?.thread === threadKey(thread) ? lastPulls.reads : []);
    let left = thread.pullRequests.length;
    await Promise.all(thread.pullRequests.map(async (pr) => {
      const cacheKey = pullRequestReadKey({ thread, pr });
      const saved = recentPullRequest(cacheKey);
      const result = saved?.fresh && !info.refetching ? saved.value
        : await loadPullRequestPanel(thread, pr, "description", null, cacheKey).catch((): PullRequestPanelLoad => ({ error: "internal" }));
      if (info.signal.aborted) return;
      const held = pulls.get(pr.url);
      const panel = result.panel ?? (hidesPanel(result) ? undefined : held?.panel ?? saved?.value.panel ?? undefined);
      pulls.set(pr.url, result.panel ? { panel: result.panel, staleSince: null }
        : { panel, failure: result, staleSince: held?.staleSince ?? Date.now() });
      left -= 1;
      if (left > 0) show({ thread: threadKey(thread), reads: new Map(pulls) });
    }));
    lastPulls = { thread: threadKey(thread), reads: pulls };
    return lastPulls;
  });
  const query = computed(() => online() && props.thread.issues.length > 0
    ? JSON.stringify([threadKey(props.thread), props.thread.issues.map((issue) => issue.url)]) : null);
  let lastIssues: Details | undefined;
  const issueDetails = progressiveResource<Details>(query, async (_key, info, show) => {
    const thread = props.thread;
    const issues = new Map<string, IssueLoad>(lastIssues?.thread === threadKey(thread) ? lastIssues.issues : []);
    let left = thread.issues.length;
    await Promise.all(thread.issues.map(async (issue) => {
      const cacheKey = issueReadKey({ thread, issue });
      const saved = recentIssue(cacheKey);
      const value = saved?.fresh && !info.refetching ? saved.value
        : await loadIssue(thread, issue, cacheKey).catch((): IssueLoad => ({ error: "failed" }));
      if (info.signal.aborted) return;
      issues.set(issue.url, value);
      left -= 1;
      if (left > 0) show({ thread: threadKey(thread), issues: new Map(issues) });
    }));
    lastIssues = { thread: threadKey(thread), issues };
    return lastIssues;
  });
  const currentIssues = () => {
    const result = issueDetails();
    return result?.thread === threadKey(props.thread) ? result.issues : undefined;
  };
  const currentPulls = () => {
    const result = pullDetails();
    return result?.thread === threadKey(props.thread) ? result.reads : undefined;
  };
  const refreshing = () => pullDetails.loading() || issueDetails.loading();
  const staleSince = () => {
    const pulls = currentPulls();
    const failed = props.thread.pullRequests.map((pr) => pulls?.get(pr.url)?.staleSince).filter((value): value is number => typeof value === "number");
    return failed.length ? Math.min(...failed) : null;
  };
  const refresh = () => {
    if (pullQuery()) void pullDetails.refetch();
    if (query()) void issueDetails.refetch();
  };
  const pulls = computed(() => baseFirst(props.thread.pullRequests));
  const repositories = () => new Set(props.thread.pullRequests.map((pr) => `${pr.host}/${pr.repository}`)).size > 1;
  const empty = () => props.thread.pullRequests.length === 0 && props.thread.issues.length === 0;
  const canManage = () => canManageLinks(props.thread);
  return (
    <View class="@container min-h-0 min-w-0 flex-1" testID="linked-items">
      <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="pb-2" {...keptScroll(() => `linked:${threadKey(props.thread)}`)}>
        <SectionHead label={t("forge.pullRequests")} count={props.thread.pullRequests.length} addLabel={t("pr.link")}
          addTestID="linked-add-pr" canAdd={canManage()} onAdd={() => showPullRequests(props.thread)}
          extra={<If when={!empty()}>
            <RefreshButton testID="linked-refresh" refreshing={refreshing()} staleSince={staleSince()}
              offline={!online()} onPress={refresh} />
          </If>} />
        <If when={props.thread.pullRequests.length} else={<Note text={t("linked.noPullRequests")} testID={empty() ? "linked-items-empty" : undefined} />}>
          <Each of={pulls()} key={(pr) => pr.url}>
            {(pr, index) => (
              <PullRow thread={props.thread} pr={pr()} repository={repositories()} read={currentPulls()?.get(pr().url)}
                rail={stackedOn(pulls()[index() - 1], pr())} />
            )}
          </Each>
        </If>
        <SectionHead label={t("issue.issues")} count={props.thread.issues.length} addLabel={t("issue.link")}
          addTestID="linked-add-issue" canAdd={canManage()} onAdd={() => showIssues(props.thread)} />
        <If when={props.thread.issues.length} else={<Note text={t("linked.noIssues")} />}>
          <Each of={props.thread.issues} key={(issue) => issue.url}>
            {(issue) => <IssueRow thread={props.thread} issue={issue()} data={currentIssues()?.get(issue().url)} />}
          </Each>
        </If>
      </Scroll>
    </View>
  );
}
