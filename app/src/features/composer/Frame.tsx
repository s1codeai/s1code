import { View, type JSX } from "nsh";
import { noticeFrame } from "../../ui/Notice";
import { raised } from "../../ui/styles";

export type FrameKind = "dock" | "dock-flush" | "composer" | "composer-stacked";

const frames: Record<FrameKind, string> = {
  dock: `${noticeFrame} p-3`,
  "dock-flush": noticeFrame,
  composer: `w-full relative flex-row items-end gap-1 overflow-hidden rounded-(--radius-composer) ${raised} px-2 py-2`,
  "composer-stacked": `w-full relative flex-col overflow-hidden rounded-(--radius-composer) ${raised} pt-2.5 pb-2`,
};

export function Frame(props: { kind: FrameKind; children: JSX.Element; testID?: string }) {
  return (
    <View testID={props.testID} class={frames[props.kind]}>
      {props.children}
    </View>
  );
}
