import { computed, List, openUrl, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { joinParts, tn } from "../../i18n/format";
import { task } from "../../lib/reactive";
import { copyText, reportAsync } from "../../shared/feedback";
import { openIssue, openPullRequest } from "../../shared/panes";
import { canManageLinks, isOnline, threadKey } from "../../store/session";
import { unlinkIssue, unlinkPullRequest } from "../../store/threads";
import type { PullRequestView, ThreadIssueView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Segmented } from "../../ui/Segmented";
import { Pressable } from "../../ui/Pressable";
import type { Tone } from "../../ui/styles";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { issueError, showIssues } from "../thread/Issues";
import { prState, pullRequestIcon, pullRequestTone, showPullRequests } from "../thread/PullRequests";
import { loadPanel, pullRequestStatus, WatchButton } from "./PullRequestPanel";
import { issueStateName, useIssueDetail } from "./IssuePanel";

type Link = ThreadIssueView | PullRequestView;

function LinkRow(props: { thread: ThreadView; link: Link; title: string; subtitle: string; status?: string; closed?: boolean; icon: IconName; tone: Tone }) {
  const issue = () => "key" in props.link;
  const pr = () => "number" in props.link ? props.link : null;
  const options = () => issue() ? t("issue.options") : t("pr.options");
  const id = () => "key" in props.link
    ? `issue-${props.link.key.scope}-${props.link.key.key}`
    : `pr-${props.link.repository}-${props.link.number}`;
  const unlink = task(async () => {
    if (!canManageLinks(props.thread)) return;
    const link = props.link;
    if ("key" in link) {
      const result = await unlinkIssue(props.thread, link).catch(() => ({ error: "failed" as const }));
      const error = result.error;
      if (error) showToast(() => issueError(error), { tone: "error" });
    } else {
      await reportAsync(unlinkPullRequest(props.thread, link));
    }
  });
  function open() {
    const link = props.link;
    if ("key" in link) openIssue(props.thread, link);
    else openPullRequest(props.thread, link);
  }
  return (
    <View class="h-[70px] min-w-0 flex-row items-center gap-1 rounded-(--radius-row) pl-2 pr-1 hover:bg-surface-2">
      <Pressable shape="fill" label={joinParts([props.title, props.subtitle])} onPress={open}>
        <Icon name={props.icon} tone={props.tone} size={16} />
        <View class="min-w-0 flex-1 gap-0.5 pl-1">
          <Txt weight="medium" lines={1}>{props.title}</Txt>
          <Txt tone="3" size="small" lines={1}>{props.subtitle}</Txt>
          <If when={props.status}>{(status) => <Txt tone="3" size="small" lines={1}>{status()}</Txt>}</If>
        </View>
      </Pressable>
      <If when={pr()}>
        {(link) => <WatchButton thread={props.thread} pr={link()} closed={props.closed === true} />}
      </If>
      <Menu label={options()} align="end" trigger={<MenuIconTrigger icon="more" testID={`linked-options-${id()}`} />}>
        <MenuItem label={t("pr.openOnGitHub")} icon="external" onSelect={() => void openUrl(props.link.url)} />
        <MenuItem label={issue() ? t("issue.copyLink") : t("pr.copyLink")} icon="copy" onSelect={() => copyText(props.link.url)} />
        <MenuSeparator />
        <MenuItem label={issue() ? t("issue.unlink") : t("pr.unlink")} testID="linked-unlink"
          disabled={!canManageLinks(props.thread) || unlink.busy()} onSelect={() => void unlink()} />
      </Menu>
    </View>
  );
}

function IssueRow(props: { thread: ThreadView; issue: ThreadIssueView }) {
  const data = useIssueDetail(props);
  const detail = data.detail;
  function subtitle() {
    const state = detail()?.state;
    const error = data.failure();
    const reference = `${props.issue.key.scope} ${props.issue.displayKey}`;
    if (error) return t("issue.reference", { reference, state: issueError(error) });
    return state ? t("issue.reference", { reference, state: issueStateName(state) }) : reference;
  }
  return <LinkRow thread={props.thread} link={props.issue} title={detail()?.title ?? props.issue.title}
    status={detail() ? [...(detail()?.assignees ?? []), tn("issue.commentCount", detail()?.commentCount ?? 0)].join(" · ") : undefined}
    subtitle={subtitle()} icon="info" tone={detail()?.state.category === "open" ? "success" : "3"} />;
}

function PullRow(props: { thread: ThreadView; pr: PullRequestView }) {
  const data = loadPanel(props, () => "checks", () => null);
  const current = () => data()?.panel ?? props.pr;
  function status() {
    if (data()?.error) return t("pr.loadFailed");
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

function LinkedItem(props: { thread: ThreadView; link: Link }) {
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
      <If when={issue()}>{(item) => <IssueRow thread={props.thread} issue={item()} />}</If>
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
  positions.delete(key);
  positions.set(key, position);
  if (positions.size > 50) {
    const first = positions.keys().next().value;
    if (first) positions.delete(first);
  }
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
    return [...prs, ...issues];
  });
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
            <List each={links()} keyExtractor={(link) => `${threadKey(props.thread)}:${link.url}`}
              contentOffset={{ y: position.offsets[scope()] }}
              onScroll={({ offset }) => { position.offsets[scope()] = Math.max(0, offset.y); }}
              class="min-h-0 flex-1" contentClass="pb-2" estimatedItemSize={70}>
              {(link) => (
                <Each of={[link()]} key={(item) => item.url}>
                  {(item) => <LinkedItem thread={props.thread} link={item()} />}
                </Each>
              )}
            </List>
          )}
        </Each>
      </If>
      <View class="shrink-0 flex-row flex-wrap items-center justify-end gap-1 border-t border-line-1 px-2 py-1.5">
        <If when={props.thread.pullRequests.length > 0}>
          <Txt size="small" tone="3" grow shrink lines={1} testID="linked-open-count">
            {t("pr.linkedSummary", { open: props.thread.pullRequests.filter((pr) => pr.state === "open").length,
              count: props.thread.pullRequests.length })}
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
