import { t } from "nsh/i18n";
import { reportAsync } from "../../shared/feedback";
import { startRename } from "../../shared/rename";
import { openThread, startNewThreadOnBranch } from "../../store/selection";
import { isDone, isOnline, threadKey } from "../../store/session";
import { cancelRun } from "../../store/threads";
import type { ThreadView } from "../../store/types";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { deleteWithConfirm, doneAction } from "../sidebar/actions";
import { openPullRequestOf } from "./groups";
import { talkAboutChat } from "./talk";
import { showProjectPull } from "./viewer";

export function ChatMenu(props: { project: ThreadView; thread: ThreadView; onModel?: () => void }) {
  const online = () => isOnline(props.thread.envId);
  return (
    <>
      <MenuItem icon="chat" label={t("talk.short")} testID="project-chat-menu-talk" onSelect={() => talkAboutChat(props.project, props.thread)} />
      <MenuItem icon="external" label={t("workbench.openInMain")} testID="project-chat-main" onSelect={() => openThread(props.thread.threadId, props.thread.envId)} />
      <MenuItem icon="rename" label={t("more.rename")} disabled={!online()} testID="project-chat-rename" onSelect={() => startRename(threadKey(props.thread), "panel")} />
      <If when={isDone(props.thread) ? undefined : props.onModel}>
        {(change) => <MenuItem icon="model" label={t("workstream.changeModel")} disabled={!online()} testID="project-chat-model" onSelect={change()} />}
      </If>
      <If when={online() && (props.thread.gitStatus?.branch ?? props.thread.branch)}>
        <MenuItem icon="branch" label={t("new.worktree.newOnBranch")} testID="project-chat-branch" onSelect={() => startNewThreadOnBranch(props.thread)} />
      </If>
      <If when={openPullRequestOf(props.thread)}>
        {(pr) => <MenuItem icon="pull-request" label={t("workstream.openPullRequest", { number: pr().number })} testID="project-chat-open-pr" onSelect={() => showProjectPull(props.project, props.thread, pr())} />}
      </If>
      <If when={props.thread.busy}>
        <MenuItem icon="stop" label={t("composer.stop")} disabled={!online()} testID="project-chat-menu-stop" onSelect={() => void reportAsync(cancelRun(props.thread.envId, props.thread.threadId))} />
      </If>
      <MenuSeparator />
      <MenuItem icon={doneAction(props.thread).icon} label={doneAction(props.thread).label} disabled={!online()} testID="project-chat-menu-done" onSelect={() => doneAction(props.thread).run()} />
      <MenuItem icon="trash" destructive label={t("thread.delete")} disabled={!online() || props.thread.handoff?.active} testID="project-chat-delete" onSelect={() => void deleteWithConfirm(props.thread)} />
    </>
  );
}
