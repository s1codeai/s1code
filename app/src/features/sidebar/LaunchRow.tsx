import { View, type Motion } from "nsh";
import { setDrawerOpen } from "../../shared/dialogs";
import { threadTitle } from "../../shared/names";
import type { Launch } from "../../store/launches";
import { forgePage, selectedLaunch, showLaunch } from "../../store/selection";
import { LOCAL } from "../../store/session";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { selectionCursor } from "../../ui/selectionCursor";
import { launchStage, reopenLaunch } from "../newthread/launch";
import { StatusGlyph } from "./StatusGlyph";
import { RemoteMark, RowAge } from "./ThreadRow";
import { rowAge } from "./view";
import { rowsMayMove } from "./shiftGuard";

export function LaunchRow(props: { launch: Launch; motion?: Motion; grouped?: boolean }) {
  const cursor = selectionCursor();
  const remote = () => !props.grouped && props.launch.choice.envId !== LOCAL;
  return (
    <View class="w-full bg-sidebar" style={props.motion?.style} onLayout={rowsMayMove}>
      <ListItem
        testID="pending-chat"
        label={threadTitle(props.launch)}
        dense
        selected={!forgePage() && selectedLaunch()?.id === props.launch.id}
        leading={
          <View class="w-[18px] shrink-0 items-center">
            <StatusGlyph state={props.launch.problem ? "attention" : "done"} label={props.launch.problem?.text ?? launchStage(props.launch)} />
          </View>
        }
        trailing={remote() ? <RemoteMark envIds={[props.launch.choice.envId]} /> : undefined}
        trailingLabel={isNarrow() ? undefined : <RowAge label={rowAge(props.launch.startedAt)} />}
        cursor={cursor}
        onPress={(event) => {
          cursor.confirm(event);
          const { id, problem } = props.launch;
          setDrawerOpen(false);
          if (!problem || !reopenLaunch(id)) showLaunch(id);
        }}
      />
    </View>
  );
}
