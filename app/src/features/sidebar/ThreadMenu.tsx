import { openUrl } from "nsh";
import { t } from "nsh/i18n";
import { openWorkbench } from "../../shared/panes";
import { openThread, startNewThreadOnBranch } from "../../store/selection";
import { gitWorktreeOf, isLive, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { canMove, showMove, offersMove } from "../thread/move";
import { canMoveToWorktree, hasLocalCheckout, moveThreadToWorktree } from "./worktree";
import { copyText } from "../../shared/feedback";
import { openWorktreeSettings } from "../environments/target";
import { startRename, type RenamePlace } from "../../shared/rename";
import { showPullRequests } from "../thread/PullRequests";
import { showIssues } from "../thread/Issues";
import { deleteWithConfirm, doneAction, pinAction } from "./actions";
import { isFolded, isUnread, markSeen, markUnread, toggleFolded } from "./view";
import { canOpenBranchPicker, requestAnchoredBranchPicker } from "../workbench/BranchPicker";
import { revealThread } from "../shell/navigation";
import { WorkstreamMenu } from "../workstream/WorkstreamMenu";

type ThreadMenuProps = { thread: ThreadView; renameIn: RenamePlace; foldable?: boolean };

export function ThreadMenu(props: ThreadMenuProps) {
  return <If when={props.thread.workstream} else={<ChatMenu {...props} />}><WorkstreamMenu {...props} /></If>;
}

function ChatMenu(props: ThreadMenuProps) {
  return (
    <>
      <MenuItem
        testID="thread-menu-pin"
        icon={pinAction(props.thread).icon}
        label={pinAction(props.thread).label}
        disabled={!isLive()}
        onSelect={() => pinAction(props.thread).run()}
      />
      <MenuItem testID="thread-menu-rename" icon="rename" label={t("more.rename")} disabled={!isLive()} onSelect={() => startRename(threadKey(props.thread), props.renameIn)} />
      <MenuItem
        testID="thread-menu-unread"
        icon="bell"
        label={isUnread(props.thread) ? t("thread.markRead") : t("thread.markUnread")}
        onSelect={() => (isUnread(props.thread) ? markSeen(props.thread) : markUnread(props.thread))}
      />
      <If when={isLive() && !props.thread.archived && (props.thread.gitStatus?.branch ?? props.thread.branch)}>
        <MenuItem testID="thread-menu-new-on-branch" icon="branch" label={t("new.worktree.newOnBranch")}
          onSelect={() => startNewThreadOnBranch(props.thread)} />
      </If>
      <If when={props.thread.branchPickerAvailable}>
        <MenuItem testID="thread-menu-switch-branch" icon="branch" label={t("branchPicker.switch")}
          disabled={!canOpenBranchPicker(props.thread)} onSelect={() => {
            revealThread(props.thread);
            requestAnchoredBranchPicker(props.thread);
          }} />
      </If>
      <If when={offersMove(props.thread)}>
        <MenuItem testID="thread-menu-handoff" icon="laptop" label={t("move.title")}
          disabled={!canMove(props.thread)} onSelect={() => showMove(props.thread)} />
      </If>
      <If when={isLive() && hasLocalCheckout(props.thread)}>
        <MenuItem testID="thread-menu-move-worktree" icon="branch" label={t("worktree.move")}
          disabled={!canMoveToWorktree(props.thread)} onSelect={() => void moveThreadToWorktree(props.thread)} />
      </If>
      <If when={props.thread.cloudUrl}>
        {(url) => <MenuItem testID="thread-menu-cloud" icon="cloud" label={t("agent.openCloudPage")} onSelect={() => void openUrl(url())} />}
      </If>
      <MenuItem testID="thread-menu-linked" icon="pull-request" label={t("workbench.linked")}
        onSelect={() => {
          openThread(props.thread.threadId, props.thread.envId);
          openWorkbench("linked");
        }} />
      <If when={isLive() && !props.thread.archived}>
        <>
          <MenuItem testID="thread-menu-pr" icon="pull-request" label={t("pr.manage")}
            onSelect={() => showPullRequests(props.thread)} />
          <MenuItem testID="thread-menu-issue" icon="info" label={t("issue.manage")}
            onSelect={() => showIssues(props.thread)} />
        </>
      </If>
      <If when={gitWorktreeOf(props.thread)}>
        {(path) => <MenuItem testID="thread-menu-worktree-settings" icon="branch" label={t("worktree.openManagement")}
          onSelect={() => openWorktreeSettings(props.thread.envId, path())} />}
      </If>
      <MenuItem testID="thread-menu-copy" icon="copy" label={t("thread.copyTitle")} onSelect={() => copyText(props.thread.title, "title")} />
      <If when={props.foldable === true}>
        <MenuItem
          testID="thread-menu-fold"
          icon={isFolded(props.thread) ? "chevron-down" : "chevron-right"}
          label={isFolded(props.thread) ? t("sidebar.expandChildren") : t("sidebar.collapseChildren")}
          onSelect={() => toggleFolded(props.thread)}
        />
      </If>
      <MenuSeparator />
      <ThreadRemoveItems thread={props.thread} />
    </>
  );
}

function ThreadRemoveItems(props: { thread: ThreadView }) {
  return (
    <>
      <MenuItem
        testID="thread-menu-archive"
        icon={doneAction(props.thread).icon}
        label={doneAction(props.thread).label}
        disabled={!isLive()}
        onSelect={() => doneAction(props.thread).run()}
      />
      <MenuItem
        testID="thread-menu-delete"
        icon="trash"
        destructive
        label={t("thread.delete")}
        disabled={!isLive() || props.thread.handoff?.active}
        onSelect={() => void deleteWithConfirm(props.thread)}
      />
    </>
  );
}
