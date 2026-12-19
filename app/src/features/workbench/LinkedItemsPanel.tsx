import { Canvas, computed, List, openUrl, signal, token, View } from "nsh";
import { t } from "nsh/i18n";
import { joinParts, tn } from "../../i18n/format";
import { rememberRecent } from "../../lib/collections";
import { progressiveResource } from "../../lib/snapshot";
import { task } from "../../lib/reactive";
import { copyText, report, reportAsync } from "../../shared/feedback";
import { openIssue, openPullRequest } from "../../shared/panes";
import { canManageLinks, isOnline, threadKey } from "../../store/session";
import { recentIssue } from "../../store/forge";
import { loadIssue, unlinkIssue, unlinkPullRequest } from "../../store/threads";
import type { IssueLoad, PullRequestView, ThreadIssueView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Segmented } from "../../ui/Segmented";
import { Pressable } from "../../ui/Pressable";
import type { Tone } from "../../ui/styles";
import { pressedSlot } from "../../ui/failure";
import { Txt } from "../../ui/Txt";
import { issueError, showIssues } from "../thread/Issues";
import { prState, pullRequestIcon, pullRequestTone, showPullRequests } from "../thread/PullRequests";
import { loadPanel, pullRequestStatus } from "./PullRequestPanel";
import { PullRequestWatchItem } from "../forge/PullRequestActions";
import { failureMessage, pausedUntil } from "../forge/failures";
import { issueStatus } from "../forge/IssueStatus";
import { ageOf } from "../forge/PullRequestContent";
import { issueReadKey, issueStateName } from "./IssuePanel";
import { scrollbarTheme } from "../../ui/scrollbar";

type Link = ThreadIssueView | PullRequestView;

const sources: Record<NonNullable<Link["source"]>, () => string> = {
  manual: () => t("review.linkManual"),
  created: () => t("review.linkCreated"),
  agent: () => t("review.linkAgent"),
  stack: () => t("review.linkStack"),
  stackDismissed: () => t("review.dismissedStack"),
};

function WatchingMark() {
  return <Canvas class="size-3.5 shrink-0" accessibilityLabel={t("pr.watching")} testID="linked-watching" draw={(context) => {
    context.strokeStyle = token("fg-3");
    context.lineWidth = 1.2;
    context.beginPath();
    context.moveTo(1, 7);
    context.quadraticCurveTo(7, -1, 13, 7);
    context.quadraticCurveTo(7, 15, 1, 7);
    context.stroke();
    context.beginPath();
    context.arc(7, 7, 1.6, 0, 2 * Math.PI);
    context.stroke();
  }} />;
}


function LinkRow(props: { thread: ThreadView; link: Link; title: string; subtitle: string; status?: string; closed?: boolean; icon: IconName; tone: Tone }) {
  const issue = () => "key" in props.link;
  const pr = () => "number" in props.link ? props.link : null;
  const subtitle = () => {
    const source = props.link.source;
    return source ? joinParts([props.subtitle, sources[source]()]) : props.subtitle;
  };
  const options = () => issue() ? t("issue.options") : t("pr.options");
  const id = () => "key" in props.link
    ? `issue-${props.link.key.scope}-${props.link.key.key}`
    : `pr-${props.link.repository}-${props.link.number}`;
  const unlink = task(async () => {
    if (!canManageLinks(props.thread)) return;
    const link = props.link;
    if ("key" in link) {
      const slot = pressedSlot();
      const result = await unlinkIssue(props.thread, link).catch(() => ({ error: "failed" as const }));
      const error = result.error;
      if (error) report({ ok: false }, () => issueError(error), slot);
    } else {
      await reportAsync(unlinkPullRequest(props.thread, link));
    }
  });
  function open() {
    const link = props.link;
    if ("key" in link) openIssue(props.thread, link);
    else openPullRequest(props.thread, link);
  }
  const unlinkLabel = () => {
    if (issue()) return t("issue.unlink");
    return pr()?.source === "stack" ? t("review.dismissStack") : t("pr.unlink");
  };
  const rowMenu = () => (
    <>
      <MenuItem label={t("pr.openOnGitHub")} icon="external" onSelect={() => void openUrl(props.link.url)} />
      <MenuItem label={issue() ? t("issue.copyLink") : t("pr.copyLink")} icon="copy" onSelect={() => copyText(props.link.url)} />
      <If when={pr()}>
        {(link) => <PullRequestWatchItem thread={props.thread} pr={link()} closed={props.closed === true} />}
      </If>
      <MenuSeparator />
      <MenuItem label={unlinkLabel()} testID="linked-unlink" destructive
        disabled={!canManageLinks(props.thread) || unlink.busy()} onSelect={() => void unlink()} />
    </>
  );
  return (
    <View style={{ marginLeft: Math.min(pr()?.stackDepth ?? 0, 4) * 10 }} class="h-[70px] min-w-0 flex-row items-center gap-1 rounded-(--radius-row) pl-2 pr-1 hover:bg-surface-2">
      <Pressable shape="fill" label={joinParts([props.title, subtitle()])} onPress={open}>
        <Icon name={props.icon} tone={props.tone} size={16} />
        <View class="min-w-0 flex-1 gap-0.5 pl-1">
          <Txt weight="medium" lines={1}>{props.title}</Txt>
          <Txt tone="3" size="small" lines={1}>{subtitle()}</Txt>
          <If when={props.status}>{(status) => <Txt tone="3" size="small" lines={1}>{status()}</Txt>}</If>
        </View>
      </Pressable>
      <If when={pr()?.watching}>
        <WatchingMark />
      </If>
      <Menu label={options()} align="end" trigger={<MenuIconTrigger icon="more" testID={`linked-options-${id()}`} />}>
        {rowMenu()}
      </Menu>
    </View>
  );
}

