import { t } from "nsh/i18n";
import { threadTitle } from "../../shared/names";
import type { ThreadView } from "../../store/types";
import { Dialog } from "../../ui/Dialog";
import { closeWorkstreamDialog, setLook, workstreamDialog } from "./actions";
import { LookPicker } from "./LookPicker";
import { ProjectSettings } from "./ProjectSettings";

export function WorkstreamDialogHost() {
  return (
    <>
      <If when={workstreamDialog("settings")}>{(thread) => <ProjectSettings project={thread()} />}</If>
      <If when={workstreamDialog("look")}>{(thread) => <Look thread={thread()} />}</If>
    </>
  );
}

function Look(props: { thread: ThreadView }) {
  return (
    <Dialog open size="small" testID="workstream-look" title={threadTitle(props.thread)} dismissLabel={t("common.done")} onOpenChange={closeWorkstreamDialog}>
      <LookPicker look={props.thread.workstream ?? {}} onChange={(look) => void setLook(props.thread, look)} />
    </Dialog>
  );
}
