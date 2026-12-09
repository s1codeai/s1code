import { View, type JSX } from "nsh";
import { floating, raised } from "../../ui/styles";

export type FrameKind = "dock" | "dock-flush" | "composer" | "composer-stacked";

const frames: Record<FrameKind, string> = {
  dock: `w-full rounded-(--radius-dock) ${floating} p-3 shadow-sm`,
  "dock-flush": `w-full rounded-(--radius-dock) ${floating} shadow-sm`,
  composer: `w-full relative flex-row items-end gap-1 overflow-hidden rounded-[21px] ${raised} px-2 py-2`,
  "composer-stacked": `w-full relative flex-col overflow-hidden rounded-[21px] ${raised} pt-2.5 pb-2`,
};

export function Frame(props: { kind: FrameKind; children: JSX.Element; testID?: string }) {
  return (
    <View testID={props.testID} class={frames[props.kind]}>
      {props.children}
    </View>
  );
}