function IssueRow(props: { thread: ThreadView; issue: ThreadIssueView; data?: IssueLoad }) {
  const detail = () => props.data?.detail;
  function subtitle() {
    const state = detail()?.state;
    const error = props.data?.error;
    const reference = `${props.issue.key.scope} ${props.issue.displayKey}`;
    const retryAt = props.data?.retryAt;
    if (error) return t("issue.reference", { reference, state: retryAt ? pausedUntil(retryAt, props.issue.key.host) : issueError(error) });
    return state ? t("issue.reference", { reference, state: issueStateName(state) }) : reference;
  }
  return <LinkRow thread={props.thread} link={props.issue} title={detail()?.title ?? props.issue.title}
    status={detail() ? [...(detail()?.assignees ?? []), tn("issue.commentCount", detail()?.commentCount ?? 0)].join(" · ") : undefined}
    subtitle={subtitle()} icon={issueStatus(detail()?.state).icon} tone={issueStatus(detail()?.state).tone} />;
}

function PullRow(props: { thread: ThreadView; pr: PullRequestView }) {
  const data = loadPanel(props, () => "checks", () => null);
  const current = () => data()?.panel ?? props.pr;
  function status() {
    if (current().state === "merged" || current().state === "closed") return undefined;
    const failure = data.failure();
    if (failure) return failureMessage(failure, props.pr);
    if (data.error()) return t("pr.loadFailed");
    if (data.loading() && !props.pr.checksState && !props.pr.reviewDecision) return t("pr.loading");
    const kind = props.pr.stackKind;
    const summary = pullRequestStatus(current());
    if (!kind) return summary;
    const position = (props.pr.stackDepth ?? 0) + 1;
    return [kind === "native" ? t("pr.stackPosition", { position }) : t("pr.chainPosition", { position }), summary].join(" · ");
  }
  return <LinkRow thread={props.thread} link={props.pr} icon={pullRequestIcon(current())} tone={pullRequestTone(current())}
    title={current().title ?? t("pr.number", { number: props.pr.number })} status={status()}
    closed={current().state === "closed" || current().state === "merged"}
    subtitle={t("pr.reference", { repository: props.pr.repository, number: props.pr.number, state: prState(current()) })} />;
}

function LinkedItem(props: { thread: ThreadView; link: Link; issueData?: IssueLoad }) {
  const issue = () => "key" in props.link ? props.link : null;
  const pr = () => "number" in props.link ? props.link : null;
  const first = () => (issue() ? props.thread.issues[0] : props.thread.pullRequests[0])?.url === props.link.url;
  return (
    <View class="px-1.5">
      <If when={first()}>
        <View class="flex-row items-center gap-1.5 px-2 pb-1 pt-3">
          <Txt size="small" weight="medium" tone="2">{issue() ? t("issue.issues") : t("forge.pullRequests")}</Txt>
          <Txt size="small" tone="3" tabular>{issue() ? props.thread.issues.length : props.thread.pullRequests.length}</Txt>
        </View>
      </If>
      <If when={issue()}>{(item) => <IssueRow thread={props.thread} issue={item()} data={props.issueData} />}</If>
      <If when={pr()}>{(item) => <PullRow thread={props.thread} pr={item()} />}</If>
    </View>
  );
}

type Filter = "all" | "pr" | "issues";
type LinkPosition = { filter: Filter; offsets: Record<Filter, number> };
const positions = new Map<string, LinkPosition>();

function linkPosition(thread: ThreadView) {
  const key = threadKey(thread);
  const saved = positions.get(key);
  const position: LinkPosition = saved ?? { filter: "all", offsets: { all: 0, pr: 0, issues: 0 } };
  rememberRecent(positions, key, position, 50);
  return position;
}

