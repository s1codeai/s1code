import { View, type JSX } from "nsh";

export type FrameKind = "dock" | "composer" | "composer-stacked" | "composer-box";

export function Frame(props: { kind: FrameKind; children: JSX.Element; testID?: string }) {
  return (
    <View
      testID={props.testID}
      class="w-full"
      classList={{
        "rounded-(--radius-dock) border border-line-2 bg-raised p-3 shadow-sm": props.kind === "dock",
        "relative flex-row items-end gap-1 overflow-hidden rounded-[21px] border border-line-1 bg-raised px-2 py-2": props.kind === "composer",
        "relative flex-col overflow-hidden rounded-[21px] border border-line-1 bg-raised pt-2.5 pb-2": props.kind === "composer-stacked",
        "rounded-(--radius-input) border border-line-1 bg-raised p-3": props.kind === "composer-box",
      }}
    >
      {props.children}
    </View>
  );
}
