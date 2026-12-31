import { untracked } from "nsh";
import { t } from "nsh/i18n";
import { copyText, reportAsync } from "../../shared/feedback";
import { openWorkbench } from "../../shared/panes";
import { startRename, type RenamePlace } from "../../shared/rename";
import { openThread, startNewThreadOnBranch } from "../../store/selection";
import { isDone, isLive, isOnline, threadKey } from "../../store/session";
import { cancelRun } from "../../store/threads";
import type { ThreadView } from "../../store/types";
import { MenuItem, SubMenu } from "../../ui/Menu";
import { revealThread } from "../shell/navigation";
import { canMove, offersMove, showMove } from "../thread/move";
import { canOpenBranchPicker, requestAnchoredBranchPicker } from "../workbench/BranchPicker";
import { asksToDelete, deleteWithConfirm, doneAction, pinAction } from "./actions";
import { isUnread, markSeen, markUnread } from "./view";
import { canMoveToWorktree, moveThreadToWorktree } from "./worktree";

type ItemProps = { thread: ThreadView };

const reachable = (thread: ThreadView) => isLive() && isOnline(thread.envId);

export function RenameItem(props: ItemProps & { renameIn: RenamePlace }) {
  return (
    <MenuItem testID="thread-menu-rename" icon="rename" label={t("more.rename")} disabled={!reachable(props.thread)}
      onSelect={() => startRename(threadKey(props.thread), props.renameIn)} />
  );
}

export function NameItems(props: ItemProps & { renameIn: RenamePlace }) {
  const unread = () => isUnread(props.thread);
  return (
    <>
      <MenuItem testID="thread-menu-pin" icon={pinAction(props.thread).icon} label={pinAction(props.thread).label}
        disabled={!reachable(props.thread)} onSelect={() => pinAction(props.thread).run()} />
      <RenameItem {...props} />
      <MenuItem testID="thread-menu-unread" icon="unread" label={unread() ? t("thread.markRead") : t("thread.markUnread")}
        onSelect={() => (unread() ? markSeen(props.thread) : markUnread(props.thread))} />
    </>
  );
}

export function NewOnBranchItem(props: ItemProps) {
  const branch = untracked(() => !props.thread.archived && (props.thread.gitStatus?.branch ?? props.thread.branch));
  return (
    <If when={branch}>
      <MenuItem testID="thread-menu-new-on-branch" icon="new-chat" label={t("new.worktree.newOnBranch")} disabled={!reachable(props.thread)}
        onSelect={() => startNewThreadOnBranch(props.thread)} />
    </If>
  );
}

export function MoveMenu(props: ItemProps) {
  const { branch, worktree, machine } = untracked(() => ({
    branch: !props.thread.cloud && props.thread.branchPickerAvailable && canOpenBranchPicker(props.thread),
    worktree: canMoveToWorktree(props.thread),
    machine: offersMove(props.thread) && canMove(props.thread),
  }));
  return (
    <If when={branch || worktree || machine}>
      <SubMenu testID="thread-menu-move" icon="move" label={t("menu.moveTo")}>
        <If when={branch}>
          <MenuItem testID="thread-menu-switch-branch" icon="branch" label={t("menu.otherBranch")} asks
            disabled={!canOpenBranchPicker(props.thread)} onSelect={() => {
              revealThread(props.thread);
              requestAnchoredBranchPicker(props.thread);
            }} />
        </If>
        <If when={worktree}>
          <MenuItem testID="thread-menu-move-worktree" icon="worktree" label={t("menu.newWorktree")} asks
            disabled={!canMoveToWorktree(props.thread)} onSelect={() => void moveThreadToWorktree(props.thread)} />
        </If>
        <If when={machine}>
          <MenuItem testID="thread-menu-handoff" icon="laptop" label={t("menu.otherMachine")} asks
            disabled={!canMove(props.thread)} onSelect={() => showMove(props.thread)} />
        </If>
      </SubMenu>
    </If>
  );
}

export function LinkedItem(props: ItemProps) {
  return (
    <MenuItem testID="thread-menu-linked" icon="link" label={t("workbench.linked")} onSelect={() => {
      openThread(props.thread.threadId, props.thread.envId);
      openWorkbench("linked");
    }} />
  );
}

export function CopyTitleItem(props: ItemProps) {
  return <MenuItem testID="thread-menu-copy" icon="copy" label={t("thread.copyTitle")} onSelect={() => copyText(props.thread.title, "title")} />;
}

export function DeleteItem(props: ItemProps) {
  return (
    <MenuItem testID="thread-menu-delete" icon="trash" destructive label={t("thread.delete")} asks={asksToDelete(props.thread)}
      disabled={!reachable(props.thread) || props.thread.handoff?.active} onSelect={() => void deleteWithConfirm(props.thread)} />
  );
}

export function DoneItem(props: ItemProps) {
  return (
    <MenuItem testID="thread-menu-archive" icon={doneAction(props.thread).icon} label={doneAction(props.thread).label}
      disabled={!reachable(props.thread)} onSelect={() => doneAction(props.thread).run()} />
  );
}

export function EndItems(props: ItemProps) {
  const running = untracked(() => props.thread.busy && !isDone(props.thread));
  return (
    <>
      <If when={running} else={<DoneItem thread={props.thread} />}>
        <MenuItem testID="thread-menu-stop" icon="stop" label={t("composer.stop")} disabled={!reachable(props.thread) || !props.thread.busy}
          onSelect={() => void reportAsync(cancelRun(props.thread.envId, props.thread.threadId))} />
      </If>
      <DeleteItem thread={props.thread} />
    </>
  );
}
