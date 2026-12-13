import { computed, resource, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { loadForgeIssue, loadForgeIssueComments, loadForgePullRequest } from "../../store/forge";
import { currentThread, startNewThreadFromIssue } from "../../store/selection";
import { canManageLinks, canWriteSourceControl, isOnline, threadOf, workspacesIn } from "../../store/session";
import { linkPullRequest, setIssueState } from "../../store/threads";
import type { ForgeEntryView, ForgeTargetView, PullRequestChecksState, PullRequestCheckoutMode } from "../../store/types";
import { task } from "../../lib/reactive";
import { reportAsync } from "../../shared/feedback";
import { Button } from "../../ui/Button";
import { Menu, MenuItem, MenuTrigger } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { canOpenPullRequestThread, openPullRequestThread } from "../newthread/PullRequestThreadDialog";
import { checksStateLabel } from "../workbench/pullRequestStatus";
import { ForgePopup } from "./Controls";
import { IssueDetail } from "./IssueDetail";
import { LinkedThreadsButton, useLinkedForgeThreads } from "./LinkedThreads";
import { useThreadPullRequestActions } from "./PullRequestActions";
import { PullRequestRows } from "./PullRequestContent";
import { PullRequestDetail } from "./PullRequestDetail";
import { reviewEntryKey, type ReviewEntry } from "./targets";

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
        {(panel) => <Scroll class="min-h-0 shrink" contentClass="gap-2 px-4 py-3">
          <PullRequestRows section="checks" panel={panel()} />
        </Scroll>}
      </If>
    </View>
  );
}

function sameRepository(thread: NonNullable<ReturnType<typeof currentThread>>, target: ForgeTargetView) {
  return thread.envId === target.envId && thread.projectId === target.projectId;
}

export function ForgeDetail(props: {
  entry: ReviewEntry;
  onMaximize: () => void;
  onPullRequestLink: (url: string, title: string, context: ForgeTargetView) => void;
  onChanged: () => void;
}) {
  const project = () => workspacesIn(props.entry.target.envId).find((project) => project.projectId === props.entry.target.projectId);
  const linked = useLinkedForgeThreads(() => props.entry.kind, () => props.entry.target);
  const counterpart = computed(() => {
    const threads = linked().map((link) => ({ link, thread: threadOf(link.id, link.envId) }));
    const current = currentThread();
    return threads.find(({ thread }) => thread && !thread.archived && current && thread.threadId === current.threadId && thread.envId === current.envId)
      ?? threads.find(({ thread }) => thread && !thread.archived && sameRepository(thread, props.entry.target));
  });
  const editablePR = () => {
    const match = counterpart();
    const thread = match?.thread;
    const pr = thread?.pullRequests.find((item) => item.url === match?.link.url);
    return thread && pr ? { thread, pr } : undefined;
  };
  const writableIssue = () => {
    const match = counterpart();
    const thread = match?.thread;
    const issue = thread?.issues.find((item) => item.url === match?.link.url);
    return thread && issue && canWriteSourceControl(thread) ? { thread, issue } : undefined;
  };
  const linkTarget = () => {
    const thread = currentThread();
    return thread && sameRepository(thread, props.entry.target) && canManageLinks(thread) && !editablePR() ? thread : undefined;
  };
  const link = task(async () => {
    const thread = linkTarget();
    if (thread) await reportAsync(linkPullRequest(thread, props.entry.url));
  });
  const openCheckout = (mode: PullRequestCheckoutMode) => {
    const workspace = project();
    if (workspace) openPullRequestThread(workspace, props.entry.url, mode);
  };

  const threadCount = () => <LinkedThreadsButton count={linked().length} url={props.entry.url} />;
  const checkout = () => (
    <If when={canOpenPullRequestThread(project())}>
      <Menu label={t("forge.checkout")} align="end"
        trigger={<MenuTrigger variant="control" icon="branch" label={t("forge.checkout")} testID="forge-start-thread" />}>
        <MenuItem label={t("prThread.worktree")} icon="branch" testID="forge-checkout-worktree" onSelect={() => openCheckout("worktree")} />
        <MenuItem label={t("prThread.local")} icon="folder" testID="forge-checkout-local" onSelect={() => openCheckout("local")} />
      </Menu>
    </If>
  );

  const pullRequest = (target?: ReturnType<typeof editablePR>) => (
    <PullRequestDetail target={props.entry.target} onMaximize={props.onMaximize} envId={props.entry.target.envId} repository={props.entry.target.repository} number={props.entry.target.number}
      url={props.entry.url} title={props.entry.title} author={props.entry.row?.author ?? undefined}
      updatedAt={props.entry.row?.updatedAt ?? undefined} additions={props.entry.row?.additions ?? undefined}
      deletions={props.entry.row?.deletions ?? undefined} labels={props.entry.row?.labels} scopeKey={reviewEntryKey(props.entry)}
      readKey={() => JSON.stringify([props.entry.target, target?.pr.syncedAt, target?.pr.state, target?.pr.isDraft])}
      read={(section, cursor) => loadForgePullRequest(props.entry.target, section, cursor)}
      useActions={target && ((state) => useThreadPullRequestActions({
        get thread() { return editablePR()?.thread ?? target.thread; },
        get pr() { return editablePR()?.pr ?? target.pr; },
        context: "page",
        onChanged: props.onChanged,
      }, state))}
      slots={{
        actions: threadCount, afterPrimary: checkout,
        linkMenu: () => <If when={linkTarget()}>
          <MenuItem label={t("forge.linkToCurrentThread")} icon="pull-request" disabled={link.busy()} onSelect={() => void link()} />
        </If>,
      }} />
  );

  return (
    <View class="min-h-0 min-w-0 flex-1" testID="forge-detail">
      <If when={props.entry.kind === "pullRequests"} else={
        <IssueDetail envId={props.entry.target.envId} reference={t("forge.crumb", { repository: props.entry.target.repository, key: t("pr.number", { number: props.entry.target.number }) })}
          title={props.entry.title} url={props.entry.url} updatedAt={props.entry.row?.updatedAt ?? undefined}
          readKey={() => reviewEntryKey(props.entry)} read={() => loadForgeIssue(props.entry.target)}
          loadOlder={(cursor) => loadForgeIssueComments(props.entry.target, cursor)} writable={Boolean(writableIssue())}
          setState={(state) => {
            const match = writableIssue();
            return match ? setIssueState(match.thread, match.issue, state) : Promise.resolve({ error: "readOnly" });
          }} onStateChanged={props.onChanged}
          onPullRequest={(pr) => props.onPullRequestLink(pr.url, pr.title, props.entry.target)}
          slots={{ actions: () =>
            <>
              {threadCount()}
              <If when={canOpenPullRequestThread(project())}>
                <Button label={t("forge.startThread")} icon="new-chat" size="small" testID="forge-start-thread" onPress={() => {
                  const target = project();
                  if (target) startNewThreadFromIssue(target, props.entry.url);
                }} />
              </If>
            </>,
          }} />
      }>
        <If when={editablePR()} else={pullRequest()}>
          {(target) => pullRequest(target())}
        </If>
      </If>
    </View>
  );
}
