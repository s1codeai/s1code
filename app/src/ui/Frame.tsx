import { View, type JSX } from "nsh";

export type FrameKind = "detail" | "files" | "dock" | "composer" | "composer-box" | "code";

export function Frame(props: { kind: FrameKind; children: JSX.Element; testID?: string }) {
  return (
    <View
      testID={props.testID}
      class="w-full"
      classList={{
        "rounded-(--radius-box) border border-line-1 bg-raised": props.kind === "detail",
        "rounded-(--radius-files) border border-line-1 p-[5px]": props.kind === "files",
        "rounded-(--radius-dock) border border-line-2 bg-raised p-3 shadow-sm": props.kind === "dock",
        "flex-row items-end gap-1 rounded-[21px] border border-line-1 bg-raised px-2 py-2": props.kind === "composer",
        "rounded-(--radius-input) border border-line-1 bg-raised p-3": props.kind === "composer-box",
        "rounded-lg bg-surface-2 px-3 py-2": props.kind === "code",
      }}
    >
      {props.children}
    </View>
  );
}
