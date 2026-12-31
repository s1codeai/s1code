import { agentsIn } from "../../store/session";
import type { ModelSelectionView } from "../../store/types";
import { View } from "nsh";
import { IconButton } from "../../ui/IconButton";
import { ModelPicker } from "../composer/ModelPicker";

export function ModelField(props: {
  envId: string;
  model: ModelSelectionView | undefined;
  suggested?: ModelSelectionView;
  unset?: string;
  clearLabel?: string;
  align: "start" | "end";
  testID: string;
  onChoose: (selection: ModelSelectionView) => void | Promise<void>;
  onClear?: () => void;
}) {
  const agents = () => agentsIn(props.envId).filter((agent) => agent.enabled);
  return (
    <View class="shrink-0 flex-row items-center gap-1">
      <ModelPicker field align={props.align} envId={props.envId} catalog={agents()} testID={props.testID} agentTestID={`${props.testID}-agent`} selection={props.model ?? props.suggested}
        triggerLabel={props.model ? undefined : props.unset} onChoose={props.onChoose} />
      <If when={props.model && props.clearLabel}>
        {(label) => <IconButton icon="close" size="small" label={label()} tip testID={`${props.testID}-clear`} onPress={() => props.onClear?.()} />}
      </If>
    </View>
  );
}