export function LinkedItemsPanel(props: { thread: ThreadView }) {
  const position = linkPosition(props.thread);
  const filter = signal<Filter>(position.filter);
  const both = () => props.thread.pullRequests.length > 0 && props.thread.issues.length > 0;
  const active = () => both() ? filter() : "all";
  const links = computed(() => {
    const prs = active() === "issues" ? [] : props.thread.pullRequests;
    const issues = active() === "pr" ? [] : props.thread.issues;
    return [...issues, ...prs];
  });
  const query = computed(() => isOnline(props.thread.envId) && props.thread.issues.length > 0
    ? JSON.stringify([threadKey(props.thread), props.thread.issues.map((issue) => issue.url)]) : null);
  type Details = { key: string; issues: Map<string, IssueLoad>; syncedAt: string };
  const issueDetails = progressiveResource<Details>(query, async (key, info, show) => {
    const thread = props.thread;
    const issues = new Map<string, IssueLoad>();
    const page = () => ({ key, issues, syncedAt: new Date().toISOString() });
    await Promise.all(thread.issues.map(async (issue) => {
      const cacheKey = issueReadKey({ thread, issue });
      const saved = recentIssue(cacheKey);
      const value = saved?.fresh ? saved.value : await loadIssue(thread, issue, cacheKey).catch((): IssueLoad => ({ error: "failed" }));
      if (info.signal.aborted) return;
      issues.set(issue.url, value);
      if (issues.size < thread.issues.length) show(page());
    }));
    return page();
  });
  const currentIssues = () => {
    const result = issueDetails();
    return result?.key === query() ? result : undefined;
  };
  const summary = () => {
    const prs = props.thread.pullRequests;
    const issues = props.thread.issues;
    const loaded = currentIssues();
    const states = issues.map((issue) => loaded?.issues.get(issue.url)?.detail?.state);
    const open = prs.filter((pr) => pr.state === "open").length + states.filter((state) => state?.category === "open").length;
    const count = prs.length + issues.length;
    const syncedAt = prs.map((pr) => pr.syncedAt ?? "").concat(states.some(Boolean) ? loaded?.syncedAt ?? "" : "").sort().at(-1);
    const time = ageOf(syncedAt);
    const sync = time === t("time.justNow") ? t("pr.syncedJustNow") : t("pr.syncedAt", { time });
    const ready = prs.every((pr) => !!pr.state) && states.every(Boolean);
    return [ready ? t("pr.linkedSummary", { open, count }) : t("forge.linkedPendingCount", { count }), time ? sync : ""].filter(Boolean).join(" · ");
  };
  return (
    <View class="min-h-0 min-w-0 flex-1" testID="linked-items">
      <If when={both()}>
        <View class="items-start px-3 pt-3">
          <Segmented<Filter> value={active()} label={t("workbench.linked")}
            options={[
              { value: "all", label: t("sidebar.show.all"), testID: "linked-filter-all" },
              { value: "pr", label: t("forge.pullRequests"), testID: "linked-filter-pr" },
              { value: "issues", label: t("issue.issues"), testID: "linked-filter-issues" },
            ]}
            onChange={(value) => { position.filter = value; filter.set(value); }} />
        </View>
      </If>
      <If when={!isOnline(props.thread.envId)}>
        <View class="px-3 pt-2"><Txt size="small" tone="3">{t("workbench.linkedOffline")}</Txt></View>
      </If>
      <If when={links().length} else={
        <View class="min-h-0 flex-1 items-center justify-center gap-2 px-5" testID="linked-items-empty">
          <Icon name="pull-request" size={18} tone="3" />
          <Txt tone="3" size="small">{t("workbench.linkedEmpty")}</Txt>
        </View>
      }>
        <Each of={[active()]} key={(value) => value}>
          {(scope) => (
            <List scrollbar={scrollbarTheme} smoothWheel each={links()} keyExtractor={(link) => `${threadKey(props.thread)}:${link.url}`}
              contentOffset={{ y: position.offsets[scope()] }}
              onScroll={({ offset }) => { position.offsets[scope()] = Math.max(0, offset.y); }}
              class="min-h-0 flex-1" contentClass="pb-2" estimatedItemSize={70}>
              {(link) => (
                <Each of={[link()]} key={(item) => item.url}>
                  {(item) => <LinkedItem thread={props.thread} link={item()} issueData={currentIssues()?.issues.get(item().url)} />}
                </Each>
              )}
            </List>
          )}
        </Each>
      </If>
      <View class="shrink-0 flex-row flex-wrap items-center justify-end gap-1 border-t border-line-1 px-2 py-1.5">
        <If when={props.thread.pullRequests.length > 0 || props.thread.issues.length > 0}>
          <Txt size="small" tone="3" grow shrink lines={1} testID="linked-open-count">
            {summary()}
          </Txt>
        </If>
        <Button icon="plus" label={t("issue.link")} disabled={!canManageLinks(props.thread)} testID="linked-add-issue"
          onPress={() => showIssues(props.thread)} />
        <Button icon="plus" label={t("pr.link")} disabled={!canManageLinks(props.thread)} testID="linked-add-pr"
          onPress={() => showPullRequests(props.thread)} />
      </View>
    </View>
  );
}
