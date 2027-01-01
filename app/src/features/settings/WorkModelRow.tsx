import { persist } from "../../shared/feedback";
import { pickerSelection } from "../../store/models";
import { agentsIn } from "../../store/session";
import { saveWorkModel } from "../../store/settings";
import type { WorkRow } from "../../store/types";
import { ModelField } from "../workstream/ModelField";
import { workDefault, workHint } from "../workstream/work";
import { scopedSettings, settingsTarget, settingsWritable } from "../environments/target";
import { Txt } from "../../ui/Txt";
import { Row, type SettingEntry } from "./rows";

export function WorkModelRow(props: { row: WorkRow; entry: SettingEntry }) {
  const chosen = () => scopedSettings().workModels.find((set) => set.row === props.row)?.model ?? undefined;
  const seed = () => {
    const first = agentsIn(settingsTarget()).find((agent) => agent.enabled && agent.available);
    return first && pickerSelection(settingsTarget(), first.agentId);
  };
  return (
    <Row reserve entry={props.entry} description={workHint(props.row)}
      reset={{ visible: !!chosen(), disabled: !settingsWritable(), save: () => saveWorkModel(settingsTarget(), props.row) }}>
      <If when={settingsWritable() ? seed() : undefined} else={<Txt size="small" tone="3">{chosen()?.modelId ?? workDefault(props.row)}</Txt>}>
        {(suggested) => (
          <ModelField envId={settingsTarget()} model={chosen()} suggested={suggested()} unset={workDefault(props.row)} align="end" testID={`setting-work-${props.row}`}
            onChoose={(model) => persist(saveWorkModel(settingsTarget(), props.row, model))} />
        )}
      </If>
    </Row>
  );
}
