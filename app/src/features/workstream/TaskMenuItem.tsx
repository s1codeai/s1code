import { t } from "nsh/i18n";
import type { ThreadView } from "../../store/types";
import { supportsProjectTasks } from "../../store/workstreams";
import { MenuItem } from "../../ui/Menu";
import { startTask } from "./taskView";

export function TaskMenuItem(props: { project: ThreadView | undefined; text: () => string; testID: string }) {
  const project = () => (props.project && supportsProjectTasks(props.project.envId) ? props.project : undefined);
  return <If when={project()}>{(owner) => <MenuItem icon="plus" label={t("task.make")} testID={props.testID} onSelect={() => startTask(owner(), props.text())} />}</If>;
}
