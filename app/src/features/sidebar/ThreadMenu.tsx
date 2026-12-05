import { t } from "nsh/i18n";
import { LOCAL, source, startNewThreadOnBranch, type ThreadView } from "../../store/client";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { canMoveToWorktree, hasLocalCheckout, moveThreadToWorktree } from "./worktree";
import { copyText } from "../shell/feedback";
import { focusWorktreeSettings, startRename, type RenamePlace } from "../shell/state";
import { deleteWithConfirm, threadKey, toggleArchive, togglePin } from "./actions";
import { isFolded, isUnread, markSeen, markUnread, toggleFolded } from "./view";

export function ThreadMenu(props: { thread: ThreadView; renameIn: RenamePlace; foldable?: boolean }) {
  const live = () => source() === "live";
  return (
    <>
      <MenuItem
        testID="thread-menu-pin"
        icon={props.thread.pinned ? "unpin" : "pin"}
        label={props.thread.pinned ? t("thread.unpin") : t("thread.pin")}
        disabled={!live()}
        onSelect={() => togglePin(props.thread)}
      />
      <MenuItem testID="thread-menu-rename" icon="rename" label={t("more.rename")} disabled={!live()} onSelect={() => startRename(threadKey(props.thread), props.renameIn)} />
      <MenuItem
        testID="thread-menu-unread"
        icon="bell"
        label={isUnread(props.thread) ? t("thread.markRead") : t("thread.markUnread")}
        onSelect={() => (isUnread(props.thread) ? markSeen(props.thread) : markUnread(props.thread))}
      />
      <If when={live() && !props.thread.archived && (props.thread.gitStatus?.branch ?? props.thread.branch)}>
        <MenuItem testID="thread-menu-new-on-branch" icon="branch" label={t("new.worktree.newOnBranch")}
          onSelect={() => startNewThreadOnBranch(props.thread)} />
      </If>
      <If when={live() && hasLocalCheckout(props.thread)}>
        <MenuItem testID="thread-menu-move-worktree" icon="branch" label={t("worktree.move")}
          disabled={!canMoveToWorktree(props.thread)} onSelect={() => void moveThreadToWorktree(props.thread)} />
      </If>
      <If when={props.thread.envId === LOCAL ? props.thread.worktreePath : null}>
        {(path) => <MenuItem testID="thread-menu-worktree-settings" icon="branch" label={t("worktree.openManagement")}
          onSelect={() => focusWorktreeSettings(path())} />}
      </If>
      <MenuItem testID="thread-menu-copy" icon="copy" label={t("thread.copyTitle")} onSelect={() => copyText(props.thread.title)} />
      <If when={props.foldable === true}>
        <MenuItem
          testID="thread-menu-fold"
          icon={isFolded(props.thread.threadId) ? "chevron-down" : "chevron-right"}
          label={isFolded(props.thread.threadId) ? t("sidebar.expandChildren") : t("sidebar.collapseChildren")}
          onSelect={() => toggleFolded(props.thread.threadId)}
        />
      </If>
      <MenuSeparator />
      <ThreadRemoveItems thread={props.thread} />
    </>
  );
}

export function ThreadRemoveItems(props: { thread: ThreadView }) {
  const live = () => source() === "live";
  return (
    <>
      <MenuItem
        testID="thread-menu-archive"
        icon={props.thread.archived ? "unarchive" : "archive"}
        label={props.thread.archived ? t("thread.unarchive") : t("more.archive")}
        disabled={!live()}
        onSelect={() => toggleArchive(props.thread)}
      />
      <MenuItem
        testID="thread-menu-delete"
        icon="trash"
        destructive
        label={t("thread.delete")}
        disabled={!live()}
        onSelect={() => void deleteWithConfirm(props.thread)}
      />
    </>
  );
}
