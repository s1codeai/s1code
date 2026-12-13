import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { loadForgeIssue, loadForgeIssueComments, loadForgePullRequest } from "../../store/forge";
import { currentThread, openThread, startNewThread, startNewThreadFromIssue } from "../../store/selection";
import { allThreads, canManageLinks, threadOf, workspacesIn } from "../../store/session";
import { composerDrafts, linkPullRequest } from "../../store/threads";
import type { ForgeTargetView, PullRequestCheckoutMode } from "../../store/types";
import { task } from "../../lib/reactive";
import { draftsChanged } from "../../shared/drafts";
import { reportAsync } from "../../shared/feedback";
import { Button } from "../../ui/Button";
import { Menu, MenuItem, MenuTrigger, SubMenu } from "../../ui/Menu";
import { canOpenPullRequestThread, openPullRequestThread } from "../newthread/PullRequestThreadDialog";
import { IssueDetail } from "./IssueDetail";
import { IssueLinkButton, IssueLinkMenu, LinkedThreadsButton, useLinkedForgeThreads } from "./LinkedThreads";
import { addToComposer, useThreadPullRequestActions } from "./PullRequestActions";
import { PullRequestDetail } from "./PullRequestDetail";
import { reviewEntryKey, type ReviewEntry } from "./targets";
import { forgeWritable } from "./writes";

function sameRepository(thread: NonNullable<ReturnType<typeof currentThread>>, target: ForgeTargetView) {
  return thread.envId === target.envId && thread.projectId === target.projectId;
}

export function ForgeDetail(props: {
  entry: ReviewEntry;
  onMaximize: () => void;
  revision: number;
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
  const linkTarget = () => {
    const thread = currentThread();
    return thread && sameRepository(thread, props.entry.target) && canManageLinks(thread) && !editablePR() ? thread : undefined;
  };
  const linkable = () => allThreads().filter((thread) => sameRepository(thread, props.entry.target) && canManageLinks(thread)
    && !thread.pullRequests.some((pr) => pr.url.toLowerCase() === props.entry.url.toLowerCase()));
  const itemThread = () => counterpart()?.thread ?? linkTarget();
  const link = task(async (thread: NonNullable<ReturnType<typeof currentThread>>) => {
    if (canManageLinks(thread)) await reportAsync(linkPullRequest(thread, props.entry.url));
  });
  const openCheckout = (mode: PullRequestCheckoutMode) => {
    const workspace = project();
    if (workspace) openPullRequestThread(workspace, props.entry.url, mode);
  };

  const threadCount = () => <LinkedThreadsButton count={linked().length} url={props.entry.url} />;
  const localCheckout = () => {
    const thread = currentThread();
    const status = thread && sameRepository(thread, props.entry.target) && !thread.worktreePath ? thread.gitStatus : undefined;
    return status ? t("forge.checkoutLocalStatus", {
      branch: status.branch ?? t("envbar.detached"),
      status: status.dirtyFiles ? t("forge.checkoutDirty") : t("forge.checkoutClean"),
    }) : t("forge.checkoutLocalDetail");
  };
  const checkout = () => (
    <If when={canOpenPullRequestThread(project())}>
      <Menu label={t("forge.checkout")} align="end" width="action"
        trigger={<MenuTrigger variant="control" icon="branch" label={t("forge.checkout")} testID="forge-start-thread" />}>
        <MenuItem compact label={t("forge.checkoutWorktree")} description={t("forge.checkoutWorktreeDetail")} icon="branch" testID="forge-checkout-worktree" onSelect={() => openCheckout("worktree")} />
        <MenuItem compact label={t("forge.checkoutLocal")} description={localCheckout()} icon="folder" testID="forge-checkout-local" onSelect={() => openCheckout("local")} />
      </Menu>
    </If>
  );

  const handoff = (message: string) => {
    const thread = editablePR()?.thread ?? linkTarget();
    if (thread) {
      openThread(thread.threadId, thread.envId);
      addToComposer(thread, message);
    } else {
      const workspace = project();
      if (!workspace) return;
      startNewThread({ envId: workspace.envId, projectId: workspace.projectId });
      const key = composerDrafts.newThreadKey(workspace.envId);
      const saved = composerDrafts.text(key).trimEnd();
      composerDrafts.setText(key, saved ? `${saved}\n\n${message}` : message);
      draftsChanged();
    }
  };
  const pullRequest = (target?: ReturnType<typeof editablePR>) => (
    <PullRequestDetail target={props.entry.target} onMaximize={props.onMaximize} allowWrite handoff={handoff} onChanged={props.onChanged}
      stackMerge={Boolean(target?.pr.stackKind || props.entry.row?.stackNumber)}
      url={props.entry.url} title={props.entry.title} author={props.entry.row?.author ?? undefined}
      updatedAt={props.entry.row?.updatedAt ?? undefined} additions={props.entry.row?.additions ?? undefined}
      deletions={props.entry.row?.deletions ?? undefined} labels={props.entry.row?.labels} scopeKey={reviewEntryKey(props.entry)}
      readKey={() => JSON.stringify([props.entry.target, props.revision, props.entry.row?.headSha, props.entry.row?.pullRequestState, target?.pr.syncedAt, target?.pr.state, target?.pr.isDraft])}
      read={(section, cursor) => loadForgePullRequest(props.entry.target, section, cursor)}
      useActions={target && ((state) => useThreadPullRequestActions({
        get thread() { return editablePR()?.thread ?? target.thread; },
        get pr() { return editablePR()?.pr ?? target.pr; },
        context: "page",
        onChanged: props.onChanged,
      }, state))}
      slots={{
        actions: threadCount, afterPrimary: checkout,
        linkMenu: () => <If when={!editablePR() && linkable().length}>
          <SubMenu label={t("review.linkToThread")} icon="pull-request" testID="pr-link-thread">
            <Each of={linkable()} key={(thread) => thread.threadId}>
              {(thread) => <MenuItem label={thread().title} disabled={link.busy()} onSelect={() => void link(thread())} />}
            </Each>
          </SubMenu>
        </If>,
      }} />
  );

  return (
    <View class="min-h-0 min-w-0 flex-1" testID="forge-detail">
      <If when={props.entry.kind === "pullRequests"} else={
        <IssueDetail target={props.entry.target} envId={props.entry.target.envId} reference={t("forge.crumb", { repository: props.entry.target.repository, key: t("pr.number", { number: props.entry.target.number }) })}
          title={props.entry.title} url={props.entry.url} updatedAt={props.entry.row?.updatedAt ?? undefined}
          readKey={() => reviewEntryKey(props.entry)} read={() => loadForgeIssue(props.entry.target)}
          loadOlder={(cursor) => loadForgeIssueComments(props.entry.target, cursor)} writable={forgeWritable(props.entry.target.envId)}
          onStateChanged={props.onChanged}
          onPullRequest={(pr) => props.onPullRequestLink(pr.url, pr.title, props.entry.target)}
          slots={{ actions: () =>
            <>
              {threadCount()}
              <If when={itemThread()} else={<IssueLinkMenu url={props.entry.url}
                candidates={allThreads().filter((thread) => sameRepository(thread, props.entry.target) && canManageLinks(thread))} />}>
                {(thread) => <IssueLinkButton thread={thread()} url={props.entry.url} />}
              </If>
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
