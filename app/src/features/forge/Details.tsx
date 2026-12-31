import { computed, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { loadForgeIssue, loadForgeIssueComments, loadForgePullRequest } from "../../store/forge";
import { currentThread, openThread, startNewThreadFromIssue } from "../../store/selection";
import { allThreadsOf, canManageLinks, threadOf, workspacesIn } from "../../store/session";
import { linkPullRequest } from "../../store/threads";
import type { ForgeTargetView, IssueStateView, PullRequestCheckoutMode } from "../../store/types";
import { task } from "../../lib/reactive";
import { addToComposer, openReviewDraft } from "./handoff";
import { reportAsync } from "../../shared/feedback";
import { threadTitle } from "../../shared/names";
import { Button } from "../../ui/Button";
import { ChoiceItem, Menu, MenuItem, MenuTrigger, SubMenu } from "../../ui/Menu";
import { canOpenPullRequestThread, openPullRequestThread } from "../newthread/PullRequestThreadDialog";
import { IssueDetail } from "./IssueDetail";
import { IssueLinkMenu, LinkedThreadsButton, OpenLinkedChat, useLinkedForgeThreads } from "./LinkedThreads";
import { useThreadPullRequestActions } from "./PullRequestActions";
import { PullRequestDetail, type KnownPullRequest } from "./PullRequestDetail";
import { reviewEntryKey, type ReviewEntry } from "./targets";
import { forgeWritable } from "./writes";

function sameRepository(thread: NonNullable<ReturnType<typeof currentThread>>, target: ForgeTargetView) {
  return thread.envId === target.envId && thread.projectId === target.projectId;
}

export function ForgeDetail(props: {
  entry: ReviewEntry;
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
  const candidates = computed(() => allThreadsOf(props.entry.target).filter(canManageLinks));
  const linkable = computed(() => {
    const url = props.entry.url.toLowerCase();
    return candidates().filter((thread) => !thread.pullRequests.some((pr) => pr.url.toLowerCase() === url));
  });
  const link = task(async (thread: NonNullable<ReturnType<typeof currentThread>>) => {
    if (canManageLinks(thread)) await reportAsync(linkPullRequest(thread, props.entry.url));
  });
  const openCheckout = (mode: PullRequestCheckoutMode, known: KnownPullRequest) => {
    const workspace = project();
    if (workspace) openPullRequestThread(workspace, props.entry.url, mode, known());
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
  const checkoutChoices = (known: KnownPullRequest) => <>
    <MenuItem compact label={t("forge.checkoutWorktree")} description={t("forge.checkoutWorktreeDetail")} icon="worktree" testID="forge-checkout-worktree" onSelect={() => openCheckout("worktree", known)} />
    <MenuItem compact label={t("forge.checkoutLocal")} description={localCheckout()} icon="folder" testID="forge-checkout-local" onSelect={() => openCheckout("local", known)} />
  </>;
  const checkout = {
    button: (known: KnownPullRequest) => <If when={canOpenPullRequestThread(project())}>
      <Menu label={t("forge.checkout")} align="end" wide
        trigger={<MenuTrigger variant="control" icon="branch" label={t("forge.checkout")} testID="forge-start-thread" />}>
        {checkoutChoices(known)}
      </Menu>
    </If>,
    menu: (known: KnownPullRequest) => <If when={canOpenPullRequestThread(project())}>
      <SubMenu icon="branch" label={t("forge.checkout")} testID="forge-start-thread">{checkoutChoices(known)}</SubMenu>
    </If>,
  };

  const handoff = (message: string) => {
    const thread = currentThread();
    const { url, target } = props.entry;
    if (thread && !thread.archived && sameRepository(thread, target)) {
      openThread(thread.threadId, thread.envId);
      addToComposer(thread, url, target.number, message);
    } else openReviewDraft(target, url, message);
  };
  const pullRequest = (target?: ReturnType<typeof editablePR>) => (
    <PullRequestDetail snapshot={target?.pr ?? (props.entry.row?.pullRequestState ? {
      state: props.entry.row.pullRequestState, isDraft: props.entry.row.draft === true,
      checksState: props.entry.row.checks,
    } : undefined)} onOpenLayer={props.onPullRequestLink} watchedHead={editablePR()?.pr.watchedHeadSha} target={props.entry.target} allowWrite handoff={handoff} onChanged={props.onChanged}
      stackMerge={Boolean(target?.pr.stackKind || props.entry.row?.stackNumber)}
      url={props.entry.url} title={props.entry.title} author={props.entry.row?.author ?? undefined}
      updatedAt={props.entry.row?.updatedAt ?? undefined} additions={props.entry.row?.additions ?? undefined}
      deletions={props.entry.row?.deletions ?? undefined} labels={props.entry.row?.labels} scopeKey={reviewEntryKey(props.entry)}
      readKey={() => JSON.stringify([props.entry.target, props.revision, props.entry.row?.headSha, props.entry.row?.pullRequestState, props.entry.row?.checks, props.entry.row?.updatedAt, editablePR()?.pr.updatedAt, editablePR()?.pr.commentCount, editablePR()?.pr.state, editablePR()?.pr.isDraft, editablePR()?.pr.watchedHeadSha])}
      read={(section, cursor, key) => loadForgePullRequest(props.entry.target, section, cursor, key)}
      useActions={target && ((state) => useThreadPullRequestActions({
        get thread() { return editablePR()?.thread ?? target.thread; },
        get pr() { return editablePR()?.pr ?? target.pr; },
        context: "page",
        onChanged: props.onChanged,
      }, state))}
      slots={{
        actions: threadCount, checkout,
        linkItem: () => <If when={untracked(() => !editablePR() && linkable().length > 0)}>
          <SubMenu label={t("review.linkToThread")} icon="link" testID="pr-link-thread">
            <Each of={linkable()} key={(thread) => thread.threadId}>
              {(thread) => <ChoiceItem label={threadTitle(thread())} disabled={link.busy()} onSelect={() => void link(thread())} />}
            </Each>
          </SubMenu>
        </If>,
      }} />
  );

  const startWork = () => {
    const workspace = project();
    if (workspace) startNewThreadFromIssue(workspace, props.entry.url);
  };
  const issue = () => {
    const chats = computed(() => linked().filter((link) => threadOf(link.id, link.envId)?.archived === false));
    const open = (state?: IssueStateView | null) => state?.category !== "closed";
    const canStart = () => canOpenPullRequestThread(project());
    return <IssueDetail target={props.entry.target} url={props.entry.url} title={props.entry.title} author={props.entry.row?.author ?? undefined}
      createdAt={props.entry.row?.createdAt ?? undefined} state={props.entry.row?.issueState ?? undefined}
      readKey={() => JSON.stringify([props.entry.target, props.entry.row?.updatedAt])} read={(key) => loadForgeIssue(props.entry.target, key)}
      loadOlder={(cursor) => loadForgeIssueComments(props.entry.target, cursor)} writable={forgeWritable(props.entry.target.envId)}
      onChanged={props.onChanged} onPullRequest={(pr) => props.onPullRequestLink(pr.url, pr.title, props.entry.target)}
      slots={{
        primary: (detail) => <View class="shrink-0 pl-1">
          <If when={chats().length} else={<If when={canStart() && open(detail?.state ?? props.entry.row?.issueState)}>
            <Button variant="solid" icon="new-chat" label={t("review.startWork")} testID="forge-start-thread" onPress={startWork} />
          </If>}>
            <OpenLinkedChat linked={chats()} url={props.entry.url} quiet={!open(detail?.state ?? props.entry.row?.issueState)} />
          </If>
        </View>,
        startItem: () => <If when={untracked(() => canStart() && chats().length > 0)}>
          <MenuItem icon="new-chat" label={t("review.startAnother")} testID="forge-start-another" onSelect={startWork} />
        </If>,
        linkItem: () => <IssueLinkMenu url={props.entry.url} candidates={candidates()} />,
      }} />;
  };

  return (
    <View class="min-h-0 min-w-0 flex-1" testID="forge-detail">
      <If when={props.entry.kind === "pullRequests"} else={
        issue()
      }>
        <If when={editablePR()} else={pullRequest()}>
          {(target) => pullRequest(target())}
        </If>
      </If>
    </View>
  );
}
