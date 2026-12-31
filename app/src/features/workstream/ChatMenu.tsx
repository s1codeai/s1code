import { untracked } from "nsh";
import { t } from "nsh/i18n";
import { openThread } from "../../store/selection";
import { isDone, isOnline } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { EndItems, LinkedItem, NewOnBranchItem, RenameItem } from "../sidebar/threadItems";
import { talkAboutChat } from "./talk";

export function ChatMenu(props: { project: ThreadView; thread: ThreadView; onModel?: () => void }) {
  const change = untracked(() => (isDone(props.thread) ? undefined : props.onModel));
  return (
    <>
      <MenuItem icon="maximize" label={t("workbench.openInMain")} testID="project-chat-main" onSelect={() => openThread(props.thread.threadId, props.thread.envId)} />
      <MenuItem icon="chat" label={t("talk.short")} testID="project-chat-menu-talk" onSelect={() => talkAboutChat(props.project, props.thread)} />
      <If when={change}>
        {(run) => <MenuItem icon="model" label={t("workstream.changeModel")} asks disabled={!isOnline(props.thread.envId)} testID="project-chat-model" onSelect={run()} />}
      </If>
      <MenuSeparator />
      <RenameItem thread={props.thread} renameIn="panel" />
      <NewOnBranchItem thread={props.thread} />
      <LinkedItem thread={props.thread} />
      <MenuSeparator />
      <EndItems thread={props.thread} />
    </>
  );
}
