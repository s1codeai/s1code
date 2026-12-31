import { untracked } from "nsh";
import { t } from "nsh/i18n";
import { confirmAndRun } from "../../shared/confirm";
import { reportAsync } from "../../shared/feedback";
import { showProjectChat } from "../../shared/projectPanel";
import { endRename, isRenaming, renamed, startRename } from "../../shared/rename";
import { isOnline, threadOf } from "../../store/session";
import type { RoutineView, ThreadView } from "../../store/types";
import { removeRoutine, saveRoutine } from "../../store/workstreams";
import { InlineInput } from "../../ui/InlineInput";
import { MenuItem, MenuSeparator } from "../../ui/Menu";

type RoutineProps = { project: ThreadView; routine: RoutineView };

const nameKey = (routine: RoutineView) => `routine:${routine.routineId}`;

const removeAsked = ({ project, routine }: RoutineProps) => confirmAndRun({
  title: t("routine.removeTitle"),
  body: t("routine.removeBody"),
  action: t("routine.remove"),
  destructive: true,
}, () => removeRoutine(project, routine.routineId));

export function RoutineItems(props: RoutineProps) {
  const online = () => isOnline(props.project.envId);
  const chat = untracked(() => (props.routine.threadId ? threadOf(props.routine.threadId, props.project.envId) : undefined));
  return (
    <>
      <If when={chat}>{(thread) => <MenuItem icon="chat" label={t("feed.openChat")} testID="routine-chat" onSelect={() => showProjectChat(props.project, thread())} />}</If>
      <MenuItem icon="rename" label={t("more.rename")} disabled={!online()} testID="routine-rename" onSelect={() => startRename(nameKey(props.routine), "panel")} />
      <MenuSeparator />
      <MenuItem icon="trash" destructive label={t("routine.remove")} asks disabled={!online()} testID="routine-remove" onSelect={() => void removeAsked(props)} />
    </>
  );
}

export function RoutineName(props: RoutineProps) {
  return (
    <InlineInput testID="routine-name-input" value={props.routine.name} label={t("more.rename")} onDone={(value) => {
      endRename();
      const name = renamed(value ?? "", props.routine.name);
      if (name) void reportAsync(saveRoutine(props.project, props.routine.routineId, { name }));
    }} />
  );
}

export const renamingRoutine = (routine: RoutineView) => isRenaming(nameKey(routine), "panel");
