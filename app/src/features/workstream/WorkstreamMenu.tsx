import { t } from "nsh/i18n";
import { startRename, type RenamePlace } from "../../shared/rename";
import { isDone, isLive, isOnline, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { deleteWithConfirm, doneAction, pinAction } from "../sidebar/actions";
import { isFolded, isUnread, markSeen, markUnread, toggleFolded } from "../sidebar/view";
import { openWorkstreamDialog, setPaused } from "./actions";

export function WorkstreamMenu(props: { thread: ThreadView; renameIn: RenamePlace; foldable?: boolean }) {
  const online = () => isLive() && isOnline(props.thread.envId);
  const paused = () => props.thread.workstream?.paused === true;
  return (
    <>
      <MenuItem testID="thread-menu-pin" icon={pinAction(props.thread).icon} label={pinAction(props.thread).label} disabled={!online()} onSelect={() => pinAction(props.thread).run()} />
      <MenuItem testID="thread-menu-rename" icon="rename" label={t("more.rename")} disabled={!online()} onSelect={() => startRename(threadKey(props.thread), props.renameIn)} />
      <MenuItem testID="workstream-menu-look" icon="appearance" label={t("workstream.changeIcon")} disabled={!online()} onSelect={() => openWorkstreamDialog("look", props.thread)} />
      <MenuItem testID="thread-menu-unread" icon="bell" label={isUnread(props.thread) ? t("thread.markRead") : t("thread.markUnread")}
        onSelect={() => (isUnread(props.thread) ? markSeen(props.thread) : markUnread(props.thread))} />
      <If when={props.foldable === true}>
        <MenuItem testID="thread-menu-fold" icon={isFolded(props.thread) ? "chevron-down" : "chevron-right"}
          label={isFolded(props.thread) ? t("sidebar.expandChildren") : t("sidebar.collapseChildren")} onSelect={() => toggleFolded(props.thread)} />
      </If>
      <If when={!isDone(props.thread)}>
        <MenuItem testID="workstream-menu-pause" icon={paused() ? "play" : "pause"} label={paused() ? t("workstream.resume") : t("workstream.pause")} disabled={!online()}
          onSelect={() => void setPaused(props.thread, !paused())} />
      </If>
      <MenuItem testID="workstream-menu-settings" icon="settings" label={t("workstream.settings")} onSelect={() => openWorkstreamDialog("settings", props.thread)} />
      <MenuSeparator />
      <MenuItem testID="thread-menu-archive" icon={doneAction(props.thread).icon} label={doneAction(props.thread).label} disabled={!online()} onSelect={() => doneAction(props.thread).run()} />
      <MenuItem testID="thread-menu-delete" icon="trash" destructive label={t("workstream.delete")} disabled={!online() || props.thread.handoff?.active}
        onSelect={() => void deleteWithConfirm(props.thread)} />
    </>
  );
}
