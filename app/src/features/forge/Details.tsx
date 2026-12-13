import { computed, openUrl, resource, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { linkedForgeThreads, loadForgeIssue, loadForgeIssueComments, loadForgePullRequest } from "../../store/forge";
import { openIssue, openPullRequest } from "../../shared/panes";
import { openThread, startNewThreadFromIssue } from "../../store/selection";
import { allThreads, environments, isOnline, threadOf, workspacesIn } from "../../store/session";
import type { ForgeEntryView, ForgeListKind, ForgeThreadView, PullRequestChecksState, PullRequestPanelTab } from "../../store/types";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { Txt } from "../../ui/Txt";
import { canOpenPullRequestThread, openPullRequestThread } from "../newthread/PullRequestThreadDialog";
import { issueError } from "../thread/Issues";
import { IssueBody, IssueRefreshFailure, issueStateName, useIssueRead } from "../workbench/IssuePanel";
import { checksStateLabel, PullRequestPanelContent, pullRequestPanelTabLabel, pullRequestPanelTabs } from "../workbench/PullRequestPanel";
import { machineLabel } from "./preferences";
import { ForgePopup } from "./Controls";

const checkIcons = { passing: "check-circle", failing: "alert-circle", pending: "pending" } as const;

export function ForgeChecks(props: { row: ForgeEntryView; status: PullRequestChecksState }) {
  const open = signal(false);
  return (
    <ForgePopup label={t("forge.checkSummary", { state: checksStateLabel[props.status]() })}
      icon={checkIcons[props.status]} iconOnly testID="forge-row-checks" open={open()} onOpenChange={open.set}>
      <If when={open()}>
        <Checks row={props.row} status={props.status} />
      </If>
    </ForgePopup>
  );
}

function pullReadMessage(envId: string, loading: boolean) {
  if (!isOnline(envId)) return t("pr.offline");
  return loading ? t("pr.loading") : t("pr.loadFailed");
}

function Checks(props: { row: ForgeEntryView; status: PullRequestChecksState }) {
  const online = () => isOnline(props.row.target.envId);
  const data = resource(() => online() ? props.row.target : null,
    (target) => loadForgePullRequest(target, "checks"));
  return (
    <View class="max-h-[190px] min-h-0 min-w-[250px] flex-col py-2" testID="forge-checks-popover">
      <View class="shrink-0 px-4 pt-1"><Txt weight="medium">{t("forge.checkSummary", { state: checksStateLabel[props.status]() })}</Txt></View>
      <If when={data()?.panel} else={
        <View class="min-h-0 items-start gap-2 px-4 py-3">
          <Txt tone="3" size="small">{pullReadMessage(props.row.target.envId, data.loading())}</Txt>
          <If when={!data.loading() && online()}><Button label={t("forge.retry")} onPress={() => data.refetch()} /></If>
        </View>
      }>
        {(panel) => <PullRequestPanelContent tab="checks" panel={panel()} fitContent />}
      </If>
    </View>
  );
}

function DetailActions(props: { row: ForgeEntryView; kind: ForgeListKind }) {
  const project = () => workspacesIn(props.row.target.envId).find((project) => project.projectId === props.row.target.projectId);
  const linked = computed(() => {
    allThreads();
    environments();
    return linkedForgeThreads(props.kind, props.row.target);
  });
  function openLinked(link: ForgeThreadView) {
    const thread = threadOf(link.id, link.envId);
    if (!thread || thread.archived) return;
    if (props.kind === "pullRequests") {
      const pr = thread.pullRequests.find((item) => item.url === link.url);
      if (!pr) return;
      openThread(link.id, link.envId);
      openPullRequest(thread, pr);
    } else {
      const issue = thread.issues.find((item) => item.url === link.url);
      if (!issue) return;
      openThread(link.id, link.envId);
      openIssue(thread, issue);
    }
  }
  function start() {
    const workspace = project();
    if (!workspace) return;
    if (props.kind === "pullRequests") openPullRequestThread(workspace, props.row.url);
    else startNewThreadFromIssue(workspace, props.row.url);
  }
  return (
    <View class="flex-row flex-wrap gap-1">
      <Each of={linked()} key={(thread) => `${thread.envId}/${thread.id}`}>
        {(thread) => <Button label={t("forge.openThread", { title: [thread().title, machineLabel(thread().envId)].filter(Boolean).join(" · ") })} icon="chat" wrap
          testID="forge-open-thread" variant="outline" onPress={() => openLinked(thread())} />}
      </Each>
      <Button label={t("forge.startThread")} icon="new-chat" variant="outline" testID="forge-start-thread"
        disabled={!canOpenPullRequestThread(project())} onPress={start} />
      <Button label={t("pr.openOnGitHub")} icon="external" onPress={() => void openUrl(props.row.url)} />
    </View>
  );
}

function PullDetail(props: { row: ForgeEntryView }) {
  const tab = signal<PullRequestPanelTab>("description");
  const pages = signal<(string | undefined)[]>([undefined]);
  const online = () => isOnline(props.row.target.envId);
  const key = computed(() => online() ? { target: props.row.target, tab: tab(), cursor: pages().at(-1) } : null);
  const data = resource(key, ({ target, tab, cursor }) => loadForgePullRequest(target, tab, cursor));
  const next = () => data()?.panel?.nextCursor;
  const choose = (value: PullRequestPanelTab) => {
    if (value === tab()) return;
    pages.set([undefined]);
    tab.set(value);
  };
  return (
    <>
      <Scroll horizontal scrollbar={false} class="shrink-0 border-b border-line-1" contentClass="flex-row gap-0.5 px-2 py-1">
        <Each of={pullRequestPanelTabs}>
          {(choice) => <Button label={pullRequestPanelTabLabel[choice()]()} selected={tab() === choice()}
            onPress={() => choose(choice())} />}
        </Each>
      </Scroll>
      <If when={data.loading() ? null : data()?.panel} else={
        <View class="min-h-0 items-start gap-2 px-4 py-3">
          <Txt tone="3" size="small">{pullReadMessage(props.row.target.envId, data.loading())}</Txt>
          <If when={!data.loading() && online()}><Button label={t("forge.retry")} onPress={() => data.refetch()} /></If>
        </View>
      }>
        {(panel) => <PullRequestPanelContent tab={tab()} panel={panel()} />}
      </If>
      <If when={pages().length > 1 || next()}>
        <View class="flex-row justify-end gap-1 border-t border-line-1 px-2 py-1">
          <Button label={t("pr.previousPage")} disabled={data.loading() || pages().length < 2}
            onPress={() => pages.update((values) => values.slice(0, -1))} />
          <Button label={t("pr.nextPage")} disabled={data.loading() || !next()}
            onPress={() => { const cursor = next(); if (cursor) pages.update((values) => [...values, cursor]); }} />
        </View>
      </If>
    </>
  );
}

function IssueDetail(props: { row: ForgeEntryView }) {
  const online = () => isOnline(props.row.target.envId);
  const key = computed(() => online() ? JSON.stringify(props.row.target) : null);
  const data = useIssueRead(key, () => loadForgeIssue(props.row.target));
  const unavailable = () => {
    if (!online()) return t("issue.offline");
    const error = data.failure();
    return error ? issueError(error) : t("issue.loading");
  };
  return (
    <If when={data.detail()} else={
      <View class="min-h-0 items-start gap-2 px-4 py-3">
        <Txt tone="3" size="small">{unavailable()}</Txt>
        <If when={!data.loading() && online()}><Button label={t("forge.retry")} onPress={() => data.refetch()} /></If>
      </View>
    }>
      {(detail) => (
        <>
          <View class="min-w-0 flex-row items-center gap-2 px-4 pt-2">
            <Txt grow shrink lines={1} size="small" tone="3">{issueStateName(detail().state)}</Txt>
            <IconButton icon="refresh" label={t("issue.refresh")} testID="forge-issue-refresh"
              disabled={!online() || data.loading()} onPress={() => data.refetch()} />
          </View>
          <If when={data.failure()}>{(reason) => <IssueRefreshFailure reason={reason()} />}</If>
          <IssueBody detail={detail()} refreshing={data.loading()} loadOlder={(cursor) => loadForgeIssueComments(props.row.target, cursor)} />
        </>
      )}
    </If>
  );
}

export function ForgeDetail(props: { row: ForgeEntryView; kind: ForgeListKind; onClose: () => void }) {
  return (
    <View class="min-h-0 min-w-0 flex-1" testID="forge-detail">
      <View class="gap-2 border-b border-line-1 px-4 pb-3 pt-3">
        <View class="min-w-0 flex-row items-center gap-2">
          <Txt grow shrink lines={1} tone="3" size="small">{props.row.target.repository} {t("pr.number", { number: props.row.target.number })}</Txt>
          <IconButton icon="close" label={t("common.close")} testID="forge-detail-close" onPress={props.onClose} />
        </View>
        <Txt weight="medium" lines={3}>{props.row.title}</Txt>
        <DetailActions row={props.row} kind={props.kind} />
      </View>
      <If when={props.kind === "pullRequests"} else={<IssueDetail row={props.row} />}>
        <PullDetail row={props.row} />
      </If>
    </View>
  );
}
