import { untracked } from "nsh";
import { t } from "nsh/i18n";
import type { RenamePlace } from "../../shared/rename";
import { isDone, isLive, isOnline } from "../../store/session";
import { reportAsync } from "../../shared/feedback";
import { cancelRun } from "../../store/threads";
import type { ThreadView } from "../../store/types";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { DeleteItem, DoneItem, NameItems } from "../sidebar/threadItems";
import { openWorkstreamDialog, setPaused } from "./actions";

export function WorkstreamMenu(props: { thread: ThreadView; renameIn: RenamePlace }) {
  const online = () => isLive() && isOnline(props.thread.envId);
  const paused = () => props.thread.workstream?.paused === true;
  const commands = untracked(() => !props.thread.busy && props.thread.background.some((work) => !work.childThreadId));
  const open = untracked(() => !isDone(props.thread));
  return (
    <>
      <NameItems {...props} />
      <MenuSeparator />
      <MenuItem testID="workstream-menu-look" icon="appearance" label={t("workstream.changeIcon")} asks disabled={!online()} onSelect={() => openWorkstreamDialog("look", props.thread)} />
      <If when={open}>
        <MenuItem testID="workstream-menu-pause" icon={paused() ? "play" : "pause"} label={paused() ? t("workstream.resume") : t("workstream.pause")} disabled={!online()}
          onSelect={() => void setPaused(props.thread, !paused())} />
      </If>
      <If when={commands}>
        <MenuItem testID="workstream-menu-stop" icon="stop" label={t("workstream.stopCommands")} disabled={!online()} onSelect={() => void reportAsync(cancelRun(props.thread.envId, props.thread.threadId))} />
      </If>
      <MenuItem testID="workstream-menu-settings" icon="settings" label={t("workstream.settings")} onSelect={() => openWorkstreamDialog("settings", props.thread)} />
      <MenuSeparator />
      <DoneItem thread={props.thread} />
      <DeleteItem thread={props.thread} />
    </>
  );
}
