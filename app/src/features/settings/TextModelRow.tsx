import { persist } from "../../shared/feedback";
import { pickerSelection, type SelectionResolver } from "../../store/models";
import { agentsIn } from "../../store/session";
import { updateSettingsIn } from "../../store/settings";
import type { ModelSelectionView } from "../../store/types";
import { Txt } from "../../ui/Txt";
import { ModelPicker } from "../composer/ModelPicker";
import { settingsTarget, settingsWritable } from "../environments/target";
import { Row, type SettingEntry } from "./rows";

const textAgents = () => agentsIn(settingsTarget()).filter((agent) => !!agent.textModel);

const resolveTextModel: SelectionResolver = (agentId, modelId, current) => {
  const selection = pickerSelection(settingsTarget(), agentId, modelId, current);
  const defaultModel = textAgents().find((agent) => agent.agentId === agentId)?.textModel;
  return { ...selection, modelId: selection.modelId || defaultModel || "" };
};

export function TextModelRow(props: {
  entry: SettingEntry;
  description?: string;
  testID: string;
  field: "source_control_writer_model_selection" | "text_generation_model_selection";
  selection?: ModelSelectionView | null;
  fallback: string;
}) {
  const ready = () => textAgents().filter((agent) => agent.enabled && agent.available);
  const active = () => ready().find((agent) => agent.agentId === props.selection?.agentId);
  const seed = () => {
    if (active()) return props.selection ?? undefined;
    const agent = ready()[0];
    return agent && resolveTextModel(agent.agentId, agent.textModel ?? undefined);
  };
  const save = (selection?: ModelSelectionView) => updateSettingsIn(settingsTarget(), {
    [props.field]: selection ? {
      agent_id: selection.agentId,
      model_id: selection.modelId,
      effort: selection.effort || undefined,
    } : null,
  });
  return (
    <Row
      reserve
      entry={props.entry}
      description={props.description}
      reset={{ visible: !!props.selection, disabled: !settingsWritable(), save: () => save() }}
    >
      <If when={ready().length > 0 && settingsWritable()} else={<Txt size="small" tone="3">{props.selection?.modelId ?? props.fallback}</Txt>}>
        <ModelPicker
          envId={settingsTarget()}
          catalog={textAgents()}
          testID={props.testID}
          agentTestID={`${props.testID}-provider`}
          selection={seed()}
          resolveSelection={resolveTextModel}
          triggerLabel={active() ? undefined : props.selection?.modelId ?? props.fallback}
          onChoose={(selection) => {
            if (!selection.modelId) return;
            return persist(save(selection));
          }}
        />
      </If>
    </Row>
  );
}
