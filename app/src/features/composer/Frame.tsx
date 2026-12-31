import { View, type JSX } from "nsh";
import { composerFrame, dockFrame } from "../../ui/styles";

export type FrameKind = "dock" | "dock-flush" | "composer" | "composer-replying" | "composer-stacked";

const frames: Record<FrameKind, string> = {
  dock: `${dockFrame} p-3`,
  "dock-flush": dockFrame,
  composer: composerFrame.line,
  "composer-replying": composerFrame.replying,
  "composer-stacked": composerFrame.stacked,
};

export function Frame(props: { kind: FrameKind; children: JSX.Element; testID?: string }) {
  return (
    <View testID={props.testID} class={frames[props.kind]}>
      {props.children}
    </View>
  );
}
