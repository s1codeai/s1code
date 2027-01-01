import { View, type Motion } from "nsh";
import { setDrawerOpen } from "../../shared/dialogs";
import { threadTitle } from "../../shared/names";
import type { Launch } from "../../store/launches";
import { forgePage, selectedLaunch, showLaunch } from "../../store/selection";
import { LOCAL } from "../../store/session";
import { ListItem } from "../../ui/ListItem";
import { launchStage, reopenLaunch } from "../newthread/launch";
import { RemoteMark, RowStatus } from "./ThreadRow";
import { rowAge } from "./view";
import { rowsMayMove } from "./shiftGuard";

export function LaunchRow(props: { launch: Launch; motion?: Motion; grouped?: boolean }) {
  const remote = () => !props.grouped && props.launch.choice.envId !== LOCAL;
  return (
    <View class="w-full bg-sidebar" style={props.motion?.style} onLayout={rowsMayMove}>
      <ListItem
        testID="pending-chat"
        label={threadTitle(props.launch)}
        dense
        selected={!forgePage() && selectedLaunch()?.id === props.launch.id}
        leading={<View class="size-4.5 shrink-0" />}
        trailing={remote() ? <RemoteMark envIds={[props.launch.choice.envId]} /> : undefined}
        trailingLabel={
          <RowStatus state={props.launch.problem ? "attention" : "working"} age={rowAge(props.launch.startedAt)}
            label={props.launch.problem?.text ?? launchStage(props.launch)} />
        }
        onPress={() => {
          const { id, problem } = props.launch;
          setDrawerOpen(false);
          if (!problem || !reopenLaunch(id)) showLaunch(id);
        }}
      />
    </View>
  );
}
