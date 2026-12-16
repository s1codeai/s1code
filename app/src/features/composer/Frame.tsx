import { View, type JSX } from "nsh";
import { noticeFrame } from "../../ui/Notice";
import { raised } from "../../ui/styles";

export type FrameKind = "dock" | "dock-flush" | "composer" | "composer-stacked";

const frames: Record<FrameKind, string> = {
  dock: `${noticeFrame} p-3`,
  "dock-flush": noticeFrame,
  composer: `w-full relative flex-row items-center overflow-hidden rounded-(--radius-composer) ${raised} p-[7px]`,
  "composer-stacked": `w-full relative flex-col overflow-hidden rounded-(--radius-composer) ${raised} py-[7px]`,
};

export function Frame(props: { kind: FrameKind; children: JSX.Element; testID?: string }) {
  return (
    <View testID={props.testID} class={frames[props.kind]}>
      {props.children}
    </View>
  );
}
